// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.inspector

import com.google.gson.JsonArray
import com.google.gson.JsonElement
import com.google.gson.JsonParser
import com.intellij.openapi.project.DumbAware
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.Disposer
import com.intellij.openapi.wm.ToolWindow
import com.intellij.openapi.wm.ToolWindowFactory
import com.intellij.ui.components.JBScrollPane
import com.intellij.ui.content.ContentFactory
import com.intellij.ui.treeStructure.Tree
import java.awt.BorderLayout
import java.nio.file.Files
import java.nio.file.Path
import javax.swing.JPanel
import javax.swing.Timer
import javax.swing.tree.DefaultMutableTreeNode
import javax.swing.tree.DefaultTreeModel
import javax.swing.tree.TreePath

/** One element as a running Dovy-UI window writes it (`Window.inspectJson()`). */
data class InspectEntry(
    val key: String,
    val depth: Int,
    val type: String,
    val component: String,
    val role: String,
    val label: String?,
    val text: String?,
    val bounds: List<Double>,
    val enabled: Boolean,
    val focused: Boolean,
    val visible: Boolean,
    /** For a component's root: how many times its body ran. */
    val runs: Int = 0,
    /** Frames painted while the element was shown. */
    val redraws: Int = 0,
    /** For a component's root: its states' values, as JSON. */
    val states: List<String> = emptyList(),
) {
    /** Its type, and the component it is the root of. */
    val title: String get() = if (component.isEmpty()) type else "$type <$component>"

    /** Its words, its box in dp and its state. */
    val details: String
        get() {
            val parts = mutableListOf<String>()
            val words = label ?: text
            if (!words.isNullOrEmpty()) parts += "\"$words\""
            fun at(i: Int) = dim(bounds.getOrElse(i) { 0.0 })
            parts += "${at(0)},${at(1)} ${at(2)}x${at(3)}"
            if (!enabled) parts += "disabled"
            if (focused) parts += "focused"
            if (!visible) parts += "hidden"
            if (runs > 0) parts += "runs $runs"
            if (states.isNotEmpty()) parts += "states ${states.joinToString(", ")}"
            if (redraws > 0) parts += "redraws $redraws"
            return parts.joinToString("  ")
        }

    override fun toString(): String = "$title  $details"
}

private fun dim(v: Double): String = if (v == Math.floor(v)) v.toLong().toString() else v.toString()

/** An element with the elements under it. */
data class InspectNode(val entry: InspectEntry, val children: MutableList<InspectNode> = mutableListOf())

/**
 * The inspector's tree (spec 30.12) for IntelliJ: the plugin names a file
 * in `DOVY_UI_INSPECT` for the programs its run configurations start; a
 * running window writes its element tree there when it changes, and the
 * Dovy UI Inspector tool window shows it. Choosing an element writes its
 * key to the same name with `.select` added, and the window highlights it.
 */
object Inspector {
    /** The file the project's programs write their tree to. */
    fun file(project: Project): Path =
        Path.of(System.getProperty("java.io.tmpdir"), "dovy-ui-inspect-${project.locationHash}.json")

    /** The roots of the tree in [json], or none when it does not parse. */
    fun parse(json: String): List<InspectNode> {
        val array: JsonArray = try {
            JsonParser.parseString(json).takeIf { it.isJsonArray }?.asJsonArray ?: return emptyList()
        } catch (e: Exception) {
            return emptyList()
        }
        val roots = mutableListOf<InspectNode>()
        val open = ArrayDeque<InspectNode>()
        for (element in array) {
            val o = element.asJsonObject
            fun str(name: String): String? = o.get(name)?.takeUnless { it.isJsonNull }?.asString
            val entry = InspectEntry(
                key = str("key") ?: "",
                depth = o.get("depth")?.asInt ?: 0,
                type = str("type") ?: "",
                component = str("component") ?: "",
                role = str("role") ?: "",
                label = str("label"),
                text = str("text"),
                bounds = o.get("bounds")?.asJsonArray?.map(JsonElement::getAsDouble) ?: emptyList(),
                enabled = o.get("enabled")?.asBoolean ?: true,
                focused = o.get("focused")?.asBoolean ?: false,
                visible = o.get("visible")?.asBoolean ?: true,
                runs = o.get("runs")?.asInt ?: 0,
                redraws = o.get("redraws")?.asInt ?: 0,
                states = o.get("states")?.takeIf { it.isJsonArray }?.asJsonArray?.map(JsonElement::getAsString) ?: emptyList(),
            )
            val node = InspectNode(entry)
            while (open.isNotEmpty() && open.last().entry.depth >= entry.depth) open.removeLast()
            if (open.isEmpty()) roots += node else open.last().children += node
            open.addLast(node)
        }
        return roots
    }

    /** Asks the running window to highlight [entry]. */
    fun select(project: Project, entry: InspectEntry) {
        Files.writeString(Path.of("${file(project)}.select"), entry.key)
    }
}

/** The tool window: the tree, read again when the file changes. */
class DovyInspectorToolWindowFactory : ToolWindowFactory, DumbAware {
    override fun createToolWindowContent(project: Project, toolWindow: ToolWindow) {
        val rootNode = DefaultMutableTreeNode("No Dovy-UI window running")
        val model = DefaultTreeModel(rootNode)
        val tree = Tree(model)
        tree.isRootVisible = false
        val panel = JPanel(BorderLayout())
        panel.add(JBScrollPane(tree), BorderLayout.CENTER)
        tree.addTreeSelectionListener { e ->
            val entry = (e.path?.lastPathComponent as? DefaultMutableTreeNode)?.userObject as? InspectEntry
            if (entry != null) Inspector.select(project, entry)
        }
        var lastText = ""
        val timer = Timer(500) {
            val file = Inspector.file(project)
            val text = if (Files.exists(file)) runCatching { Files.readString(file) }.getOrDefault("") else ""
            if (text == lastText) return@Timer
            lastText = text
            rootNode.removeAllChildren()
            fun add(parent: DefaultMutableTreeNode, node: InspectNode) {
                val child = DefaultMutableTreeNode(node.entry)
                parent.add(child)
                node.children.forEach { add(child, it) }
            }
            Inspector.parse(text).forEach { add(rootNode, it) }
            model.reload()
            var row = 0
            while (row < tree.rowCount) tree.expandRow(row++)
        }
        timer.start()
        val content = ContentFactory.getInstance().createContent(panel, "", false)
        Disposer.register(content) { timer.stop() }
        toolWindow.contentManager.addContent(content)
    }
}

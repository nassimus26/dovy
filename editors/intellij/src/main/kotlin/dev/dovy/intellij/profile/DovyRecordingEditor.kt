// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

import com.intellij.icons.AllIcons
import com.intellij.openapi.Disposable
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.ModalityState
import com.intellij.openapi.fileChooser.FileChooser
import com.intellij.openapi.fileChooser.FileChooserDescriptorFactory
import com.intellij.openapi.fileEditor.FileEditor
import com.intellij.openapi.fileEditor.FileEditorPolicy
import com.intellij.openapi.fileEditor.FileEditorProvider
import com.intellij.openapi.fileEditor.FileEditorState
import com.intellij.openapi.fileEditor.OpenFileDescriptor
import com.intellij.openapi.fileTypes.FileType
import com.intellij.openapi.project.DumbAware
import com.intellij.openapi.project.Project
import com.intellij.openapi.roots.ProjectRootManager
import com.intellij.openapi.ui.ComboBox
import com.intellij.openapi.ui.Messages
import com.intellij.openapi.util.UserDataHolderBase
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.ui.DocumentAdapter
import com.intellij.ui.DoubleClickListener
import com.intellij.ui.OnePixelSplitter
import com.intellij.ui.SearchTextField
import com.intellij.ui.components.JBCheckBox
import com.intellij.ui.components.JBLabel
import com.intellij.ui.components.JBScrollPane
import com.intellij.ui.components.JBTabbedPane
import com.intellij.ui.table.TableView
import com.intellij.ui.treeStructure.treetable.ListTreeTableModelOnColumns
import com.intellij.ui.treeStructure.treetable.TreeColumnInfo
import com.intellij.ui.treeStructure.treetable.TreeTable
import com.intellij.util.ui.ColorIcon
import com.intellij.util.ui.ColumnInfo
import com.intellij.util.ui.JBUI
import com.intellij.util.ui.ListTableModel
import com.intellij.util.ui.UIUtil
import dev.dovy.intellij.preview.Previews
import java.awt.BorderLayout
import java.awt.FlowLayout
import java.awt.event.KeyAdapter
import java.awt.event.KeyEvent
import java.awt.event.MouseEvent
import java.beans.PropertyChangeListener
import java.nio.file.Path
import javax.swing.Icon
import javax.swing.JButton
import javax.swing.JComponent
import javax.swing.JPanel
import javax.swing.JTable
import javax.swing.SortOrder
import javax.swing.SwingConstants
import javax.swing.event.DocumentEvent
import javax.swing.table.DefaultTableCellRenderer
import javax.swing.table.TableCellRenderer
import javax.swing.tree.DefaultMutableTreeNode
import javax.swing.tree.TreePath

/** `.dovyrec` files: what `dovy profile` and the flight recorder write. */
object DovyRecordingFileType : FileType {
    override fun getName(): String = "Dovy Recording"
    override fun getDescription(): String = "Dovy profiler recording"
    override fun getDefaultExtension(): String = "dovyrec"
    override fun getIcon(): Icon = AllIcons.Actions.Profile
    // Opened by the editor below, not as text: a recording may be large.
    override fun isBinary(): Boolean = true
    override fun isReadOnly(): Boolean = true
}

class DovyRecordingEditorProvider : FileEditorProvider, DumbAware {
    override fun accept(project: Project, file: VirtualFile): Boolean = file.isInLocalFileSystem && file.extension == "dovyrec"
    override fun createEditor(project: Project, file: VirtualFile): FileEditor = DovyRecordingEditor(project, file)
    override fun getEditorTypeId(): String = "dovy-recording"
    override fun getPolicy(): FileEditorPolicy = FileEditorPolicy.HIDE_DEFAULT_EDITOR
}

class DovyRecordingEditor(project: Project, private val file: VirtualFile) : UserDataHolderBase(), FileEditor {
    private val view = RecordingView(project, file.toNioPath())

    override fun getComponent(): JComponent = view
    override fun getPreferredFocusedComponent(): JComponent = view.preferredFocus
    override fun getName(): String = "Recording"
    override fun getFile(): VirtualFile = file
    override fun setState(state: FileEditorState) {}
    override fun isModified(): Boolean = false
    override fun isValid(): Boolean = file.isValid
    override fun addPropertyChangeListener(listener: PropertyChangeListener) {}
    override fun removePropertyChangeListener(listener: PropertyChangeListener) {}
    override fun dispose() = view.dispose()
}

/** Where the lines of a recording are on this machine. */
class Places(private val bases: List<Path>) {
    /** The file and line (from 0) of `src/main.dovy:12`; null for the library's and for what is not here. */
    fun find(place: String): Pair<Path, Int>? {
        if (place.isEmpty() || place.startsWith("<")) return null
        val cut = place.lastIndexOf(':')
        val line = if (cut > 0) place.substring(cut + 1).toIntOrNull() else null
        val path = Path.of(if (line != null) place.substring(0, cut) else place)
        val all = if (path.isAbsolute) listOf(path) else bases.map { it.resolve(path).normalize() }
        val file = all.firstOrNull { it.toFile().isFile } ?: return null
        return file to ((line ?: 1) - 1).coerceAtLeast(0)
    }

    companion object {
        /** Paths are from the project's directory, which a recording in its `target` is below. */
        fun of(project: Project, recording: Path): Places {
            val roots = ProjectRootManager.getInstance(project).contentRoots.mapNotNull { runCatching { it.toNioPath() }.getOrNull() }
            return Places((listOfNotNull(Previews.projectRoot(recording.parent), project.basePath?.let { Path.of(it) }) + roots).distinct())
        }
    }
}

/** A recording: the flame graph, and below it the call tree, the functions and the lines. */
class RecordingView(private val project: Project, private val file: Path) : JPanel(BorderLayout()), Disposable {
    private val places = Places.of(project, file)
    private val summary = JBLabel("Reading ${file.fileName}…")
    private val which = ComboBox<String>()
    private val ownCode = JBCheckBox("Your code only")
    private val search = SearchTextField(false)
    private val compare = JButton("Compare With…")
    private val detail = JBLabel()
    private val flame = FlameGraph(::open)
    private val treePane = JBScrollPane()
    private val functions = table()
    private val lines = table()
    private val body = JPanel(BorderLayout())
    private var recording: Recording? = null
    private var before: Recording? = null
    private var beforeName = ""
    private var disposed = false

    val preferredFocus: JComponent get() = flame

    init {
        summary.border = JBUI.Borders.empty(8, 10, 2, 10)
        summary.setCopyable(true)
        val controls = JPanel(FlowLayout(FlowLayout.LEFT, JBUI.scale(8), JBUI.scale(2)))
        search.textEditor.emptyText.text = "Find a function"
        search.textEditor.columns = 18
        ownCode.toolTipText = "Leave out the frames of Dovy's library, the runtime and C: their time goes to the function that called them"
        compare.toolTipText = "Show each function's change since another recording"
        controls.add(which)
        controls.add(search)
        controls.add(ownCode)
        controls.add(compare)
        // Beside the hint, where a narrow editor does not cut it.
        val legend = JPanel(FlowLayout(FlowLayout.RIGHT, JBUI.scale(8), 0))
        for (o in Origin.entries) legend.add(JBLabel(o.title, ColorIcon(JBUI.scale(10), FlameColors.of(o)), SwingConstants.LEFT))
        add(JPanel(BorderLayout()).apply {
            add(summary, BorderLayout.NORTH)
            add(controls, BorderLayout.CENTER)
        }, BorderLayout.NORTH)
        add(body, BorderLayout.CENTER)
        controls.isVisible = false

        detail.border = JBUI.Borders.empty(2, 10)
        detail.foreground = UIUtil.getContextHelpForeground()
        flame.onOpen = { n ->
            graph()?.let { g ->
                detail.text = if (n.parent == null) "Click a frame to open it, double-click for its source." else
                    "${n.name}: ${g.show(n.total)}, ${FlameGraph.percent(g.share(n.total))}. Esc or the top frame shows the whole graph."
            }
        }
        val tabs = JBTabbedPane()
        tabs.addTab("Call Tree", treePane)
        tabs.addTab("Functions", JBScrollPane(functions))
        tabs.addTab("Lines", JBScrollPane(lines))
        val split = OnePixelSplitter(true, 0.45f)
        split.firstComponent = JPanel(BorderLayout()).apply {
            add(JBScrollPane(flame).apply { border = JBUI.Borders.empty(0, 10) }, BorderLayout.CENTER)
            add(JPanel(BorderLayout()).apply {
                add(detail, BorderLayout.CENTER)
                add(legend, BorderLayout.EAST)
            }, BorderLayout.SOUTH)
        }
        split.secondComponent = tabs

        which.addActionListener { if (which.isEnabled) fill() }
        ownCode.addActionListener { fill() }
        compare.addActionListener { chooseOther() }
        search.addDocumentListener(object : DocumentAdapter() {
            override fun textChanged(e: DocumentEvent) {
                flame.find = search.text
                fillTables()
            }
        })

        load(file) { r ->
            recording = r
            if (r.isEmpty) {
                summary.text = "${r.summary()}: nothing was recorded"
                return@load
            }
            which.isEnabled = false
            r.graphs.forEach { which.addItem(it.name) }
            which.selectedIndex = r.graphs.indexOfFirst { it.stacks.isNotEmpty() }
            which.isEnabled = true
            which.isVisible = r.graphs.size > 1
            controls.isVisible = true
            body.add(split, BorderLayout.CENTER)
            fill()
            revalidate()
        }
    }

    /** Reads a recording away from the interface's thread; [use] gets it there. */
    private fun load(file: Path, use: (Recording) -> Unit) {
        ApplicationManager.getApplication().executeOnPooledThread {
            val (read, error) = try {
                Profiling.load(project, file) to null
            } catch (e: IllegalArgumentException) {
                null to e.message
            }
            ApplicationManager.getApplication().invokeLater({
                if (disposed) return@invokeLater
                if (read != null) use(read) else if (recording == null) {
                    summary.text = "${file.fileName} cannot be read: $error"
                    summary.icon = AllIcons.General.Error
                } else {
                    Messages.showErrorDialog(this, error, "Compare Recordings")
                }
            }, ModalityState.any())
        }
    }

    private fun graph(of: Recording? = recording): Graph? {
        val g = of?.graphs?.getOrNull(which.selectedIndex) ?: return null
        return if (ownCode.isSelected) g.projectOnly() else g
    }

    private fun fill() {
        val r = recording ?: return
        val g = graph() ?: return
        summary.text = r.summary() + (before?.let { " · compared with $beforeName" } ?: "")
        val root = g.tree()
        flame.show(g, root)
        treePane.setViewportView(callTree(g, root))
        fillTables()
    }

    private fun fillTables() {
        val g = graph() ?: return
        val old = before?.let { graph(it) }
        val find = search.text.trim()
        for ((table, title, key) in listOf(
            Triple(functions, "Function", { f: Frame -> f.name }),
            Triple(lines, "Line", { f: Frame -> f.place }),
        )) {
            val rows = (if (old == null) g.shares(key) else Recording.compare(g, old, key))
                .filter { find.isEmpty() || it.name.contains(find, ignoreCase = true) || it.place.contains(find, ignoreCase = true) }
            val columns = mutableListOf<ColumnInfo<Share, *>>(
                text(title, 360) { it.name },
                number("Own", { it.own.toDouble() }) { g.show(it.own) },
                number("Own %", { g.share(it.own) }) { FlameGraph.percent(g.share(it.own)) },
                number("Total", { it.total.toDouble() }) { g.show(it.total) },
                number("Total %", { g.share(it.total) }) { FlameGraph.percent(g.share(it.total)) },
            )
            if (old != null) {
                val change = { s: Share -> g.share(s.own) - (s.before ?: 0.0) }
                columns.add(1, number("Change", { kotlin.math.abs(change(it)) }) { (if (change(it) >= 0) "+" else "−") + FlameGraph.percent(kotlin.math.abs(change(it))) })
                columns.add(2, number("Before", { it.before ?: 0.0 }) { FlameGraph.percent(it.before ?: 0.0) })
            }
            if (table === functions) columns += text("Where", 260) { it.place }
            table.setModelAndUpdateColumns(ListTableModel(columns.toTypedArray(), rows, 1, SortOrder.DESCENDING))
            table.updateColumnSizes()
        }
    }

    private fun table() = TableView<Share>().apply {
        setShowGrid(false)
        emptyText.text = "Nothing here"
        opens(this) { selectedObject }
    }

    private fun text(name: String, width: Int, value: (Share) -> String) = object : ColumnInfo<Share, String>(name) {
        override fun valueOf(item: Share): String = value(item)
        override fun getComparator(): Comparator<Share> = compareBy(value)
        override fun getPreferredStringValue(): String = "m".repeat(width / 9)
    }

    private fun number(name: String, order: (Share) -> Double, value: (Share) -> String) = object : ColumnInfo<Share, String>(name) {
        override fun valueOf(item: Share): String = value(item)
        override fun getComparator(): Comparator<Share> = compareBy(order)
        override fun getRenderer(item: Share?): TableCellRenderer = RIGHT
        override fun getWidth(table: JTable): Int = JBUI.scale(84)
    }

    /** The whole execution from `main` in: each call with its time, opened along the way that took most. */
    private fun callTree(g: Graph, root: CallNode): JComponent {
        fun node(n: CallNode): DefaultMutableTreeNode = DefaultMutableTreeNode(n).apply { n.children.forEach { add(node(it)) } }
        val top = DefaultMutableTreeNode().apply { root.children.forEach { add(node(it)) } }
        fun column(name: String, value: (CallNode) -> String) = object : ColumnInfo<DefaultMutableTreeNode, String>(name) {
            override fun valueOf(item: DefaultMutableTreeNode): String = (item.userObject as? CallNode)?.let(value) ?: ""
        }
        val columns = arrayOf<ColumnInfo<*, *>>(
            TreeColumnInfo("Call"),
            column("Total") { g.show(it.total) },
            column("Total %") { FlameGraph.percent(g.share(it.total)) },
            column("Own") { g.show(it.own) },
            column("Where") { it.place },
        )
        val table = TreeTable(ListTreeTableModelOnColumns(top, columns))
        table.setRootVisible(false)
        table.tree.showsRootHandles = true
        table.setTreeCellRenderer(object : com.intellij.ui.ColoredTreeCellRenderer() {
            override fun customizeCellRenderer(
                tree: javax.swing.JTree, value: Any?, selected: Boolean, expanded: Boolean, leaf: Boolean, row: Int, focus: Boolean,
            ) {
                val n = (value as? DefaultMutableTreeNode)?.userObject as? CallNode ?: return
                icon = ColorIcon(JBUI.scale(8), FlameColors.of(n.origin))
                append(n.name)
            }
        })
        for (i in 1..3) table.columnModel.getColumn(i).apply {
            cellRenderer = RIGHT
            preferredWidth = JBUI.scale(84)
            maxWidth = JBUI.scale(120)
        }
        table.columnModel.getColumn(0).preferredWidth = JBUI.scale(520)
        table.columnModel.getColumn(4).preferredWidth = JBUI.scale(260)
        var at: DefaultMutableTreeNode? = top
        while (at != null) {
            table.tree.expandPath(TreePath(at.path))
            at = if (at.childCount > 0) at.getChildAt(0) as DefaultMutableTreeNode else null
        }
        opens(table) { (table.tree.getPathForRow(table.selectedRow)?.lastPathComponent as? DefaultMutableTreeNode)?.userObject as? CallNode }
        return table
    }

    /** A double click or F4 on a row of [table] opens its source; Enter too, where it does not open a branch. */
    private fun opens(table: JTable, selected: () -> Placed?) {
        object : DoubleClickListener() {
            override fun onDoubleClick(event: MouseEvent): Boolean {
                val row = selected() ?: return false
                open(row)
                return true
            }
        }.installOn(table)
        table.addKeyListener(object : KeyAdapter() {
            override fun keyPressed(e: KeyEvent) {
                if (e.keyCode == KeyEvent.VK_F4 || e.keyCode == KeyEvent.VK_ENTER) {
                    selected()?.let(::open)
                    e.consume()
                }
            }
        })
    }

    private fun open(row: Placed) {
        val (path, line) = places.find(row.place) ?: run {
            detail.text = if (row.origin == Origin.PROJECT) "${row.place} is not on this machine." else
                "${row.name} is not in your code: its callers, above it in the tree, are."
            return
        }
        val found = LocalFileSystem.getInstance().refreshAndFindFileByNioFile(path) ?: return
        OpenFileDescriptor(project, found, line, 0).navigate(true)
    }

    private fun chooseOther() {
        val r = recording ?: return
        val descriptor = FileChooserDescriptorFactory.createSingleFileDescriptor("dovyrec").withTitle("The Recording to Compare With")
        val near = LocalFileSystem.getInstance().refreshAndFindFileByNioFile(file.parent)
        val chosen = FileChooser.chooseFile(descriptor, project, near) ?: return
        load(chosen.toNioPath()) { other ->
            if (other.kind != r.kind) {
                Messages.showErrorDialog(this, "${chosen.name} holds ${other.title.lowercase()}, this one ${r.title.lowercase()}.", "Compare Recordings")
                return@load
            }
            before = other
            beforeName = chosen.name
            fill()
        }
    }

    override fun dispose() {
        disposed = true
    }

    private companion object {
        val RIGHT = DefaultTableCellRenderer().apply { horizontalAlignment = SwingConstants.RIGHT }
    }
}

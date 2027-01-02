// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

import com.intellij.icons.AllIcons
import com.intellij.openapi.Disposable
import com.intellij.openapi.util.Disposer
import com.intellij.openapi.actionSystem.ActionManager
import com.intellij.openapi.actionSystem.IdeActions
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.ModalityState
import com.intellij.openapi.editor.colors.EditorColors
import com.intellij.openapi.editor.markup.HighlighterLayer
import com.intellij.openapi.editor.markup.RangeHighlighter
import com.intellij.openapi.fileChooser.FileChooser
import com.intellij.openapi.fileChooser.FileChooserDescriptorFactory
import com.intellij.openapi.fileEditor.FileDocumentManager
import com.intellij.openapi.fileEditor.FileEditor
import com.intellij.openapi.fileEditor.FileEditorPolicy
import com.intellij.openapi.fileEditor.FileEditorProvider
import com.intellij.openapi.fileEditor.FileEditorState
import com.intellij.openapi.fileEditor.OpenFileDescriptor
import com.intellij.openapi.fileEditor.TextEditor
import com.intellij.openapi.fileEditor.ex.FileEditorManagerEx
import com.intellij.openapi.fileEditor.ex.FileEditorOpenRequest
import com.intellij.openapi.fileTypes.FileType
import com.intellij.openapi.project.DumbAware
import com.intellij.openapi.project.DumbAwareAction
import com.intellij.openapi.project.Project
import com.intellij.openapi.roots.ProjectRootManager
import com.intellij.openapi.ui.ComboBox
import com.intellij.openapi.ui.Messages
import com.intellij.openapi.util.UserDataHolderBase
import com.intellij.openapi.util.text.StringUtil
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.openapi.vfs.toNioPathOrNull
import com.intellij.ui.DocumentAdapter
import com.intellij.ui.OnePixelSplitter
import com.intellij.ui.SearchTextField
import com.intellij.ui.TableUtil
import com.intellij.ui.components.JBCheckBox
import com.intellij.ui.components.JBLabel
import com.intellij.ui.components.JBScrollPane
import com.intellij.ui.components.JBTabbedPane
import com.intellij.ui.table.TableView
import com.intellij.ui.treeStructure.treetable.ListTreeTableModelOnColumns
import com.intellij.ui.treeStructure.treetable.TreeColumnInfo
import com.intellij.ui.treeStructure.treetable.TreeTable
import com.intellij.util.Alarm
import com.intellij.util.ui.ColorIcon
import com.intellij.util.ui.ColumnInfo
import com.intellij.util.ui.JBUI
import com.intellij.util.ui.ListTableModel
import com.intellij.util.ui.UIUtil
import com.intellij.util.ui.WrapLayout
import com.intellij.util.ui.tree.TreeUtil
import dev.dovy.intellij.preview.Previews
import java.awt.BorderLayout
import java.awt.Dimension
import java.awt.FlowLayout
import java.awt.event.ComponentAdapter
import java.awt.event.ComponentEvent
import java.awt.event.KeyAdapter
import java.awt.event.KeyEvent
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import java.beans.PropertyChangeListener
import java.nio.file.Path
import java.util.concurrent.atomic.AtomicInteger
import javax.swing.Icon
import javax.swing.JButton
import javax.swing.JComponent
import javax.swing.JPanel
import javax.swing.JTable
import javax.swing.SortOrder
import javax.swing.SwingConstants
import javax.swing.SwingUtilities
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
    override fun dispose() = Disposer.dispose(view)
}

/** Where the lines of a recording are on this machine. */
class Places(private val bases: List<Path>, private val library: (String) -> Path? = { null }) {
    private val sources = mutableMapOf<String, Path>()

    /**
     * The file and line (from 0) of `src/main.dovy:12`; null for what is not
     * here. The library's sources are asked of `dovy`: not on the
     * interface's thread.
     */
    fun find(place: String): Pair<Path, Int>? {
        if (place.isEmpty()) return null
        val cut = place.lastIndexOf(':')
        val line = if (cut > 0) place.substring(cut + 1).toIntOrNull() else null
        val name = if (line != null) place.substring(0, cut) else place
        if (name.startsWith("<")) {
            // The system may have cleared its temporary files since.
            val source = synchronized(sources) {
                sources[name]?.takeIf { it.toFile().isFile } ?: library(name)?.also { sources[name] = it }
            } ?: return null
            return source to ((line ?: 1) - 1).coerceAtLeast(0)
        }
        val path = Path.of(name)
        val all = if (path.isAbsolute) listOf(path) else bases.map { it.resolve(path).normalize() }
        val file = all.firstOrNull { it.toFile().isFile } ?: return null
        return file to ((line ?: 1) - 1).coerceAtLeast(0)
    }

    companion object {
        /** Paths are from the project's directory, which a recording in its `target` is below. */
        fun of(project: Project, recording: Path): Places {
            val roots = ProjectRootManager.getInstance(project).contentRoots.mapNotNull { runCatching { it.toNioPath() }.getOrNull() }
            return Places((listOfNotNull(Previews.projectRoot(recording.parent), project.basePath?.let { Path.of(it) }) + roots).distinct()) {
                Profiling.librarySource(project, it)
            }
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
    private val flame = FlameGraph { open(it, true) }
    private val treePane = JBScrollPane()
    private val functions: TableView<Share> = table(ofLines = false)
    private val lines: TableView<Share> = table(ofLines = true)
    private val body = JPanel(BorderLayout())
    private var recording: Recording? = null
    private var disposed = false
    private var calls: TreeTable? = null

    /** The requests for a source: only the last one is answered. */
    private val asked = AtomicInteger()
    private val soon = Alarm(Alarm.ThreadToUse.SWING_THREAD, this)
    private var mark: RangeHighlighter? = null

    val preferredFocus: JComponent get() = flame

    /** Little, for a source beside it to have half of the width. */
    override fun getMinimumSize(): Dimension = JBUI.size(200, 120)

    init {
        summary.border = JBUI.Borders.empty(8, 10, 2, 10)
        summary.setCopyable(true)
        val controls = JPanel(WrapLayout(FlowLayout.LEFT, JBUI.scale(8), JBUI.scale(2)))
        search.textEditor.emptyText.text = "Find a function"
        search.textEditor.columns = 18
        ownCode.toolTipText = "Leave out the frames of Dovy's library, the runtime and C: their time goes to the function that called them"
        compare.toolTipText = "Show each function's change since another recording"
        controls.add(which)
        controls.add(search)
        controls.add(ownCode)
        controls.add(compare)
        // Under the hint: an editor beside a source is narrow.
        val legend = JPanel(WrapLayout(FlowLayout.LEFT, JBUI.scale(8), 0))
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
                detail.text = if (n.parent == null) "Click a frame to enlarge it, double-click it for its source. A click on a row shows its source." else
                    "${n.name}: ${g.show(n.total)}, ${FlameGraph.percent(g.share(n.total))}. Esc or the top frame shows the whole graph."
            }
        }
        flame.onPick = ::choose
        val tabs = JBTabbedPane()
        tabs.addTab("Call Tree", treePane)
        tabs.addTab("Functions", JBScrollPane(functions))
        tabs.addTab("Lines", JBScrollPane(lines))
        val split = OnePixelSplitter(true, 0.45f)
        split.firstComponent = JPanel(BorderLayout()).apply {
            add(JBScrollPane(flame).apply { border = JBUI.Borders.empty(0, 10) }, BorderLayout.CENTER)
            add(JPanel(BorderLayout()).apply {
                add(detail, BorderLayout.CENTER)
                add(legend, BorderLayout.SOUTH)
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

        load(null) { r ->
            recording = r
            DovyLineTimes.getInstance(project).opened(file)
            if (r.isEmpty) {
                summary.text = "${r.summary}: nothing was recorded"
                return@load
            }
            which.isEnabled = false
            r.graphs.forEach { which.addItem(it.name) }
            which.selectedIndex = r.graphs.indexOfFirst { it.total > 0 }.coerceAtLeast(0)
            which.isEnabled = true
            which.isVisible = r.graphs.size > 1
            controls.isVisible = true
            body.add(split, BorderLayout.CENTER)
            fill()
            revalidate()
        }
    }

    /** Reads [file] away from the interface's thread, with the change since [against]; [use] gets it there. */
    private fun load(against: Path?, use: (Recording) -> Unit) {
        ApplicationManager.getApplication().executeOnPooledThread {
            val (read, error) = try {
                Profiling.load(project, file, against) to null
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

    private fun graph(): Graph? = recording?.graphs?.getOrNull(which.selectedIndex)

    private fun side(g: Graph): Side = if (ownCode.isSelected) g.own else g.all

    private fun fill() {
        val r = recording ?: return
        val g = graph() ?: return
        summary.text = r.summary
        val root = side(g).root
        flame.show(g, root)
        treePane.setViewportView(callTree(g, root))
        fillTables()
    }

    private fun fillTables() {
        val g = graph() ?: return
        val compared = recording?.compared == true
        val find = search.text.trim()
        for ((table, title, all) in listOf(
            Triple(functions, "Function", side(g).functions),
            Triple(lines, "Line", side(g).lines),
        )) {
            val rows = all.filter { find.isEmpty() || it.name.contains(find, ignoreCase = true) || it.place.contains(find, ignoreCase = true) }
            val columns = mutableListOf<ColumnInfo<Share, *>>(
                text(title, 360) { it.name },
                number("Own", { it.own.toDouble() }) { g.show(it.own) },
                number("Own %", { g.share(it.own) }) { FlameGraph.percent(g.share(it.own)) },
                number("Total", { it.total.toDouble() }) { g.show(it.total) },
                number("Total %", { g.share(it.total) }) { FlameGraph.percent(g.share(it.total)) },
            )
            if (compared) {
                val change = { s: Share -> g.share(s.own) - (s.before ?: 0.0) }
                columns.add(1, number("Change", { kotlin.math.abs(change(it)) }) { (if (change(it) >= 0) "+" else "−") + FlameGraph.percent(kotlin.math.abs(change(it))) })
                columns.add(2, number("Before", { it.before ?: 0.0 }) { FlameGraph.percent(it.before ?: 0.0) })
            }
            if (table === functions) columns += text("Where", 260) { it.place }
            table.setModelAndUpdateColumns(ListTableModel(columns.toTypedArray(), rows, 1, SortOrder.DESCENDING))
            table.updateColumnSizes()
            fit(table)
        }
    }

    private fun table(ofLines: Boolean) = object : TableView<Share>() {
        override fun getToolTipText(e: MouseEvent): String? = tip(rowAtPoint(e.point).takeIf { it >= 0 }?.let { getRow(it) })
    }.apply {
        setShowGrid(false)
        emptyText.text = "Nothing here"
        opens(this, { selectedObject }, ofLines)
        fits(this)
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
        fun call(table: TreeTable, row: Int) = (table.tree.getPathForRow(row)?.lastPathComponent as? DefaultMutableTreeNode)?.userObject as? CallNode
        val table = object : TreeTable(ListTreeTableModelOnColumns(top, columns)) {
            override fun getToolTipText(e: MouseEvent): String? = tip(call(this, rowAtPoint(e.point)))
        }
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
        for (i in 1..3) table.columnModel.getColumn(i).cellRenderer = RIGHT
        fits(table)
        var at: DefaultMutableTreeNode? = top
        while (at != null) {
            table.tree.expandPath(TreePath(at.path))
            at = if (at.childCount > 0) at.getChildAt(0) as DefaultMutableTreeNode else null
        }
        opens(table, { call(table, table.selectedRow) }) { e ->
            // The arrow of a row only opens and closes it. The tree draws the
            // first column, so it has the table's coordinates there.
            table.columnAtPoint(e.point) != 0 || !TreeUtil.isLocationInExpandControl(table.tree, e.x, e.y)
        }
        calls = table
        return table
    }

    /** The whole name of a row and its place, which a narrow view cuts or leaves out. */
    private fun tip(row: Placed?): String? =
        row?.let { listOf(it.name, it.place).filter(String::isNotEmpty).distinct().joinToString("<br>", "<html>") { t -> StringUtil.escapeXmlEntities(t) } }

    /** Keeps room for the names of [table] at every width. */
    private fun fits(table: JTable) = table.addComponentListener(object : ComponentAdapter() {
        override fun componentResized(e: ComponentEvent) = fit(table)
    })

    private fun fit(table: JTable) {
        if (table.width <= 0) return
        val columns = table.columnModel.columns.toList()
        val widths = Columns.fit((table.width / JBUI.scale(1f)).toInt(), columns.map { table.model.getColumnName(it.modelIndex) })
        for ((column, width) in columns.zip(widths)) {
            // A column with no width is hidden.
            column.minWidth = 0
            column.maxWidth = if (width == 0) 0 else Int.MAX_VALUE
            column.preferredWidth = JBUI.scale(width)
        }
    }

    /** Selects the row of [n], a frame of the graph, in the tree and among the functions. */
    private fun choose(n: CallNode) {
        functions.clearSelection()
        functions.items.firstOrNull { it.name == n.name }?.let {
            functions.selection = listOf(it)
            TableUtil.scrollSelectionToVisible(functions)
        }
        val table = calls ?: return
        var at = table.tree.model.root as DefaultMutableTreeNode
        for (call in generateSequence(n) { it.parent }.toList().asReversed().drop(1)) {
            at = at.children().asSequence().map { it as DefaultMutableTreeNode }.firstOrNull { it.userObject === call } ?: return
        }
        val path = TreePath(at.path)
        table.tree.expandPath(path.parentPath)
        val row = table.tree.getRowForPath(path)
        if (n.parent == null || row < 0) return table.clearSelection()
        table.setRowSelectionInterval(row, row)
        TableUtil.scrollSelectionToVisible(table)
    }

    /**
     * A click on a row of [table], the arrow keys and Enter show its source
     * and leave the keyboard in the table; a double click, and the keys of
     * Jump to Source, go into it. [lines]: the rows are lines, not functions.
     */
    private fun opens(table: JTable, selected: () -> Placed?, lines: Boolean = false, onRow: (MouseEvent) -> Boolean = { true }) {
        table.addMouseListener(object : MouseAdapter() {
            override fun mouseClicked(e: MouseEvent) {
                if (!SwingUtilities.isLeftMouseButton(e) || table.rowAtPoint(e.point) < 0 || !onRow(e)) return
                selected()?.let { open(it, e.clickCount == 2, lines) }
            }
        })
        table.addKeyListener(object : KeyAdapter() {
            override fun keyPressed(e: KeyEvent) {
                if (e.keyCode == KeyEvent.VK_ENTER && e.modifiersEx == 0) {
                    selected()?.let { open(it, false, lines) }
                    e.consume()
                    return
                }
                val was = selected()
                // Once the key has moved the selection, and not for each row that a held key passes.
                SwingUtilities.invokeLater {
                    if (disposed || selected() === was) return@invokeLater
                    soon.cancelAllRequests()
                    soon.addRequest({ selected()?.let { open(it, false, lines) } }, 120)
                }
            }
        })
        val keys = ActionManager.getInstance().getAction(IdeActions.ACTION_EDIT_SOURCE)?.shortcutSet ?: return
        DumbAwareAction.create { selected()?.let { open(it, true, lines) } }.registerCustomShortcutSet(keys, table)
    }

    /** Shows where [row] is declared, or the line itself when it is a [line]; [enter] goes into the source. */
    private fun open(row: Placed, enter: Boolean, line: Boolean = false) {
        val turn = asked.incrementAndGet()
        soon.cancelAllRequests()
        ApplicationManager.getApplication().executeOnPooledThread {
            val place = places.find(row.place)
            val source = place?.first?.let { LocalFileSystem.getInstance().refreshAndFindFileByNioFile(it) }
            ApplicationManager.getApplication().invokeLater({
                if (disposed || project.isDisposed || turn != asked.get()) return@invokeLater
                if (place == null || source == null) {
                    detail.text = when {
                        row.parentless() -> "This is the whole program."
                        row.origin == Origin.PROJECT -> "${row.place} is not on this machine."
                        row.origin == Origin.LIBRARY -> "This version of Dovy does not show the source of ${row.name}."
                        else -> "${row.name} has no Dovy source: it is the runtime's, C's or the system's."
                    }
                    return@invokeLater
                }
                detail.text = if (line) row.place else "${row.name}: ${row.place}"
                val lines = FileDocumentManager.getInstance().getDocument(source)?.immutableCharSequence?.lines() ?: return@invokeLater
                show(source, if (line) place.second else Declaration.find(lines, row.name, place.second), enter)
            }, ModalityState.any())
        }
    }

    private fun Placed.parentless() = this is CallNode && parent == null

    /** Shows [line] of [source] beside the recording, which stays in sight. */
    private fun show(source: VirtualFile, line: Int, enter: Boolean) {
        val at = OpenFileDescriptor(project, source, line, 0)
        val manager = FileEditorManagerEx.getInstanceEx(project)
        val windows = manager.windows
        val mine = windows.firstOrNull { w -> w.selectedFile?.let { it.toNioPathOrNull() == file } == true }
        if (mine == null) {
            at.navigate(enter)
        } else {
            val others = windows.filter { it !== mine }
            val beside = others.firstOrNull { it.isFileOpen(source) } ?: others.firstOrNull()
                ?: mine.split(SwingConstants.VERTICAL, true, source, false) ?: return at.navigate(enter)
            manager.openFile(source, FileEditorOpenRequest(targetWindow = beside, reuseOpen = true, usePreviewTab = true, requestFocus = enter))
        }
        val editors = manager.getAllEditors(source).filterIsInstance<TextEditor>()
        val editor = editors.firstOrNull { it.component.isShowing } ?: editors.firstOrNull() ?: return
        at.navigateIn(editor.editor)
        unmark()
        mark = editor.editor.markupModel.addLineHighlighter(
            EditorColors.SEARCH_RESULT_ATTRIBUTES, line.coerceIn(0, maxOf(0, editor.editor.document.lineCount - 1)), HighlighterLayer.SELECTION - 1,
        )
    }

    private fun unmark() {
        mark?.takeIf { it.isValid }?.dispose()
        mark = null
    }

    private fun chooseOther() {
        val descriptor = FileChooserDescriptorFactory.createSingleFileDescriptor("dovyrec").withTitle("The Recording to Compare With")
        val near = LocalFileSystem.getInstance().refreshAndFindFileByNioFile(file.parent)
        val chosen = FileChooser.chooseFile(descriptor, project, near) ?: return
        load(chosen.toNioPath()) { r ->
            recording = r
            fill()
        }
    }

    override fun dispose() {
        disposed = true
        unmark()
    }

    private companion object {
        val RIGHT = DefaultTableCellRenderer().apply { horizontalAlignment = SwingConstants.RIGHT }
    }
}

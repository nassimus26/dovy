// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.toolchain

import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.ModalityState
import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.DialogWrapper
import com.intellij.ui.ColoredTableCellRenderer
import com.intellij.ui.JBColor
import com.intellij.ui.ScrollPaneFactory
import com.intellij.ui.SimpleTextAttributes
import com.intellij.ui.components.JBCheckBox
import com.intellij.ui.components.JBLabel
import com.intellij.ui.components.JBRadioButton
import com.intellij.ui.table.TableView
import com.intellij.util.ui.ColumnInfo
import com.intellij.util.ui.JBUI
import com.intellij.util.ui.ListTableModel
import com.intellij.util.ui.UIUtil
import java.awt.BorderLayout
import java.awt.FlowLayout
import java.nio.file.Path
import javax.swing.ButtonGroup
import javax.swing.JComponent
import javax.swing.JPanel
import javax.swing.JTable
import javax.swing.ListSelectionModel
import javax.swing.table.TableCellRenderer

/**
 * Download Dovy…: every release of Dovy, newest first (from GitHub and the
 * dovy.cc mirror), with its date, size, source, whether it is downloaded
 * and whether it fits the project's `[package] dovy`, as IntelliJ's JDK
 * download dialog lists JDKs. The chosen one is downloaded with progress,
 * checked against its SHA-256, and becomes the toolchain in use.
 */
class DovyDownloadDialog private constructor(
    private val project: Project?,
    private val applyChoice: Boolean,
) : DialogWrapper(project, true) {
    private val req = DovyToolchain.requirement(project)
    private val assetName = DovyToolchain.asset()
    private var releases: List<DovyRelease> = emptyList()
    private val model = ListTableModel<ReleaseRow>(
        column("Version") { it.version.toString() },
        column("Date") { it.release.date },
        column("Size") { ReleaseRows.size(it.asset?.size ?: 0) },
        column("Source") { it.release.sourceLabel.ifEmpty { "This machine" } },
        column("Status") {
            when {
                it.installed != null -> "Downloaded"
                it.asset == null -> "No build for this machine"
                it.release.channel != ReleaseChannel.STABLE -> it.release.channel.label
                else -> ""
            }
        },
        column("dovy.toml") {
            when (it.matches) {
                true -> "Fits $req"
                false -> "Not $req"
                null -> ""
            }
        },
    )
    private val table = TableView(model)
    private val prereleases = JBCheckBox("Show pre-releases and nightly builds")
    private val forAll = JBRadioButton("For all projects", true)
    private val forProject = JBRadioButton("For this project only")
    private val status = JBLabel(" ").apply { componentStyle = UIUtil.ComponentStyle.SMALL }

    init {
        title = "Download Dovy"
        setOKButtonText("Download")
        isOKActionEnabled = false
        table.setSelectionMode(ListSelectionModel.SINGLE_SELECTION)
        table.emptyText.text = "Loading the list of Dovy releases…"
        table.selectionModel.addListSelectionListener { updateButton() }
        prereleases.addActionListener { fillRows() }
        ButtonGroup().apply { add(forAll); add(forProject) }
        if (req != null) forProject.isSelected = true
        init()
        load()
    }

    private fun column(name: String, value: (ReleaseRow) -> String) = object : ColumnInfo<ReleaseRow, String>(name) {
        override fun valueOf(item: ReleaseRow): String = value(item)

        override fun getRenderer(item: ReleaseRow?): TableCellRenderer = object : ColoredTableCellRenderer() {
            override fun customizeCellRenderer(t: JTable, v: Any?, selected: Boolean, focus: Boolean, row: Int, col: Int) {
                val text = v?.toString().orEmpty()
                val attrs = when {
                    item == null -> SimpleTextAttributes.REGULAR_ATTRIBUTES
                    !item.downloadable -> SimpleTextAttributes.GRAYED_ATTRIBUTES
                    name == "Version" && item.matches == true -> SimpleTextAttributes.REGULAR_BOLD_ATTRIBUTES
                    name == "Status" && item.installed != null -> SimpleTextAttributes(SimpleTextAttributes.STYLE_PLAIN, JBColor.GREEN.darker())
                    name == "dovy.toml" && item.matches == false -> SimpleTextAttributes.ERROR_ATTRIBUTES
                    else -> SimpleTextAttributes.REGULAR_ATTRIBUTES
                }
                append(text, attrs)
            }
        }
    }

    override fun createCenterPanel(): JComponent {
        val panel = JPanel(BorderLayout(0, JBUI.scale(6)))
        val top = JPanel(BorderLayout())
        top.add(
            JBLabel(
                if (req != null) "This project's dovy.toml asks for dovy $req. Downloads go to ${DovyToolchain.home}."
                else "Downloads go to ${DovyToolchain.home}, shared with VS Code and the dovy command.",
            ),
            BorderLayout.CENTER,
        )
        top.add(prereleases, BorderLayout.EAST)
        panel.add(top, BorderLayout.NORTH)
        panel.add(ScrollPaneFactory.createScrollPane(table).apply { preferredSize = JBUI.size(720, 320) }, BorderLayout.CENTER)
        val bottom = JPanel(BorderLayout())
        if (applyChoice && project != null && !project.isDefault) {
            val use = JPanel(FlowLayout(FlowLayout.LEFT, JBUI.scale(8), 0))
            use.add(JBLabel("Use it:"))
            use.add(forAll)
            use.add(forProject)
            bottom.add(use, BorderLayout.NORTH)
        }
        bottom.add(status, BorderLayout.SOUTH)
        panel.add(bottom, BorderLayout.SOUTH)
        return panel
    }

    override fun getPreferredFocusedComponent(): JComponent = table

    private fun load() {
        val modality = ModalityState.any()
        ApplicationManager.getApplication().executeOnPooledThread {
            val fetched = runCatching { DovyToolchain.fetchReleases(null) }
                .getOrElse { Releases(emptyList(), listOf(it.message ?: it.toString())) }
            ApplicationManager.getApplication().invokeLater({
                if (isDisposed) return@invokeLater
                releases = fetched.releases
                status.text = when {
                    fetched.errors.isEmpty() -> " "
                    fetched.releases.isEmpty() -> "Could not list the releases. ${fetched.errors.joinToString("; ")}"
                    else -> "Listed without ${fetched.errors.joinToString("; ")}"
                }
                if (fetched.releases.isEmpty()) table.emptyText.text = "No release could be listed; the downloaded ones are below"
                fillRows()
            }, modality)
        }
    }

    private fun fillRows() {
        val selected = table.selectedObject?.version
        val rows = ReleaseRows.of(releases, DovyToolchain.downloaded(), req, assetName, prereleases.isSelected)
        model.items = rows
        if (rows.isEmpty() && releases.isNotEmpty()) table.emptyText.text = "No release; show the pre-releases?"
        val pick = rows.firstOrNull { it.version == selected } ?: ReleaseRows.preferred(rows)
        if (pick != null) table.setSelection(listOf(pick))
        updateButton()
    }

    private fun updateButton() {
        val row = table.selectedObject
        isOKActionEnabled = row?.downloadable == true
        setOKButtonText(if (row?.installed != null) "Use" else "Download")
    }

    /** The row chosen, once the dialog closed with OK. */
    val chosen: ReleaseRow? get() = table.selectedObject

    val projectOnly: Boolean get() = forProject.isSelected

    companion object {
        /**
         * Shows the dialog; the release chosen is downloaded (unless it is
         * already) and, when [applyChoice], used for the IDE or the project.
         * [then] gets the binary on the UI thread.
         */
        fun show(project: Project?, applyChoice: Boolean = true, then: (Path) -> Unit = {}) {
            val dialog = DovyDownloadDialog(project, applyChoice)
            if (!dialog.showAndGet()) return
            val row = dialog.chosen ?: return
            val installed = row.installed
            if (installed != null) {
                if (applyChoice) DovyToolchain.use(installed, project, dialog.projectOnly)
                then(installed)
            } else if (applyChoice) {
                DovyToolchain.downloadAndUse(project, row.release, dialog.projectOnly, then)
            } else {
                DovyToolchain.download(project, row.release, then)
            }
        }
    }
}

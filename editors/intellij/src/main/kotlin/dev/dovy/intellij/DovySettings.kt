// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.execution.configurations.PathEnvironmentVariableUtil
import com.intellij.icons.AllIcons
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.ModalityState
import com.intellij.openapi.components.PersistentStateComponent
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.State
import com.intellij.openapi.components.Storage
import com.intellij.openapi.components.StoragePathMacros
import com.intellij.openapi.fileChooser.FileChooser
import com.intellij.openapi.fileChooser.FileChooserDescriptorFactory
import com.intellij.openapi.options.Configurable
import com.intellij.openapi.project.DumbAwareAction
import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.ComboBox
import com.intellij.openapi.ui.Messages
import com.intellij.openapi.ui.TextFieldWithBrowseButton
import com.intellij.openapi.util.SystemInfo
import com.intellij.ui.ColoredListCellRenderer
import com.intellij.ui.SimpleTextAttributes
import com.intellij.ui.ToolbarDecorator
import com.intellij.ui.components.JBCheckBox
import com.intellij.ui.components.JBLabel
import com.intellij.ui.components.JBList
import com.intellij.util.ui.FormBuilder
import com.intellij.util.ui.UIUtil
import dev.dovy.intellij.toolchain.DovyDownloadDialog
import dev.dovy.intellij.toolchain.DovyToolchain
import dev.dovy.intellij.toolchain.ToolchainEntry
import dev.dovy.intellij.toolchain.ToolchainKind
import dev.dovy.intellij.toolchain.VersionReq
import java.io.File
import java.nio.file.Path
import javax.swing.DefaultComboBoxModel
import javax.swing.DefaultListModel
import javax.swing.JComponent
import javax.swing.JList
import javax.swing.ListSelectionModel

/** Application settings: which `dovy` and `lldb-dap` to use. */
@Service(Service.Level.APP)
@State(name = "DovySettings", storages = [Storage("dovy.xml")])
class DovySettings : PersistentStateComponent<DovySettings.State> {
    class State {
        var dovyPath: String = ""
        var lldbDapPath: String = ""
        var languageServer: Boolean = true
        var lineTimes: Boolean = true
        /** Toolchains added by hand (Add Local…) to the settings' list. */
        var customToolchains: MutableList<String> = mutableListOf()
    }

    private var state = State()

    override fun getState(): State = state
    override fun loadState(state: State) {
        this.state = state
    }

    var dovyPath: String
        get() = state.dovyPath
        set(value) { state.dovyPath = value.trim() }

    var lldbDapPath: String
        get() = state.lldbDapPath
        set(value) { state.lldbDapPath = value.trim() }

    var languageServer: Boolean
        get() = state.languageServer
        set(value) { state.languageServer = value }

    /** Whether the sources show the times of the last recording. */
    var lineTimes: Boolean
        get() = state.lineTimes
        set(value) { state.lineTimes = value }

    var customToolchains: List<String>
        get() = state.customToolchains.toList()
        set(value) { state.customToolchains = value.distinct().toMutableList() }

    companion object {
        fun getInstance(): DovySettings = ApplicationManager.getApplication().getService(DovySettings::class.java)

        private val exe = if (SystemInfo.isWindows) "dovy.exe" else "dovy"

        /**
         * The `dovy` binary: the project's own choice, then the IDE's, then
         * `dovy` on the PATH, then the usual install places (the IDE started
         * from the Dock does not see the shell's PATH on macOS).
         */
        fun dovyExecutable(project: Project? = null): String {
            val own = project?.takeIf { !it.isDisposed && !it.isDefault }?.let { DovyProjectSettings.getInstance(it).dovyPath }.orEmpty()
            if (own.isNotEmpty()) return expandHome(own)
            val configured = getInstance().dovyPath
            if (configured.isNotEmpty()) return expandHome(configured)
            return automatic()
        }

        /** What an empty setting means: `dovy` on the PATH, then the install places. */
        fun automatic(): String {
            PathEnvironmentVariableUtil.findInPath(exe)?.let { return it.absolutePath }
            val home = System.getProperty("user.home")
            listOf("$home/.dovy/bin/$exe", "$home/.cargo/bin/$exe", "/opt/homebrew/bin/$exe", "/usr/local/bin/$exe")
                .firstOrNull { File(it).canExecute() }
                ?.let { return it }
            return exe
        }

        fun expandHome(path: String): String =
            if (path == "~" || path.startsWith("~/")) System.getProperty("user.home") + path.substring(1) else path
    }
}

/** The project's own toolchain, kept in the workspace file (a path on this machine, not shared). */
@Service(Service.Level.PROJECT)
@State(name = "DovyProjectSettings", storages = [Storage(StoragePathMacros.WORKSPACE_FILE)])
class DovyProjectSettings : PersistentStateComponent<DovyProjectSettings.State> {
    class State {
        /** Empty: the IDE's toolchain. */
        var dovyPath: String = ""
    }

    private var state = State()

    override fun getState(): State = state
    override fun loadState(state: State) {
        this.state = state
    }

    var dovyPath: String
        get() = state.dovyPath
        set(value) { state.dovyPath = value.trim() }

    companion object {
        fun getInstance(project: Project): DovyProjectSettings = project.getService(DovyProjectSettings::class.java)
    }
}

/** A choice in the toolchain combo boxes: a path, or "" for the default. */
private data class Choice(val path: String, val label: String, val entry: ToolchainEntry? = null) {
    override fun toString(): String = label
}

/**
 * Settings > Languages & Frameworks > Dovy: the toolchains (downloaded,
 * on the PATH, local checkouts, added by hand), "+" to download one from
 * the list of releases, "−" to delete a downloaded one, and which one the
 * IDE and this project use.
 */
class DovySettingsConfigurable(private val project: Project) : Configurable {
    private val listModel = DefaultListModel<ToolchainEntry>()
    private val list = JBList(listModel)
    private val ideCombo = ComboBox<Choice>()
    private val projectCombo = ComboBox<Choice>()
    private val lldbField = TextFieldWithBrowseButton()
    private val serverBox = JBCheckBox("Start the language server (dovy lsp) for .dovy files")
    private val hasProject = !project.isDefault
    private val req: VersionReq? = if (hasProject) DovyToolchain.requirement(project) else null
    private var custom = DovySettings.getInstance().customToolchains
    private var idePath = DovySettings.getInstance().dovyPath
    private var projectPath = if (hasProject) DovyProjectSettings.getInstance(project).dovyPath else ""

    override fun getDisplayName(): String = "Dovy"

    override fun createComponent(): JComponent {
        list.selectionMode = ListSelectionModel.SINGLE_SELECTION
        list.emptyText.text = "Looking for dovy toolchains…"
        list.cellRenderer = object : ColoredListCellRenderer<ToolchainEntry>() {
            override fun customizeCellRenderer(l: JList<out ToolchainEntry>, e: ToolchainEntry?, index: Int, selected: Boolean, focus: Boolean) {
                if (e == null) return
                icon = DovyIcons.FILE
                append(e.title, if (e.version == null) SimpleTextAttributes.ERROR_ATTRIBUTES else SimpleTextAttributes.REGULAR_BOLD_ATTRIBUTES)
                append("   ${e.kind.label}", SimpleTextAttributes.GRAYED_ATTRIBUTES)
                if (req != null && e.version != null) {
                    if (req.matches(e.version)) append("   fits dovy.toml ($req)", SimpleTextAttributes.GRAYED_SMALL_ATTRIBUTES)
                    else append("   dovy.toml asks for $req", SimpleTextAttributes.ERROR_ATTRIBUTES)
                }
                if (e.version == null) append("   does not run", SimpleTextAttributes.ERROR_ATTRIBUTES)
                append("   ${e.path}", SimpleTextAttributes.GRAY_SMALL_ATTRIBUTES)
            }
        }
        val decorated = ToolbarDecorator.createDecorator(list)
            .setAddAction { DovyDownloadDialog.show(project, applyChoice = false) { bin -> refresh(select = bin.toString()) } }
            .setAddActionName("Download Dovy…")
            .setRemoveAction { removeSelected() }
            .setRemoveActionName("Delete the downloaded toolchain")
            .setRemoveActionUpdater { list.selectedValue?.kind == ToolchainKind.DOWNLOADED || list.selectedValue?.kind == ToolchainKind.CUSTOM }
            .addExtraAction(object : DumbAwareAction("Add Local…", "Add a dovy binary built or installed by hand", AllIcons.Nodes.Folder) {
                override fun actionPerformed(e: AnActionEvent) = addLocal()
            })
            .addExtraAction(object : DumbAwareAction("Refresh", "Look for toolchains again", AllIcons.Actions.Refresh) {
                override fun actionPerformed(e: AnActionEvent) = refresh()
            })
            .disableUpDownActions()
            .createPanel()

        lldbField.addBrowseFolderListener(null, FileChooserDescriptorFactory.createSingleFileNoJarsDescriptor().withTitle("The lldb-dap Binary"))
        val form = FormBuilder.createFormBuilder()
            .addLabeledComponentFillVertically("Toolchains:", decorated)
            .addComponentToRightColumn(small("+ downloads a release of Dovy; they go to ${DovyToolchain.home}, shared with VS Code and `dovy`."))
            .addLabeledComponent("Toolchain for the IDE:", ideCombo)
        if (hasProject) {
            form.addLabeledComponent("Toolchain for this project:", projectCombo)
            form.addComponentToRightColumn(small(if (req != null) "This project's dovy.toml asks for dovy $req." else "Kept on this machine only (the workspace file)."))
        }
        refresh()
        return form
            .addLabeledComponent("Path to lldb-dap:", lldbField)
            .addComponentToRightColumn(small("For debugging; empty lets dovy dap find it (DOVY_LLDB_DAP, the PATH, Xcode)."))
            .addComponent(serverBox)
            .panel
    }

    private fun small(text: String) = JBLabel(text).apply { componentStyle = UIUtil.ComponentStyle.SMALL }

    /** Looks for toolchains in the background, then fills the list and the combo boxes. */
    private fun refresh(select: String? = null) {
        if (select != null) idePath = select
        val modality = ModalityState.stateForComponent(list)
        ApplicationManager.getApplication().executeOnPooledThread {
            val entries = DovyToolchain.known(project.takeIf { hasProject }).toMutableList()
            for (c in custom) {
                val p = Path.of(DovySettings.expandHome(c))
                if (entries.none { it.path == p }) entries += ToolchainEntry(ToolchainKind.CUSTOM, p, DovyToolchain.versionOf(p.toString()))
            }
            val automatic = DovySettings.automatic()
            ApplicationManager.getApplication().invokeLater({ fill(entries, automatic) }, modality)
        }
    }

    private fun fill(entries: List<ToolchainEntry>, automatic: String) {
        listModel.clear()
        entries.forEach(listModel::addElement)
        list.emptyText.text = "No dovy found: + downloads one"
        fun choices(first: Choice, current: String): DefaultComboBoxModel<Choice> {
            val items = mutableListOf(first)
            entries.forEach { items += Choice(it.path.toString(), "${it.title}  (${it.kind.label}: ${it.path})", it) }
            if (current.isNotEmpty() && items.none { it.path == current }) items += Choice(current, "$current (not found)")
            return DefaultComboBoxModel(items.toTypedArray()).apply { selectedItem = items.first { it.path == current || (current.isEmpty() && it === first) } }
        }
        ideCombo.model = choices(Choice("", "Automatic: the dovy on the PATH ($automatic)"), idePath)
        projectCombo.model = choices(Choice("", "Same as the IDE"), projectPath)
        list.selectedIndex = entries.indexOfFirst { it.path.toString() == idePath }
    }

    private fun addLocal() {
        val descriptor = FileChooserDescriptorFactory.createSingleFileNoJarsDescriptor().withTitle("The dovy Binary")
        val file = FileChooser.chooseFile(descriptor, project.takeIf { hasProject }, null) ?: return
        custom = custom + file.path
        refresh()
    }

    private fun removeSelected() {
        val e = list.selectedValue ?: return
        when (e.kind) {
            ToolchainKind.CUSTOM -> {
                custom = custom.filter { Path.of(DovySettings.expandHome(it)) != e.path }
                if (idePath == e.path.toString()) idePath = ""
                if (projectPath == e.path.toString()) projectPath = ""
            }
            ToolchainKind.DOWNLOADED -> {
                val v = e.version ?: return
                val answer = Messages.showYesNoDialog(list, "Delete dovy $v from ${DovyToolchain.home}?", "Delete Toolchain", Messages.getQuestionIcon())
                if (answer != Messages.YES) return
                DovyToolchain.store.remove(v)
                if (DovySettings.getInstance().dovyPath == e.path.toString()) DovySettings.getInstance().dovyPath = ""
                if (hasProject && DovyProjectSettings.getInstance(project).dovyPath == e.path.toString()) DovyProjectSettings.getInstance(project).dovyPath = ""
                if (idePath == e.path.toString()) idePath = ""
                if (projectPath == e.path.toString()) projectPath = ""
            }
            else -> return
        }
        refresh()
    }

    private fun selectedPath(combo: ComboBox<Choice>, fallback: String) = (combo.selectedItem as? Choice)?.path ?: fallback

    override fun isModified(): Boolean {
        val s = DovySettings.getInstance()
        return selectedPath(ideCombo, idePath) != s.dovyPath ||
            (hasProject && selectedPath(projectCombo, projectPath) != DovyProjectSettings.getInstance(project).dovyPath) ||
            custom != s.customToolchains ||
            lldbField.text.trim() != s.lldbDapPath ||
            serverBox.isSelected != s.languageServer
    }

    override fun apply() {
        val s = DovySettings.getInstance()
        idePath = selectedPath(ideCombo, idePath)
        s.dovyPath = idePath
        if (hasProject) {
            projectPath = selectedPath(projectCombo, projectPath)
            DovyProjectSettings.getInstance(project).dovyPath = projectPath
        }
        s.customToolchains = custom
        s.lldbDapPath = lldbField.text
        s.languageServer = serverBox.isSelected
        DovyToolchain.restartServers()
    }

    override fun reset() {
        val s = DovySettings.getInstance()
        idePath = s.dovyPath
        projectPath = if (hasProject) DovyProjectSettings.getInstance(project).dovyPath else ""
        custom = s.customToolchains
        lldbField.text = s.lldbDapPath
        serverBox.isSelected = s.languageServer
        refresh()
    }
}

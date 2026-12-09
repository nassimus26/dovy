// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.execution.configurations.PathEnvironmentVariableUtil
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.components.PersistentStateComponent
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.State
import com.intellij.openapi.components.Storage
import com.intellij.openapi.fileChooser.FileChooserDescriptorFactory
import com.intellij.openapi.options.Configurable
import com.intellij.openapi.project.ProjectManager
import com.intellij.openapi.ui.TextFieldWithBrowseButton
import com.intellij.openapi.util.SystemInfo
import com.intellij.platform.lsp.api.LspClientManager
import com.intellij.ui.components.JBCheckBox
import com.intellij.ui.components.JBLabel
import com.intellij.util.ui.FormBuilder
import java.io.File
import javax.swing.JComponent

/** Application settings: where `dovy` and `lldb-dap` are. */
@Service(Service.Level.APP)
@State(name = "DovySettings", storages = [Storage("dovy.xml")])
class DovySettings : PersistentStateComponent<DovySettings.State> {
    class State {
        var dovyPath: String = ""
        var lldbDapPath: String = ""
        var languageServer: Boolean = true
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

    companion object {
        fun getInstance(): DovySettings = ApplicationManager.getApplication().getService(DovySettings::class.java)

        private val exe = if (SystemInfo.isWindows) "dovy.exe" else "dovy"

        /**
         * The `dovy` binary: the setting, then `dovy` on the PATH, then the
         * usual install places (the IDE started from the Dock does not see
         * the shell's PATH on macOS).
         */
        fun dovyExecutable(): String {
            val configured = getInstance().dovyPath
            if (configured.isNotEmpty()) return expandHome(configured)
            PathEnvironmentVariableUtil.findInPath(exe)?.let { return it.absolutePath }
            val home = System.getProperty("user.home")
            listOf("$home/.dovy/bin/$exe", "$home/.cargo/bin/$exe", "/opt/homebrew/bin/$exe", "/usr/local/bin/$exe")
                .firstOrNull { File(it).canExecute() }
                ?.let { return it }
            return exe
        }

        private fun expandHome(path: String): String =
            if (path == "~" || path.startsWith("~/")) System.getProperty("user.home") + path.substring(1) else path
    }
}

class DovySettingsConfigurable : Configurable {
    private val dovyField = TextFieldWithBrowseButton()
    private val lldbField = TextFieldWithBrowseButton()
    private val serverBox = JBCheckBox("Start the language server (dovy lsp) for .dovy files")

    override fun getDisplayName(): String = "Dovy"

    override fun createComponent(): JComponent {
        dovyField.addBrowseFolderListener(null, FileChooserDescriptorFactory.createSingleFileNoJarsDescriptor().withTitle("The dovy Binary"))
        lldbField.addBrowseFolderListener(null, FileChooserDescriptorFactory.createSingleFileNoJarsDescriptor().withTitle("The lldb-dap Binary"))
        return FormBuilder.createFormBuilder()
            .addLabeledComponent("Path to dovy:", dovyField)
            .addComponentToRightColumn(JBLabel("Empty: dovy on the PATH, then ~/.dovy/bin and ~/.cargo/bin. Now: ${DovySettings.dovyExecutable()}").apply {
                componentStyle = com.intellij.util.ui.UIUtil.ComponentStyle.SMALL
            })
            .addLabeledComponent("Path to lldb-dap:", lldbField)
            .addComponentToRightColumn(JBLabel("For debugging; empty lets dovy dap find it (DOVY_LLDB_DAP, the PATH, Xcode).").apply {
                componentStyle = com.intellij.util.ui.UIUtil.ComponentStyle.SMALL
            })
            .addComponent(serverBox)
            .addComponentFillVertically(javax.swing.JPanel(), 0)
            .panel
    }

    override fun isModified(): Boolean {
        val s = DovySettings.getInstance()
        return dovyField.text.trim() != s.dovyPath || lldbField.text.trim() != s.lldbDapPath ||
            serverBox.isSelected != s.languageServer
    }

    override fun apply() {
        val s = DovySettings.getInstance()
        s.dovyPath = dovyField.text
        s.lldbDapPath = lldbField.text
        s.languageServer = serverBox.isSelected
        for (project in ProjectManager.getInstance().openProjects) {
            LspClientManager.getInstance(project).stopAndRestartClientsIfNeeded(DovyLspServerSupportProvider::class.java)
        }
    }

    override fun reset() {
        val s = DovySettings.getInstance()
        dovyField.text = s.dovyPath
        lldbField.text = s.lldbDapPath
        serverBox.isSelected = s.languageServer
    }
}

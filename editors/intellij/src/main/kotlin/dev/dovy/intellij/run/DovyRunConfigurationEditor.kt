// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.run

import com.intellij.execution.configuration.EnvironmentVariablesComponent
import com.intellij.openapi.fileChooser.FileChooserDescriptorFactory
import com.intellij.openapi.options.SettingsEditor
import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.ComboBox
import com.intellij.openapi.ui.TextFieldWithBrowseButton
import com.intellij.ui.RawCommandLineEditor
import com.intellij.ui.components.JBCheckBox
import com.intellij.ui.components.JBLabel
import com.intellij.util.ui.FormBuilder
import javax.swing.JComponent

class DovyRunConfigurationEditor(project: Project) : SettingsEditor<DovyRunConfiguration>() {
    private val command = ComboBox(DovyCommand.entries.toTypedArray())
    private val target = TextFieldWithBrowseButton()
    private val arguments = RawCommandLineEditor()
    private val argumentsLabel = JBLabel("Program arguments:")
    private val release = JBCheckBox("Release build (--release, optimized through LLVM)")
    private val workingDirectory = TextFieldWithBrowseButton()
    private val env = EnvironmentVariablesComponent()

    init {
        target.addBrowseFolderListener(
            project,
            FileChooserDescriptorFactory.createSingleFileOrFolderDescriptor()
                .withTitle("Dovy File or Project Directory"),
        )
        workingDirectory.addBrowseFolderListener(
            project,
            FileChooserDescriptorFactory.createSingleFolderDescriptor().withTitle("Working Directory"),
        )
        command.addActionListener { updateLabels() }
    }

    private fun updateLabels() {
        argumentsLabel.text = when (command.selectedItem as DovyCommand) {
            DovyCommand.RUN -> "Program arguments:"
            DovyCommand.TEST -> "Test filter and options:"
            else -> "More options:"
        }
        target.isEnabled = command.selectedItem != DovyCommand.TEST
    }

    override fun createEditor(): JComponent {
        env.label.text = "Environment variables:"
        return FormBuilder.createFormBuilder()
            .addLabeledComponent("Command:", command)
            .addLabeledComponent("File or directory:", target)
            .addComponentToRightColumn(JBLabel("A .dovy file, or a directory inside a project; empty means the project of the working directory."))
            .addLabeledComponent(argumentsLabel, arguments)
            .addComponent(release)
            .addLabeledComponent("Working directory:", workingDirectory)
            .addComponent(env)
            .panel
    }

    override fun resetEditorFrom(s: DovyRunConfiguration) {
        command.selectedItem = s.command
        target.text = s.target
        arguments.text = s.arguments
        release.isSelected = s.release
        workingDirectory.text = s.workingDirectory
        env.envData = s.env
        updateLabels()
    }

    override fun applyEditorTo(s: DovyRunConfiguration) {
        s.command = command.selectedItem as DovyCommand
        s.target = target.text.trim()
        s.arguments = arguments.text
        s.release = release.isSelected
        s.workingDirectory = workingDirectory.text.trim()
        s.env = env.envData
    }
}

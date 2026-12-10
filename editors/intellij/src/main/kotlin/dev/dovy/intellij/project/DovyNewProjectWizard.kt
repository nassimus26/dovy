// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.project

import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.util.ExecUtil
import com.intellij.ide.wizard.AbstractNewProjectWizardStep
import com.intellij.ide.wizard.NewProjectWizardBaseData.Companion.baseData
import com.intellij.ide.wizard.NewProjectWizardStep
import com.intellij.ide.wizard.language.LanguageGeneratorNewProjectWizard
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.Messages
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.ui.dsl.builder.Panel
import dev.dovy.intellij.DovyIcons
import dev.dovy.intellij.DovySettings
import java.nio.file.Path
import javax.swing.Icon

/**
 * "Dovy" in the language list of File > New > Project. The project is made by
 * `dovy new`, so the IDE and the command line start from the same files:
 * `dovy.toml`, `src/main.dovy` and `.gitignore`.
 */
class DovyNewProjectWizard : LanguageGeneratorNewProjectWizard {
    override val name: String = "Dovy"
    override val icon: Icon = DovyIcons.FILE

    override fun createStep(parent: NewProjectWizardStep): NewProjectWizardStep = Step(parent)

    private class Step(parent: NewProjectWizardStep) : AbstractNewProjectWizardStep(parent) {
        override fun setupUI(builder: Panel) {
            builder.row {
                comment("Creates dovy.toml and src/main.dovy with <code>dovy new</code>.")
            }
        }

        override fun setupProject(project: Project) {
            val base = baseData ?: return
            val dir = Path.of(base.path, base.name)
            val error = DovyProjects.create(dir)
            if (error != null) {
                Messages.showErrorDialog(project, error, "Dovy")
                return
            }
            val main = LocalFileSystem.getInstance().refreshAndFindFileByNioFile(dir.resolve("src/main.dovy"))
            if (main != null) FileEditorManager.getInstance(project).openFile(main, true)
        }
    }
}

object DovyProjects {
    /** Runs `dovy new` for [dir]; the error to show, or null. */
    fun create(dir: Path): String? {
        val parent = dir.parent ?: return "Choose a directory for the project"
        val command = GeneralCommandLine(DovySettings.dovyExecutable(), "new", dir.fileName.toString())
            .withWorkingDirectory(parent)
            .withCharset(Charsets.UTF_8)
        return try {
            val out = ExecUtil.execAndGetOutput(command, 60_000)
            if (out.exitCode == 0) null else out.stderr.ifBlank { "dovy new failed with exit code ${out.exitCode}" }
        } catch (e: Exception) {
            "Cannot run ${DovySettings.dovyExecutable()}: ${e.message}"
        }
    }
}

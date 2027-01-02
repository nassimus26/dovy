// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.codeInsight.completion.CompletionParameters
import com.intellij.codeInsight.lookup.LookupElement
import com.intellij.codeInsight.lookup.LookupElementDecorator
import com.intellij.codeInsight.template.impl.TemplateManagerImpl
import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.ide.plugins.PluginManagerCore
import com.intellij.openapi.diagnostic.logger
import com.intellij.openapi.editor.Editor
import com.intellij.openapi.extensions.PluginId
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.platform.lsp.api.LspClient
import com.intellij.platform.lsp.api.LspIntegrationProvider
import com.intellij.platform.lsp.api.ProjectWideLspClientDescriptor
import com.intellij.platform.lsp.api.customization.LspCompletionCustomizer
import com.intellij.platform.lsp.api.customization.LspCompletionSupport
import com.intellij.platform.lsp.api.customization.LspCustomization
import com.intellij.platform.lsp.api.customization.LspDocumentHighlightsCustomizer
import com.intellij.platform.lsp.api.customization.LspDocumentHighlightsSupport
import com.intellij.platform.lsp.api.customization.LspFormattingCustomizer
import com.intellij.platform.lsp.api.customization.LspFormattingSupport
import com.intellij.platform.lsp.api.customization.LspRenameCustomizer
import com.intellij.platform.lsp.api.customization.LspRenameSupport
import com.intellij.platform.lsp.api.customization.LspSemanticTokensCustomizer
import com.intellij.platform.lsp.api.lsWidget.LspClientWidgetItem
import com.intellij.psi.PsiFile
import org.eclipse.lsp4j.CompletionItem
import org.jetbrains.plugins.textmate.api.TextMateBundleProvider

/**
 * Starts `dovy lsp` for a project when a `.dovy` file or one of its
 * configuration files (`config/app.toml` and the like, chapter 24.3) opens.
 */
class DovyLspServerSupportProvider : LspIntegrationProvider {
    override fun fileOpened(project: Project, file: VirtualFile, clientStarter: LspIntegrationProvider.LspClientStarter) {
        if ((file.isDovy() || file.isDovyConfig()) && DovySettings.getInstance().languageServer) {
            clientStarter.ensureClientStarted(DovyLspServerDescriptor(project))
        }
    }

    override fun createWidgetItem(lspClient: LspClient, currentFile: VirtualFile?): LspClientWidgetItem =
        LspClientWidgetItem(lspClient, currentFile, DovyIcons.FILE, DovySettingsConfigurable::class.java)
}

class DovyLspServerDescriptor(project: Project) : ProjectWideLspClientDescriptor(project, "Dovy") {
    override fun isSupportedFile(file: VirtualFile): Boolean = file.isDovy() || file.isDovyConfig()

    override val lspCustomization: LspCustomization = object : LspCustomization() {
        override val semanticTokensCustomizer: LspSemanticTokensCustomizer = DovySemanticTokens
        override val completionCustomizer: LspCompletionCustomizer = DovyCompletion

        // The platform asks a server for these only in files without a language
        // of their own, unless told to.
        override val renameCustomizer: LspRenameCustomizer = object : LspRenameSupport() {
            override fun shouldRunRename(psiFile: PsiFile): Boolean = true
        }
        override val documentHighlightsCustomizer: LspDocumentHighlightsCustomizer = object : LspDocumentHighlightsSupport() {
            override fun shouldAskServerForDocumentHighlights(psiFile: PsiFile): Boolean = true
        }
        override val formattingCustomizer: LspFormattingCustomizer = object : LspFormattingSupport() {
            override fun shouldFormatThisFileExclusivelyByServer(
                file: VirtualFile, ideCanFormatThisFileItself: Boolean, serverExplicitlyWantsToFormatThisFile: Boolean,
            ): Boolean = file.isDovy()
        }
    }

    override fun createCommandLine(): GeneralCommandLine =
        GeneralCommandLine(DovySettings.dovyExecutable(project), "lsp")
            .withParentEnvironmentType(GeneralCommandLine.ParentEnvironmentType.CONSOLE)
            .withCharset(Charsets.UTF_8)
            .apply { project.basePath?.let { java.nio.file.Path.of(it) }?.takeIf { java.nio.file.Files.isDirectory(it) }?.let { withWorkingDirectory(it) } }

    override fun getLanguageId(file: VirtualFile): String =
        when (file.extension) {
            "toml" -> "toml"
            "yaml", "yml" -> "yaml"
            "json" -> "json"
            "properties" -> "properties"
            else -> "dovy"
        }
}

/**
 * Completion as the platform does it, but a name written in full stays in the
 * list while choosing it still adds its import: the platform closes a list
 * that has nothing left to write.
 */
object DovyCompletion : LspCompletionSupport() {
    /** Not by itself while a new name is typed in a rename: Enter would take what the list offers. */
    override fun shouldRunCodeCompletion(parameters: CompletionParameters): Boolean =
        !(parameters.isAutoPopup && isRenaming(parameters.editor)) && super.shouldRunCodeCompletion(parameters)

    private fun isRenaming(editor: Editor): Boolean =
        TemplateManagerImpl.getTemplateState(editor)?.getVariableValue("LSP_RENAME_PRIMARY") != null

    override fun createLookupElement(parameters: CompletionParameters, item: CompletionItem): LookupElement? {
        val element = super.createLookupElement(parameters, item) ?: return null
        return if (item.additionalTextEdits.isNullOrEmpty()) element else Importing(element)
    }

    class Importing(element: LookupElement) : LookupElementDecorator<LookupElement>(element) {
        override fun isWorthShowingInAutoPopup(): Boolean = true
    }
}

/**
 * A configuration file of a Dovy project: a `.toml`, `.yaml`, `.yml`,
 * `.json` or `.properties` file in `config` next to a `dovy.toml`. The language server checks
 * it against the program's `@Derive(Config)` types and completes its keys
 * and values.
 */
fun VirtualFile.isDovyConfig(): Boolean {
    if (extension !in setOf("toml", "yaml", "yml", "json", "properties")) return false
    val dir = parent ?: return false
    if (dir.name != "config") return false
    return dir.parent?.findChild("dovy.toml") != null
}

/**
 * The TextMate bundle built from editors/grammar, shipped in the plugin's
 * directory. The Dovy file type's highlighter is TextMate's, which finds
 * this bundle by the file's extension. Without it Dovy code has no colours,
 * so its absence is reported.
 */
class DovyTextMateBundleProvider : TextMateBundleProvider {
    override fun getBundles(): List<TextMateBundleProvider.PluginBundle> {
        val plugin = PluginManagerCore.getPlugin(PluginId.getId("dev.dovy"))
        if (plugin == null) {
            LOG.error("The Dovy plugin is not found: Dovy code has no colours")
            return emptyList()
        }
        val bundle = plugin.pluginPath.resolve("textmate").resolve("dovy")
        return if (java.nio.file.Files.isDirectory(bundle)) {
            listOf(TextMateBundleProvider.PluginBundle("Dovy", bundle))
        } else {
            LOG.error("The Dovy grammar is missing from the plugin, so Dovy code has no colours: $bundle")
            emptyList()
        }
    }

    private companion object {
        val LOG = logger<DovyTextMateBundleProvider>()
    }
}

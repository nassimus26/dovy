// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.actionSystem.CommonDataKeys
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.command.WriteCommandAction
import com.intellij.openapi.editor.Document
import com.intellij.platform.lsp.api.LspClientManager
import org.eclipse.lsp4j.CodeActionContext
import org.eclipse.lsp4j.CodeActionParams
import org.eclipse.lsp4j.Position
import org.eclipse.lsp4j.Range
import org.eclipse.lsp4j.TextEdit

/** Code > Remove Useless Tests: takes the tests whose answer is known out of the file, as the language server writes it. */
class RemoveUselessTestsAction : AnAction() {
    override fun getActionUpdateThread(): ActionUpdateThread = ActionUpdateThread.BGT

    override fun update(e: AnActionEvent) {
        e.presentation.isEnabledAndVisible =
            e.getData(CommonDataKeys.EDITOR) != null && e.getData(CommonDataKeys.VIRTUAL_FILE)?.isDovy() == true
    }

    override fun actionPerformed(e: AnActionEvent) {
        val project = e.project ?: return
        val document = e.getData(CommonDataKeys.EDITOR)?.document ?: return
        val file = e.getData(CommonDataKeys.VIRTUAL_FILE) ?: return
        val client = LspClientManager.getInstance(project).getClients(DovyLspServerSupportProvider::class.java)
            .firstOrNull { it.descriptor.isSupportedFile(file) } ?: return
        val start = Position(0, 0)
        val context = CodeActionContext(emptyList(), listOf(KIND))
        val params = CodeActionParams(client.getDocumentIdentifier(file), Range(start, start), context)
        val stamp = document.modificationStamp
        val app = ApplicationManager.getApplication()
        app.executeOnPooledThread {
            val answer = client.sendRequestSync(10_000) { it.textDocumentService.codeAction(params) }
            val changes = answer?.firstNotNullOfOrNull { it.right?.edit?.changes } ?: return@executeOnPooledThread
            val edits = changes.values.flatten()
            app.invokeLater {
                if (project.isDisposed || document.modificationStamp != stamp) return@invokeLater
                WriteCommandAction.runWriteCommandAction(project, "Remove Useless Tests", null, { apply(document, edits) })
            }
        }
    }

    companion object {
        const val KIND = "source.fixAll.dovy"

        /** Applies [edits], whose ranges are those of the text before them, from the last to the first. */
        fun apply(document: Document, edits: List<TextEdit>) {
            val at = { p: Position ->
                if (p.line >= document.lineCount) document.textLength else document.getLineStartOffset(p.line) + p.character
            }
            edits.map { Triple(at(it.range.start), at(it.range.end), it.newText) }
                .sortedByDescending { it.first }
                .forEach { (start, end, text) -> document.replaceString(start, end, text) }
        }
    }
}

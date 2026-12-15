// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.migrate

import com.intellij.codeInsight.daemon.GutterIconNavigationHandler
import com.intellij.codeInsight.daemon.LineMarkerInfo
import com.intellij.codeInsight.daemon.LineMarkerProvider
import com.intellij.icons.AllIcons
import com.intellij.notification.NotificationGroupManager
import com.intellij.notification.NotificationType
import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.actionSystem.CommonDataKeys
import com.intellij.openapi.editor.markup.GutterIconRenderer
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.fileEditor.OpenFileDescriptor
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.psi.PsiElement
import dev.dovy.intellij.DovyTokens
import dev.dovy.intellij.isDovy
import java.nio.file.Files
import java.nio.file.Path

/** Where a migrated part came from: the original file and its lines, from 1. */
data class Original(val path: Path, val found: Boolean, val first: Int, val last: Int, val marker: Int)

/**
 * The source maps `dovy migrate` writes (spec 16.8), read as `dovy lsp`
 * reads them for `dovy/originalSource`: a file that starts with
 * ``// Translated by `dovy migrate` `` has, before each part, a comment
 * `// FILE:FIRST-LAST` naming the original from the project's directory;
 * it governs the lines up to the next one.
 */
object MigratedSource {
    private const val HEADER = "// Translated by `dovy migrate`"

    /** A source-map comment's path and lines, or null. */
    fun marker(line: String): Triple<String, Int, Int>? {
        val rest = line.trim().removePrefix("// ").takeIf { it.length < line.trim().length } ?: return null
        val colon = rest.lastIndexOf(':').takeIf { it > 0 } ?: return null
        val path = rest.substring(0, colon)
        val lines = rest.substring(colon + 1).split('-')
        if (lines.size != 2) return null
        val first = lines[0].toIntOrNull() ?: return null
        val last = lines[1].toIntOrNull() ?: return null
        if (path.contains("  ") || first == 0 || last < first) return null
        return Triple(path, first, last)
    }

    /** The original of the part around [line] (from 0) of the Dovy file at [file], whose text is [text]. */
    fun originalAt(file: Path, text: CharSequence, line: Int): Original? {
        val lines = text.lines()
        val firstText = lines.firstOrNull { it.isNotBlank() } ?: return null
        if (!firstText.startsWith(HEADER)) return null
        for (i in minOf(line, lines.size - 1) downTo 0) {
            val (written, first, last) = marker(lines[i]) ?: continue
            val (path, found) = resolve(file, written)
            return Original(path, found, first, last, i)
        }
        return null
    }

    private fun resolve(file: Path, written: String): Pair<Path, Boolean> {
        val writtenPath = Path.of(written)
        if (writtenPath.isAbsolute) return writtenPath to Files.isRegularFile(writtenPath)
        val dir = file.parent ?: Path.of(".")
        var root: Path? = dir
        while (root != null && !Files.isRegularFile(root.resolve("dovy.toml"))) root = root.parent
        for (base in listOfNotNull(root, dir)) {
            val candidate = base.resolve(writtenPath).normalize()
            if (Files.isRegularFile(candidate)) return candidate to true
        }
        return (root ?: dir).resolve(writtenPath).normalize() to false
    }

    /** Opens the original at its lines, selected, beside nothing else: the editor's usual tab. */
    fun open(project: Project, original: Original) {
        val vf = if (original.found) LocalFileSystem.getInstance().refreshAndFindFileByNioFile(original.path) else null
        if (vf == null) {
            NotificationGroupManager.getInstance().getNotificationGroup("Dovy")
                .createNotification("The original is not at ${original.path}", NotificationType.WARNING)
                .notify(project)
            return
        }
        val editor = FileEditorManager.getInstance(project)
            .openTextEditor(OpenFileDescriptor(project, vf, original.first - 1, 0), true) ?: return
        val doc = editor.document
        if (doc.lineCount == 0) return
        val start = doc.getLineStartOffset(minOf(original.first - 1, doc.lineCount - 1))
        val end = doc.getLineEndOffset(minOf(original.last - 1, doc.lineCount - 1))
        editor.selectionModel.setSelection(start, end)
    }
}

/** Code > Show Original Source, and the editor's context menu: the original of the migrated part at the caret. */
class ShowOriginalSourceAction : AnAction() {
    override fun getActionUpdateThread(): ActionUpdateThread = ActionUpdateThread.BGT

    private fun original(e: AnActionEvent): Original? {
        val editor = e.getData(CommonDataKeys.EDITOR) ?: return null
        val file = e.getData(CommonDataKeys.VIRTUAL_FILE)?.takeIf { it.isDovy() && it.isInLocalFileSystem } ?: return null
        return MigratedSource.originalAt(Path.of(file.path), editor.document.charsSequence, editor.caretModel.logicalPosition.line)
    }

    override fun update(e: AnActionEvent) {
        val dovy = e.getData(CommonDataKeys.VIRTUAL_FILE)?.isDovy() == true
        e.presentation.isVisible = dovy
        e.presentation.isEnabled = dovy && original(e) != null
    }

    override fun actionPerformed(e: AnActionEvent) {
        val project = e.project ?: return
        val original = original(e) ?: return
        MigratedSource.open(project, original)
    }
}

/** A gutter icon on each source-map comment, which opens the original. */
class DovyOriginalLineMarker : LineMarkerProvider {
    override fun getLineMarkerInfo(element: PsiElement): LineMarkerInfo<*>? {
        if (element.firstChild != null || !DovyTokens.COMMENTS.contains(element.node.elementType)) return null
        if (MigratedSource.marker(element.text) == null) return null
        val psiFile = element.containingFile ?: return null
        val file = psiFile.virtualFile?.takeIf { it.isInLocalFileSystem } ?: return null
        val doc = psiFile.viewProvider.document ?: return null
        val line = doc.getLineNumber(element.textRange.startOffset)
        val original = MigratedSource.originalAt(Path.of(file.path), doc.charsSequence, line) ?: return null
        if (original.marker != line) return null
        val name = original.path.fileName?.toString() ?: original.path.toString()
        val tooltip = "Migrated from $name, lines ${original.first}-${original.last}"
        return LineMarkerInfo(
            element,
            element.textRange,
            AllIcons.Actions.Diff,
            { tooltip },
            GutterIconNavigationHandler<PsiElement> { _, elt -> MigratedSource.open(elt.project, original) },
            GutterIconRenderer.Alignment.LEFT,
            { "Show original source" },
        )
    }
}

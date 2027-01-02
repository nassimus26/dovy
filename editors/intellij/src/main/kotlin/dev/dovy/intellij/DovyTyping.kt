// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.codeInsight.CodeInsightSettings
import com.intellij.codeInsight.editorActions.BackspaceHandlerDelegate
import com.intellij.codeInsight.editorActions.TypedHandlerDelegate
import com.intellij.codeInsight.editorActions.enter.EnterHandlerDelegate
import com.intellij.codeInsight.editorActions.enter.EnterHandlerDelegateAdapter
import com.intellij.openapi.actionSystem.DataContext
import com.intellij.openapi.editor.Editor
import com.intellij.openapi.editor.EditorModificationUtil
import com.intellij.openapi.fileTypes.FileType
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.Ref
import com.intellij.psi.PsiFile
import com.intellij.psi.tree.IElementType

/** What closes each opening character. */
private val PAIRS = mapOf('(' to ')', '[' to ']', '{' to '}', '"' to '"', '\'' to '\'')
private const val INDENT = "    "

/** The token that holds the character before [offset]: none at the start of the text. */
internal fun tokenBefore(text: CharSequence, offset: Int): IElementType? {
    val lexer = DovyLexer()
    lexer.start(text, 0, text.length, 0)
    while (lexer.tokenType != null && lexer.tokenEnd < offset) lexer.advance()
    return if (offset == 0) null else lexer.tokenType
}

/** Whether [offset] is inside a string, a character or a comment, not at the end of one that is closed. */
private fun inText(text: CharSequence, offset: Int): Boolean {
    val lexer = DovyLexer()
    lexer.start(text, 0, text.length, 0)
    while (lexer.tokenType != null && lexer.tokenEnd < offset) lexer.advance()
    val type = lexer.tokenType ?: return false
    if (lexer.tokenStart >= offset) return false
    if (type == DovyTokens.LINE_COMMENT || type == DovyTokens.DOC_COMMENT) return true
    return (type in DovyTokens.STRINGS || type == DovyTokens.BLOCK_COMMENT) && offset < lexer.tokenEnd
}

/** How many more [open] than [close] a line has before [at], and how many more [close] than [open] after it. */
private fun depths(text: CharSequence, at: Int, open: Char, close: Char): Pair<Int, Int> {
    var start = at
    while (start > 0 && text[start - 1] != '\n') start--
    var end = at
    while (end < text.length && text[end] != '\n') end++
    fun more(what: Char, than: Char, part: CharSequence) = part.count { it == what } - part.count { it == than }
    return more(open, close, text.subSequence(start, at)) to more(close, open, text.subSequence(at, end))
}

/** Closes a bracket or a quote as it is opened, and steps over the one that is there. */
class DovyTypedHandler : TypedHandlerDelegate() {
    override fun beforeCharTyped(c: Char, project: Project, editor: Editor, file: PsiFile, fileType: FileType): Result {
        if (file !is DovyFile || c !in PAIRS.values || editor.selectionModel.hasSelection()) return Result.CONTINUE
        val text = editor.document.charsSequence
        val at = editor.caretModel.offset
        if (at >= text.length || text[at] != c) return Result.CONTINUE
        val open = PAIRS.entries.first { it.value == c }.key
        val over = if (open == c) {
            // The quote that ends the string the caret is in.
            CodeInsightSettings.getInstance().AUTOINSERT_PAIR_QUOTE && inText(text, at) && !inText(text, at + 1) &&
                !(at > 0 && text[at - 1] == '\\')
        } else {
            // One that closes what is before, unless one is missing.
            val (opened, closed) = depths(text, at, open, c)
            CodeInsightSettings.getInstance().AUTOINSERT_PAIR_BRACKET && opened <= closed
        }
        if (!over) {
            if (open == c) return Result.CONTINUE
            // Written here: the platform's own handling of a closing bracket
            // asks the TextMate brace matcher for what it does not have, and fails.
            EditorModificationUtil.insertStringAtCaret(editor, c.toString())
            return Result.STOP
        }
        editor.caretModel.moveToOffset(at + 1)
        return Result.STOP
    }

    override fun charTyped(c: Char, project: Project, editor: Editor, file: PsiFile): Result {
        val close = PAIRS[c] ?: return Result.CONTINUE
        if (file !is DovyFile) return Result.CONTINUE
        val settings = CodeInsightSettings.getInstance()
        val quote = c == close
        if (if (quote) !settings.AUTOINSERT_PAIR_QUOTE else !settings.AUTOINSERT_PAIR_BRACKET) return Result.CONTINUE
        val text = editor.document.charsSequence
        val at = editor.caretModel.offset
        if (at == 0 || text[at - 1] != c) return Result.CONTINUE
        // Only before a blank or what ends an expression: not in front of a word.
        if (at < text.length && text[at] !in ";:.,=}])> \n\t") return Result.CONTINUE
        val before = text.subSequence(0, at - 1)
        // `${` in a string opens an interpolation.
        val interpolation = c == '{' && before.endsWith("$")
        if (!interpolation && inText(before.toString() + text.subSequence(at, text.length), at - 1)) return Result.CONTINUE
        if (quote && at >= 2 && (text[at - 2] == c || text[at - 2].isLetterOrDigit() && !before.endsWith("r"))) return Result.CONTINUE
        // Not when the line has the closing one already.
        if (!quote) depths(text, at, c, close).let { (opened, closed) -> if (opened <= closed) return Result.CONTINUE }
        editor.document.insertString(at, close.toString())
        return Result.STOP
    }
}

/** Removes with a bracket or a quote the one that closes it, when nothing is between them. */
class DovyBackspaceHandler : BackspaceHandlerDelegate() {
    private var close = false

    override fun beforeCharDeleted(c: Char, file: PsiFile, editor: Editor) {
        val at = editor.caretModel.offset
        val text = editor.document.charsSequence
        close = file is DovyFile && at < text.length && PAIRS[c] == text[at] &&
            CodeInsightSettings.getInstance().AUTOINSERT_PAIR_BRACKET && !(at >= 2 && text[at - 2] == '\\')
    }

    override fun charDeleted(c: Char, file: PsiFile, editor: Editor): Boolean {
        if (!close) return false
        close = false
        val at = editor.caretModel.offset
        editor.document.deleteString(at, at + 1)
        return true
    }
}

/**
 * Enter after an opening bracket goes one step in, and moves the closing one
 * to a line of its own; Enter in a `///` comment goes on with it.
 */
class DovyEnterHandler : EnterHandlerDelegateAdapter() {
    override fun preprocessEnter(
        file: PsiFile, editor: Editor, caretOffset: Ref<Int>, caretAdvance: Ref<Int>, dataContext: DataContext,
        originalHandler: com.intellij.openapi.editor.actionSystem.EditorActionHandler?,
    ): EnterHandlerDelegate.Result {
        if (file !is DovyFile) return EnterHandlerDelegate.Result.Continue
        val document = editor.document
        val text = document.charsSequence
        val at = caretOffset.get()
        val line = document.getLineStartOffset(document.getLineNumber(at))
        val end = document.getLineEndOffset(document.getLineNumber(at))
        val before = text.subSequence(line, at).toString()
        val indent = before.takeWhile { it == ' ' || it == '\t' }
        val rest = text.subSequence(at, end).toString()
        val skip = rest.takeWhile { it == ' ' }.length
        val words = before.trim()
        val new = when {
            words.startsWith("///") -> "\n$indent/// "
            words.isEmpty() || inText(text, at) -> return EnterHandlerDelegate.Result.Continue
            else -> {
                val open = words.last()
                val last = tokenBefore(text, line + before.trimEnd().length)
                if (last != DovyTokens.LBRACE && last != DovyTokens.LPAREN && last != DovyTokens.LBRACKET) {
                    return EnterHandlerDelegate.Result.Continue
                }
                if (rest.trimStart().firstOrNull() == PAIRS[open]) {
                    document.replaceString(at, at + skip, "\n$indent$INDENT\n$indent")
                    return placed(editor, at + 1 + indent.length + INDENT.length)
                }
                "\n$indent$INDENT"
            }
        }
        document.replaceString(at, at + skip, new)
        return placed(editor, at + new.length)
    }

    private fun placed(editor: Editor, at: Int): EnterHandlerDelegate.Result {
        editor.caretModel.moveToOffset(at)
        editor.scrollingModel.scrollToCaret(com.intellij.openapi.editor.ScrollType.RELATIVE)
        editor.selectionModel.removeSelection()
        return EnterHandlerDelegate.Result.Stop
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.lexer.Lexer
import com.intellij.openapi.editor.DefaultLanguageHighlighterColors
import com.intellij.openapi.editor.colors.TextAttributesKey
import com.intellij.openapi.fileTypes.SyntaxHighlighter
import com.intellij.openapi.fileTypes.SyntaxHighlighterFactory
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.platform.lsp.api.customization.LspSemanticTokensSupport
import com.intellij.psi.PsiFile
import com.intellij.psi.tree.IElementType
import org.jetbrains.plugins.textmate.language.syntax.highlighting.TextMateSyntaxHighlighterFactory
import org.jetbrains.plugins.textmate.language.syntax.lexer.TextMateElementType

object DovyColours {
    /**
     * The names of types. The themes write the name of a class like plain
     * text, so this key has a colour of its own (colorSchemes/).
     */
    @JvmField
    val TYPE: TextAttributesKey =
        TextAttributesKey.createTextAttributesKey("DOVY_TYPE", DefaultLanguageHighlighterColors.CLASS_NAME)
}

/** TextMate's highlighter with the Dovy grammar, and the types in their own colour. */
class DovySyntaxHighlighterFactory : SyntaxHighlighterFactory() {
    private val textMate = TextMateSyntaxHighlighterFactory()

    override fun getSyntaxHighlighter(project: Project?, virtualFile: VirtualFile?): SyntaxHighlighter =
        DovySyntaxHighlighter(textMate.getSyntaxHighlighter(project, virtualFile))
}

private class DovySyntaxHighlighter(private val textMate: SyntaxHighlighter) : SyntaxHighlighter {
    override fun getHighlightingLexer(): Lexer = textMate.highlightingLexer

    override fun getTokenHighlights(tokenType: IElementType): Array<TextAttributesKey> {
        val scope = (tokenType as? TextMateElementType)?.scope?.scopeName
        return if (scope != null && TYPES.any { scope.startsWith(it) }) {
            arrayOf(DovyColours.TYPE)
        } else {
            textMate.getTokenHighlights(tokenType)
        }
    }

    private companion object {
        val TYPES = listOf("entity.name.type.", "support.type.")
    }
}

/**
 * The colours of the language server. The platform asks a server for them
 * only in plain text and TextMate files unless told otherwise.
 */
object DovySemanticTokens : LspSemanticTokensSupport() {
    override fun shouldAskServerForSemanticTokens(psiFile: PsiFile): Boolean =
        psiFile is DovyFile || super.shouldAskServerForSemanticTokens(psiFile)

    override fun getTextAttributesKey(tokenType: String, modifiers: List<String>): TextAttributesKey? =
        when (tokenType) {
            "type", "class", "enum", "interface", "struct", "typeParameter" -> DovyColours.TYPE
            else -> super.getTextAttributesKey(tokenType, modifiers)
        }
}

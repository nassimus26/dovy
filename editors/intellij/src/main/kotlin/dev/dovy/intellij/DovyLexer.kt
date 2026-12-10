// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.lexer.LexerBase
import com.intellij.psi.TokenType
import com.intellij.psi.tree.IElementType
import com.intellij.psi.tree.TokenSet

class DovyTokenType(debugName: String) : IElementType(debugName, DovyLanguage)

object DovyTokens {
    @JvmField val LINE_COMMENT = DovyTokenType("LINE_COMMENT")
    @JvmField val DOC_COMMENT = DovyTokenType("DOC_COMMENT")
    @JvmField val BLOCK_COMMENT = DovyTokenType("BLOCK_COMMENT")
    @JvmField val STRING = DovyTokenType("STRING")
    @JvmField val CHAR = DovyTokenType("CHAR")
    @JvmField val NUMBER = DovyTokenType("NUMBER")
    @JvmField val IDENTIFIER = DovyTokenType("IDENTIFIER")
    @JvmField val KEYWORD = DovyTokenType("KEYWORD")
    @JvmField val ANNOTATION = DovyTokenType("ANNOTATION")
    @JvmField val LBRACE = DovyTokenType("{")
    @JvmField val RBRACE = DovyTokenType("}")
    @JvmField val LPAREN = DovyTokenType("(")
    @JvmField val RPAREN = DovyTokenType(")")
    @JvmField val LBRACKET = DovyTokenType("[")
    @JvmField val RBRACKET = DovyTokenType("]")
    @JvmField val OPERATOR = DovyTokenType("OPERATOR")

    val COMMENTS = TokenSet.create(LINE_COMMENT, DOC_COMMENT, BLOCK_COMMENT)
    val STRINGS = TokenSet.create(STRING, CHAR)
    val WHITESPACE = TokenSet.create(TokenType.WHITE_SPACE)
}

/**
 * The lexer of Dovy text: comments (block comments nest), strings with their
 * interpolations, characters, numbers, annotations, reserved words, other
 * words, brackets and operators. The reserved words and the operators come
 * from [DovyGrammar], generated from chapter 22 of the specification, so the
 * plugin and the compiler read the same tokens. Contextual words stay
 * identifiers: the language server's semantic tokens mark them where they act
 * as keywords. Colours come from the TextMate grammar and the language server;
 * this lexer gives the PSI tree its tokens, which commenting, brace matching,
 * word selection and the run gutter use.
 */
class DovyLexer : LexerBase() {
    private var buffer: CharSequence = ""
    private var end = 0
    private var start = 0
    private var tokenEnd = 0
    private var type: IElementType? = null

    override fun start(buffer: CharSequence, startOffset: Int, endOffset: Int, initialState: Int) {
        this.buffer = buffer
        this.end = endOffset
        this.tokenEnd = startOffset
        advance()
    }

    override fun getState(): Int = 0
    override fun getTokenType(): IElementType? = type
    override fun getTokenStart(): Int = start
    override fun getTokenEnd(): Int = tokenEnd
    override fun getBufferSequence(): CharSequence = buffer
    override fun getBufferEnd(): Int = end

    private fun at(i: Int): Char = if (i < end) buffer[i] else '\u0000'

    override fun advance() {
        start = tokenEnd
        if (start >= end) {
            type = null
            return
        }
        var i = start
        val c = buffer[i]
        type = when {
            c.isWhitespace() -> {
                while (i < end && buffer[i].isWhitespace()) i++
                TokenType.WHITE_SPACE
            }
            c == '/' && at(i + 1) == '/' -> {
                val doc = at(i + 2) == '/' || at(i + 2) == '!'
                while (i < end && buffer[i] != '\n') i++
                if (doc) DovyTokens.DOC_COMMENT else DovyTokens.LINE_COMMENT
            }
            c == '/' && at(i + 1) == '*' -> {
                var depth = 0
                while (i < end) {
                    if (buffer[i] == '/' && at(i + 1) == '*') {
                        depth++
                        i += 2
                    } else if (buffer[i] == '*' && at(i + 1) == '/') {
                        depth--
                        i += 2
                        if (depth == 0) break
                    } else {
                        i++
                    }
                }
                DovyTokens.BLOCK_COMMENT
            }
            c == 'r' && at(i + 1) == '"' -> {
                i = string(i + 1, raw = true)
                DovyTokens.STRING
            }
            c == '"' -> {
                i = string(i, raw = false)
                DovyTokens.STRING
            }
            c == '\'' -> {
                i++
                while (i < end && buffer[i] != '\'' && buffer[i] != '\n') {
                    if (buffer[i] == '\\') i++
                    i++
                }
                if (at(i) == '\'') i++
                DovyTokens.CHAR
            }
            c.isDigit() -> {
                while (i < end && (buffer[i].isLetterOrDigit() || buffer[i] == '_' ||
                        (buffer[i] == '.' && at(i + 1).isDigit()))) i++
                DovyTokens.NUMBER
            }
            c == '@' && (at(i + 1).isLetter() || at(i + 1) == '_') -> {
                i++
                while (i < end && (buffer[i].isLetterOrDigit() || buffer[i] == '_' || buffer[i] == '.')) i++
                DovyTokens.ANNOTATION
            }
            c.isLetter() || c == '_' -> {
                while (i < end && (buffer[i].isLetterOrDigit() || buffer[i] == '_')) i++
                if (buffer.subSequence(start, i).toString() in DovyGrammar.KEYWORDS) DovyTokens.KEYWORD
                else DovyTokens.IDENTIFIER
            }
            else -> {
                i += operatorLength(i)
                when (c) {
                    '{' -> DovyTokens.LBRACE
                    '}' -> DovyTokens.RBRACE
                    '(' -> DovyTokens.LPAREN
                    ')' -> DovyTokens.RPAREN
                    '[' -> DovyTokens.LBRACKET
                    ']' -> DovyTokens.RBRACKET
                    else -> DovyTokens.OPERATOR
                }
            }
        }
        tokenEnd = i
    }

    /** The length of the longest operator at [at], or 1 for any other character. */
    private fun operatorLength(at: Int): Int {
        for (op in DovyGrammar.OPERATORS) {
            if (at + op.length <= end && op.indices.all { buffer[at + it] == op[it] }) return op.length
        }
        return 1
    }

    /** The end of the string starting at the quote at [quote]. */
    private fun string(quote: Int, raw: Boolean): Int {
        val triple = at(quote + 1) == '"' && at(quote + 2) == '"'
        var i = quote + if (triple) 3 else 1
        while (i < end) {
            val ch = buffer[i]
            when {
                !raw && ch == '\\' -> i += 2
                !raw && ch == '$' && at(i + 1) == '{' -> i = interpolation(i + 2)
                triple && ch == '"' && at(i + 1) == '"' && at(i + 2) == '"' -> return i + 3
                !triple && ch == '"' -> return i + 1
                !triple && ch == '\n' -> return i
                else -> i++
            }
        }
        return end
    }

    /** The end of an interpolation `${...}` whose body starts at [from]. */
    private fun interpolation(from: Int): Int {
        var depth = 1
        var i = from
        while (i < end && depth > 0) {
            when (buffer[i]) {
                '{' -> { depth++; i++ }
                '}' -> { depth--; i++ }
                '"' -> i = string(i, raw = false)
                '\n' -> return i
                else -> i++
            }
        }
        return i
    }
}

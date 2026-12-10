// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.psi.TokenType
import org.junit.Test
import kotlin.test.assertEquals

class DovyLexerTest {
    private fun tokens(text: String): List<Pair<String, String>> {
        val lexer = DovyLexer()
        lexer.start(text, 0, text.length, 0)
        val out = mutableListOf<Pair<String, String>>()
        while (lexer.tokenType != null) {
            if (lexer.tokenType != TokenType.WHITE_SPACE) {
                out += lexer.tokenType.toString() to text.substring(lexer.tokenStart, lexer.tokenEnd)
            }
            lexer.advance()
        }
        return out
    }

    @Test
    fun commentsNestAndStringsHoldInterpolations() {
        val t = tokens("/* a /* b */ c */ let s = \"x \${f(\"}\")} y\" // end\n/// doc")
        assertEquals("BLOCK_COMMENT" to "/* a /* b */ c */", t[0])
        assertEquals("STRING" to "\"x \${f(\"}\")} y\"", t[4])
        assertEquals("LINE_COMMENT" to "// end", t[5])
        assertEquals("DOC_COMMENT" to "/// doc", t[6])
    }

    @Test
    fun rawAndTripleStringsCharsNumbersAndAnnotations() {
        val t = tokens("@Derive(Eq) r\"C:\\t\" \"\"\"a\n\"b\"\n\"\"\" 'x' 1_000.5 250ms {}")
        assertEquals(
            listOf(
                "ANNOTATION" to "@Derive", "(" to "(", "IDENTIFIER" to "Eq", ")" to ")",
                "STRING" to "r\"C:\\t\"", "STRING" to "\"\"\"a\n\"b\"\n\"\"\"", "CHAR" to "'x'",
                "NUMBER" to "1_000.5", "NUMBER" to "250ms", "{" to "{", "}" to "}",
            ),
            t,
        )
    }

    @Test
    fun reservedWordsAreKeywordsAndOperatorsTakeTheLongestMatch() {
        val t = tokens("pub fun f(value: Int?) = value ?: 0 ..< x ??= y !== z **= 2 as? T")
        assertEquals("KEYWORD" to "pub", t[0])
        assertEquals("KEYWORD" to "fun", t[1])
        assertEquals("IDENTIFIER" to "value", t[4])
        assertEquals(
            listOf("..<", "??=", "!==", "**="),
            t.filter { it.first == "OPERATOR" && it.second.length == 3 }.map { it.second },
        )
        assertEquals("KEYWORD" to "as", t[t.size - 3])
        assertEquals("OPERATOR" to "?", t[t.size - 2])
    }
}

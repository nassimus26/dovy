// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import dev.dovy.intellij.debug.expressionAt
import org.junit.Assert.assertEquals
import org.junit.Test

/** What a hover, and Evaluate without a selection, read at the pointer. */
class ExpressionAtTest {
    private fun at(marked: String): String? {
        val offset = marked.indexOf('|')
        val text = marked.removeRange(offset, offset + 1)
        return expressionAt(text, offset)?.substring(text)
    }

    @Test
    fun `a name with what it is read from`() {
        assertEquals("line", at("sum += li|ne.price"))
        assertEquals("line.price", at("sum += line.pr|ice * 2"))
        assertEquals("lines[i + 1].name", at("print(lines[i + 1].na|me)"))
        assertEquals("a?.b", at("a?.|b"))
        assertEquals("lines", at("for line in lines| {"))
        assertEquals(null, at("total|(lines)"))
        assertEquals(null, at("1 +| 2"))
        assertEquals(null, at("f().na|me"))
        assertEquals(null, at("|"))
    }
}

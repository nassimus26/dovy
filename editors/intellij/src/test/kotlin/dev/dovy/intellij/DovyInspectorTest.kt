// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import dev.dovy.intellij.inspector.Inspector
import junit.framework.TestCase

class DovyInspectorTest : TestCase() {
    private fun el(key: String, depth: Int, type: String, extra: String = "") =
        """{"key":"$key","depth":$depth,"type":"$type","component":"","role":"None","label":null,"text":null,""" +
            """"bounds":[0,0,400,300],"enabled":true,"focused":false,"visible":true$extra}"""

    fun testTheFlatListBecomesATree() {
        val json = "[" + listOf(
            el("1_0", 0, "Column").replace("\"component\":\"\"", "\"component\":\"Counter\""),
            el("2_0", 1, "Button").replace("\"text\":null", "\"text\":\"Clicked 0\"").replace("\"focused\":false", "\"focused\":true"),
            el("3_0", 1, "Row"),
            el("4_0", 2, "TextField").replace("\"label\":null", "\"label\":\"Name\"").replace("\"enabled\":true", "\"enabled\":false"),
        ).joinToString(",") + "]"
        val roots = Inspector.parse(json)
        assertEquals(1, roots.size)
        assertEquals("Column <Counter>", roots[0].entry.title)
        assertEquals(listOf("Button", "Row"), roots[0].children.map { it.entry.type })
        assertEquals("\"Clicked 0\"  0,0 400x300  focused", roots[0].children[0].entry.details)
        assertEquals("\"Name\"  0,0 400x300  disabled", roots[0].children[1].children[0].entry.details)
    }

    fun testRunsStatesAndRedrawsAreShown() {
        val json = "[" + el("1_0", 0, "Column", ""","runs":4,"redraws":7,"states":["3","\"kept\""]""") + "]"
        val e = Inspector.parse(json)[0].entry
        assertEquals(4, e.runs)
        assertEquals("0,0 400x300  runs 4  states 3, \"kept\"  redraws 7", e.details)
    }

    fun testAFileHalfWrittenIsAnEmptyTree() {
        assertTrue(Inspector.parse("[{\"key\"").isEmpty())
        assertTrue(Inspector.parse("").isEmpty())
    }
}

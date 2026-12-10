// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import dev.dovy.intellij.run.DovyTestLocator
import org.junit.Test
import kotlin.test.assertEquals

class DovyTestLocatorTest {
    @Test
    fun locationHintsSplitIntoFileAndLine() {
        assertEquals("/p/src/a_test.dovy" to 8, DovyTestLocator.split("/p/src/a_test.dovy:8"))
        assertEquals("C:\\p\\a_test.dovy" to 3, DovyTestLocator.split("C:\\p\\a_test.dovy:3"))
        assertEquals("/p/src/a_test.dovy" to null, DovyTestLocator.split("/p/src/a_test.dovy"))
        assertEquals("C:\\p\\a_test.dovy" to null, DovyTestLocator.split("C:\\p\\a_test.dovy"))
    }

    @Test
    fun dependenciesComeFromDovyTreeJson() {
        val deps = dev.dovy.intellij.project.DovyDependencies.parse(
            """[{"name":"lib","version":"1.2.0","root":"/c/lib"},{"name":"edge","version":null,"root":"/c/edge"}]""",
        )
        assertEquals(
            listOf(
                dev.dovy.intellij.project.DovyDependency("lib", "1.2.0", "/c/lib"),
                dev.dovy.intellij.project.DovyDependency("edge", null, "/c/edge"),
            ),
            deps,
        )
    }
}

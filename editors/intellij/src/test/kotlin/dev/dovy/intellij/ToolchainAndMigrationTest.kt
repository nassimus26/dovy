// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import dev.dovy.intellij.migrate.MigratedSource
import dev.dovy.intellij.toolchain.DovyToolchain
import dev.dovy.intellij.toolchain.Version
import dev.dovy.intellij.toolchain.VersionReq
import org.junit.Test
import java.nio.file.Files
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ToolchainAndMigrationTest {
    private fun v(s: String) = Version.parse(s)!!

    @Test
    fun versionsAndRequirements() {
        assertEquals(Version(0, 1, 1), Version.parse("dovy 0.1.1"))
        assertEquals(Version(1, 2, 3), Version.parse("v1.2.3"))
        assertNull(Version.parse("0.2.0-rc.1"))
        val compatible = VersionReq.parse("0.1")!!
        assertTrue(compatible.matches(v("0.1.0")) && compatible.matches(v("0.1.9")))
        assertFalse(compatible.matches(v("0.2.0")))
        val one = VersionReq.parse("1.4")!!
        assertTrue(one.matches(v("1.9.0")))
        assertFalse(one.matches(v("2.0.0")) || one.matches(v("1.3.9")))
        val range = VersionReq.parse(">=0.1.1, <0.3")!!
        assertTrue(range.matches(v("0.2.5")))
        assertFalse(range.matches(v("0.1.0")) || range.matches(v("0.3.0")))
        assertTrue(VersionReq.parse("~0.1.2")!!.matches(v("0.1.7")))
        assertFalse(VersionReq.parse("=0.1.2")!!.matches(v("0.1.3")))
        assertNull(VersionReq.parse("soon"))
        assertNull(VersionReq.parse("0.1,"))
    }

    @Test
    fun theManifestNamesTheToolchain() {
        val dir = Files.createTempDirectory("dovy-req")
        Files.writeString(dir.resolve("dovy.toml"), "[package]\nname = \"a\"\ndovy = \"0.1\"  # pinned\n\n[dependencies]\ndovy = \"9\"\n")
        assertEquals("0.1", DovyToolchain.requirement(dir)?.text)
        Files.writeString(dir.resolve("dovy.toml"), "[package]\nname = \"a\"\n")
        assertNull(DovyToolchain.requirement(dir))
    }

    @Test
    fun sourceMapsLeadToTheOriginal() {
        val dir = Files.createTempDirectory("dovy-migrated")
        val out = dir.resolve("out")
        Files.createDirectories(out.resolve("src"))
        Files.writeString(out.resolve("dovy.toml"), "")
        Files.writeString(dir.resolve("shop.py"), "a = 1\ndef f():\n    return 2\n")
        val file = out.resolve("src/main.dovy")
        val text = "// Translated by `dovy migrate` from shop.py; each part names its original lines.\n\n" +
            "// ../shop.py:2-3\nfun f(): Int = 2\n\n// ../shop.py:1-1\nlet a = 1\n"
        assertNull(MigratedSource.originalAt(file, text, 1))
        val o = assertNotNull(MigratedSource.originalAt(file, text, 3))
        assertTrue(o.found)
        assertEquals(Triple(2, 3, 2), Triple(o.first, o.last, o.marker))
        assertEquals(dir.resolve("shop.py").toRealPath(), o.path.toRealPath())
        assertEquals(1, MigratedSource.originalAt(file, text, 6)?.first)
        assertNull(MigratedSource.originalAt(file, "fun f() {}\n// ../shop.py:1-1\n", 1))
        assertNull(MigratedSource.marker("// see foo:bar"))
        assertNull(MigratedSource.marker("// shop.py:4-2"))
    }
}

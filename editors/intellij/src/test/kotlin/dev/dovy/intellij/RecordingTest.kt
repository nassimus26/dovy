// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import dev.dovy.intellij.profile.FlameGraph
import dev.dovy.intellij.profile.Origin
import dev.dovy.intellij.profile.Places
import dev.dovy.intellij.profile.ProfileKind
import dev.dovy.intellij.profile.Profiling
import dev.dovy.intellij.profile.Recording
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.nio.file.Files
import java.nio.file.Path
import java.time.LocalDateTime

/** What is read of `dovy profile export --format json`, and the commands that make a recording. */
class RecordingTest {
    /** `main` calls `work`, which calls the library. */
    private val side = """{"calls":[{"parent":-1,"name":"all","place":"","origin":"native","own":0,"total":1000000000},
            {"parent":0,"name":"main","place":"src/main.dovy:9","origin":"project","own":0,"total":900000000},
            {"parent":1,"name":"work","place":"src/main.dovy:3","origin":"project","own":600000000,"total":900000000},
            {"parent":2,"name":"List.sort<Int>","place":"<prelude>:40","origin":"library","own":300000000,"total":300000000},
            {"parent":0,"name":"memcpy","place":"","origin":"native","own":100000000,"total":100000000}],
        "functions":[{"name":"work","place":"src/main.dovy:3","origin":"project","own":600000000,"total":900000000,"before":30.5}],
        "lines":[{"name":"src/main.dovy:3","place":"src/main.dovy:3","origin":"project","own":600000000,"total":900000000}]}"""

    private fun recording() = Recording.parse(
        """{"version":1,"kind":"cpu","build":"release/llvm/0.6.0","summary":"Processor time","compared":true,"empty":false,
        "nanos":1000000000,"samples":100,"lost":0,"hz":100,
        "graphs":[{"name":"Processor time","unit":"nanoseconds","total":1000000000,"all":$side,"own":$side}]}""",
    )

    @Test
    fun theCallTreeHoldsTheWholeExecutionWithItsTimes() {
        val r = recording()
        val g = r.graphs[0]
        val root = g.all.root
        assertEquals(listOf("main", "memcpy"), root.children.map { it.name })
        val work = root.children[0].children.single()
        assertEquals("main", work.parent!!.name)
        assertEquals("src/main.dovy:3", work.place)
        assertEquals(listOf(Origin.LIBRARY), work.children.map { it.origin })
        assertEquals("900.0 ms", g.show(work.total))
        assertEquals("60.0%", FlameGraph.percent(g.share(work.own)))
        assertTrue(r.compared && !r.isEmpty)
        assertEquals(30.5, g.all.functions.single().before!!, 1e-9)
        assertNull(g.own.lines.single().before)
    }

    @Test
    fun whatIsNoRecordingIsRefusedInWords() {
        for (text in listOf("", "[]", "{}", """{"version":2}""", """{"version":1,"graphs":[{}]}""")) {
            try {
                Recording.parse(text)
                fail("`$text` was read")
            } catch (e: IllegalArgumentException) {
                assertFalse(e.message.isNullOrBlank())
            }
        }
    }

    @Test
    fun placesAreFoundFromTheProject() {
        val dir = Files.createTempDirectory("dovy-places")
        try {
            val source = dir.resolve("src/main.dovy")
            Files.createDirectories(source.parent)
            Files.writeString(source, "fun main() {}\n")
            val places = Places(listOf(dir.resolve("elsewhere"), dir))
            assertEquals(source to 11, places.find("src/main.dovy:12"))
            assertEquals(source to 0, places.find("$source:1"))
            assertEquals(source to 0, places.find("src/main.dovy"))
            assertNull(places.find("<prelude>:3"))
            assertNull(places.find(""))
            assertNull(places.find("src/gone.dovy:1"))
        } finally {
            dir.toFile().deleteRecursively()
        }
    }

    @Test
    fun theToolchainIsToldApart() {
        assertNull(Profiling.problem("usage:\n  dovy profile KIND [options] -- PROGRAM [ARGUMENTS]"))
        val missing = "error: `dovy profile` runs `dovy-monitor`, which is not beside `dovy` nor on PATH: it ships in the release archives"
        assertTrue(Profiling.problem(missing, windows = false)!!.startsWith("dovy-monitor is missing"))
        assertEquals(Profiling.NOT_ON_WINDOWS, Profiling.problem(missing, windows = true))
        // 0.5.7 attaches to a running program only, and 0.1 has no profiler.
        assertTrue(Profiling.problem("usage:\n  dovy profile cpu PID [--for 30s]", windows = false)!!.contains("0.5.8"))
        assertTrue(Profiling.problem("error: unrecognized subcommand 'profile'", windows = false)!!.contains("0.5.8"))
    }

    @Test
    fun commandsAndFiles() {
        val at = LocalDateTime.of(2027, 1, 2, 3, 4, 5)
        val root = Path.of("/work/shop")
        val file = Profiling.recordingFile(root, Path.of("/ide"), "my shop", ProfileKind.CPU, at)
        assertEquals(Path.of("/work/shop/target/profile/my-shop-cpu-20270102-030405.dovyrec"), file)
        assertEquals(Path.of("/ide/a-locks-20270102-030405.dovyrec"), Profiling.recordingFile(null, Path.of("/ide"), "a", ProfileKind.LOCKS, at))
        assertEquals(
            listOf("profile", "cpu", "--quiet", "--hz", "999", "-o", file.toString(), "--", "/p", "--for", "x y"),
            Profiling.recordArguments(ProfileKind.CPU, file, "/p", listOf("--for", "x y")),
        )
        assertEquals(listOf("/a b/shop"), Profiling.built("Compiling\nBuilt /a b/shop\n"))
        assertTrue(Profiling.lacksReleaseTools("error: a release build needs clang 15 or later"))
        assertFalse(Profiling.lacksReleaseTools("error: unknown name `x`\n --> src/main.dovy:2:3"))
    }

    @Test
    fun theTestRunnersMarksAreMadeReadable() {
        assertEquals("hello\n", Profiling.testLine("hello\n"))
        assertNull(Profiling.testLine("\u0001begin 0\n"))
        assertEquals("test passed (14 ms)\n", Profiling.testLine("\u0001pass 0 14\n"))
        assertEquals("test failed (3 ms)\n", Profiling.testLine("\u0001fail 2 3\n"))
        assertNull(Profiling.testLine("\u0001end\n"))
    }

    @Test
    fun aLongNameIsCut() {
        val width = { s: String -> s.length * 10 }
        assertEquals("main", FlameGraph.cut("main", 40, width))
        assertEquals("ma…", FlameGraph.cut("mainly", 39, width))
        assertEquals("", FlameGraph.cut("mainly", 9, width))
    }

    /** The real thing: a program built, recorded from its start to its end, and read back. */
    @Test
    fun aRealProgramIsRecorded() {
        val dovy = System.getProperty("dovy.binary")
        val monitor = Path.of(dovy).resolveSibling("dovy-monitor")
        assumeTrue("dovy and dovy-monitor are not built", Files.isExecutable(Path.of(dovy)) && Files.isExecutable(monitor))
        val dir = Files.createTempDirectory("dovy-profile")
        try {
            val source = dir.resolve("hot.dovy")
            Files.writeString(
                source,
                "fun hot(n: Int): Int {\n    var x = n\n    for i in 0..<30000000 {\n        x = (x * 1103515245 + 12345 + i) % 2147483647\n    }\n" +
                    "    return x\n}\n\nfun main() {\n    print(hot(hot(3)))\n}\n",
            )
            fun run(vararg args: String): String {
                val p = ProcessBuilder(dovy, *args).directory(dir.toFile()).redirectErrorStream(true).start()
                return p.inputStream.bufferedReader().readText().also { assertEquals(it, 0, p.waitFor()) }
            }
            val program = Profiling.built(run("build", "hot.dovy", "-o", dir.resolve("hot").toString())).single()
            val file = dir.resolve("hot.dovyrec")
            run(*Profiling.recordArguments(ProfileKind.CPU, file, program, emptyList()).toTypedArray())
            val recording = Recording.parse(run("profile", "export", file.toString(), "--format", "json", "-o", "-"))
            assertEquals("cpu", recording.kind)
            assertTrue(recording.summary, "dev build" in recording.summary)
            val hot = recording.graphs[0].own.functions.first()
            assertEquals("hot", hot.name)
            assertEquals(source.toRealPath(), Places(listOf(dir)).find(hot.place)!!.first.toRealPath())
            assertNotNull(recording.graphs[0].all.root.children.firstOrNull { it.total > 0 })
        } finally {
            dir.toFile().deleteRecursively()
        }
    }
}

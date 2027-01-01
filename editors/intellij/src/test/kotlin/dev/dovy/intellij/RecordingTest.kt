// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import dev.dovy.intellij.profile.FlameGraph
import dev.dovy.intellij.profile.Frame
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

/** What a recording says: the call tree, the tables and the comparison, and the commands that make one. */
class RecordingTest {
    /** `main` calls `work` at two lines; `work` recurses once and calls the library. */
    private fun recording(hot: Int = 60) = Recording.parse(
        """{"version":1,"kind":"cpu","build":"release/llvm/0.6.0","nanos":1000000000,"samples":100,"lost":0,"hz":100,
        "frames":[["work","src/main.dovy:3"],["main","src/main.dovy:9"],["main","src/main.dovy:10"],["List.sort<Int>","<prelude>:40"],["memcpy",""]],
        "graphs":[{"name":"Processor time","unit":"samples","total":100,"stacks":[[$hot,0,1],[10,0,0,2],[${80 - hot},3,0,1],[0,4,3,0,1],[10,4]]}]}""",
    )

    @Test
    fun theCallTreeHoldsTheWholeExecutionWithItsTimes() {
        val g = recording().graphs[0]
        val root = g.tree()
        assertEquals(100L, root.total)
        assertEquals(listOf("main", "memcpy"), root.children.map { it.name })
        val main = root.children[0]
        assertEquals(90L, main.total)
        assertEquals(0L, main.own)
        assertEquals("the line that weighs most", "src/main.dovy:9", main.place)
        val work = main.children.single()
        assertEquals(90L, work.total)
        assertEquals(60L, work.own)
        assertEquals(listOf("List.sort<Int>", "work"), work.children.map { it.name })
        // 100 samples a second: each stands for 10 ms.
        assertEquals("900.0 ms", g.show(main.total))
        assertEquals("90.0%", FlameGraph.percent(g.share(main.total)))
    }

    @Test
    fun aRecursiveFunctionCountsOnceInAStack() {
        val rows = recording().graphs[0].shares { it.name }
        val work = rows.first()
        assertEquals("work", work.name)
        assertEquals(70L, work.own)
        assertEquals(90L, work.total)
        val lines = recording().graphs[0].shares { it.place }
        assertEquals(setOf("src/main.dovy:3", "src/main.dovy:9", "src/main.dovy:10", "<prelude>:40"), lines.map { it.name }.toSet())
    }

    @Test
    fun yourCodeOnlyGivesTheLibrarysTimeToItsCaller() {
        val g = recording().graphs[0].projectOnly()
        assertEquals(100L, g.tree().total)
        val work = g.shares { it.name }.first { it.name == "work" }
        assertEquals(90L, work.own)
        assertTrue(g.shares { it.name }.none { it.name == "List.sort<Int>" || it.name == "memcpy" })
    }

    @Test
    fun theOriginOfAFrame() {
        assertEquals(Origin.PROJECT, Frame("a", "src/a.dovy:1").origin)
        assertEquals(Origin.LIBRARY, Frame("a", "<prelude>:1").origin)
        assertEquals(Origin.NATIVE, Frame("poll", "").origin)
    }

    @Test
    fun twoRecordingsCompareByShare() {
        val rows = Recording.compare(recording(60).graphs[0], recording(20).graphs[0]) { it.name }
        val work = rows.first { it.name == "work" }
        assertEquals(30.0, work.before!!, 1e-9)
        assertEquals("the largest change first", setOf("work", "List.sort<Int>"), rows.take(2).map { it.name }.toSet())
    }

    @Test
    fun theSummarySaysWhatWasMeasured() {
        assertEquals(
            "Processor time · 100 samples in 1.00 s, 100 a second · release build (llvm, Dovy 0.6.0)", recording().summary(),
        )
        val old = Recording.parse("""{"version":1,"kind":"cpu","build":"","nanos":5,"samples":0,"lost":0,"hz":99,"frames":[],"graphs":[]}""")
        assertNull(old.buildTitle())
        assertTrue(old.isEmpty)
    }

    @Test
    fun whatIsNoRecordingIsRefusedInWords() {
        for (text in listOf("", "[]", "{}", """{"version":2}""", """{"version":1,"frames":[["a"]]}""")) {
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
        assertTrue(Profiling.problem(missing)!!.startsWith("dovy-monitor is missing"))
        // 0.5.7 attaches to a running program only, and 0.1 has no profiler.
        assertTrue(Profiling.problem("usage:\n  dovy profile cpu PID [--for 30s]")!!.contains("0.6"))
        assertTrue(Profiling.problem("error: unrecognized subcommand 'profile'")!!.contains("0.6"))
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
            assertTrue(recording.summary(), recording.buildTitle()!!.startsWith("dev build"))
            val hot = recording.graphs[0].shares { it.name }.first()
            assertEquals("hot", hot.name)
            assertEquals(source.toRealPath(), Places(listOf(dir)).find(hot.place)!!.first.toRealPath())
            assertNotNull(recording.graphs[0].tree().children.firstOrNull { it.total > 0 })
        } finally {
            dir.toFile().deleteRecursively()
        }
    }
}

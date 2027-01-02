// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.google.gson.JsonObject
import dev.dovy.intellij.debug.DapClient
import dev.dovy.intellij.debug.arr
import dev.dovy.intellij.debug.int
import dev.dovy.intellij.debug.jsonOf
import dev.dovy.intellij.debug.obj
import dev.dovy.intellij.debug.str
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/**
 * The plugin's DAP client against the real `dovy dap`, in the order the
 * IDE's debug process uses: initialize, launch, breakpoints on
 * `initialized`, configurationDone, a stop at the breakpoint with its
 * stack and variables, continue, the program's output and its exit.
 */
class DapClientTest {
    private val dovy = File(System.getProperty("dovy.binary") ?: "dovy")

    @Test
    fun breakpointStackAndVariables() {
        assumeTrue("the dovy binary is built", dovy.canExecute())
        val dir = Files.createTempDirectory("dovy-dap").toFile()
        val source = File(dir, "main.dovy")
        source.writeText(
            """
            fun add(a: Int, b: Int): Int {
                let c = a + b
                return c
            }

            fun main() {
                let total = add(40, 2)
                print("total is ${'$'}total")
            }
            """.trimIndent() + "\n",
        )
        val adapter = ProcessBuilder(dovy.path, "dap").directory(dir).start()
        val events = LinkedBlockingQueue<Pair<String, JsonObject>>()
        val client = DapClient(adapter.inputStream, adapter.outputStream, { e, b -> events.put(e to b) }).start()
        fun next(name: String): JsonObject {
            while (true) {
                val (e, b) = events.poll(120, TimeUnit.SECONDS) ?: error("no $name event")
                if (e == name) return b
            }
        }
        val output = StringBuilder()
        try {
            val caps = client.request("initialize", jsonOf("adapterID" to "dovy", "linesStartAt1" to true, "pathFormat" to "path"))
                .get(30, TimeUnit.SECONDS)
            assertNotNull(caps)
            val launch = client.request("launch", jsonOf("program" to source.path, "cwd" to dir.path))
            next("initialized")
            val set = client.request(
                "setBreakpoints",
                jsonOf("source" to jsonOf("path" to source.path), "breakpoints" to listOf(jsonOf("line" to 3))),
            ).get(30, TimeUnit.SECONDS)
            assertEquals(1, set.arr("breakpoints").size)
            client.request("configurationDone").get(30, TimeUnit.SECONDS)
            launch.get(120, TimeUnit.SECONDS)

            val stopped = next("stopped")
            assertEquals("breakpoint", stopped.str("reason"))
            val thread = stopped.int("threadId")!!
            val frames = client.request("stackTrace", jsonOf("threadId" to thread, "levels" to 20)).get(30, TimeUnit.SECONDS)
                .arr("stackFrames")
            val top = frames.first()
            assertEquals(3, top.int("line"))
            assertTrue(top.obj("source")?.str("path")?.endsWith("main.dovy") == true, "the top frame is in main.dovy")
            assertTrue(frames.any { it.int("line") == 7 }, "main calls add on line 7")

            val scopes = client.request("scopes", jsonOf("frameId" to top.int("id"))).get(30, TimeUnit.SECONDS).arr("scopes")
            val locals = client.request("variables", jsonOf("variablesReference" to scopes.first().int("variablesReference")))
                .get(30, TimeUnit.SECONDS).arr("variables")
            val c = locals.firstOrNull { it.str("name") == "c" }
            assertEquals("42", c?.str("value"), "c is 42 in $locals")

            client.request("continue", jsonOf("threadId" to thread)).get(30, TimeUnit.SECONDS)
            while (true) {
                val (e, b) = events.poll(60, TimeUnit.SECONDS) ?: error("the program did not end")
                if (e == "output") output.append(b.str("output"))
                if (e == "exited" || e == "terminated") break
            }
            client.request("disconnect", jsonOf("terminateDebuggee" to true)).exceptionally { null }.get(10, TimeUnit.SECONDS)
        } finally {
            client.close()
            adapter.destroy()
            dir.deleteRecursively()
        }
    }

    /** A test launched by its name stops where it fails, as `DovyDebugProcess` asks for both. */
    @Test
    fun aTestStopsAtItsFailure() {
        assumeTrue("the dovy binary is built", dovy.canExecute())
        val dir = Files.createTempDirectory("dovy-dap-test").toFile()
        File(dir, "dovy.toml").writeText("[package]\nname = \"shop\"\nversion = \"0.1.0\"\n")
        File(dir, "src").mkdirs()
        File(dir, "src/main.dovy").writeText(
            """
            fun third(items: List<Int>): Int {
                return items[2]
            }

            fun main() {
                print(third([1, 2, 3]))
            }

            test "takes the third" {
                assert(third([1, 2]) == 3)
            }
            """.trimIndent() + "\n",
        )
        val adapter = ProcessBuilder(dovy.path, "dap").directory(dir).start()
        val events = LinkedBlockingQueue<Pair<String, JsonObject>>()
        val client = DapClient(adapter.inputStream, adapter.outputStream, { e, b -> events.put(e to b) }).start()
        fun next(name: String): JsonObject {
            while (true) {
                val (e, b) = events.poll(120, TimeUnit.SECONDS) ?: error("no $name event")
                if (e == name) return b
            }
        }
        try {
            val can = client.request("initialize", jsonOf("adapterID" to "dovy", "linesStartAt1" to true, "pathFormat" to "path"))
                .get(30, TimeUnit.SECONDS)
            assertEquals(listOf("failures"), can.arr("exceptionBreakpointFilters").map { it.str("filter") })
            client.request("launch", jsonOf("program" to dir.path, "cwd" to dir.path, "test" to "takes the third"))
            next("initialized")
            client.request("setExceptionBreakpoints", jsonOf("filters" to listOf("failures"))).get(30, TimeUnit.SECONDS)
            client.request("configurationDone")
            val stopped = next("stopped")
            assertEquals("exception", stopped.str("reason"))
            assertEquals("index out of range", stopped.str("text"))
            val thread = stopped.int("threadId")!!
            val top = client.request("stackTrace", jsonOf("threadId" to thread, "levels" to 20)).get(30, TimeUnit.SECONDS)
                .arr("stackFrames").first()
            assertEquals(2, top.int("line"))
            client.request("disconnect", jsonOf("terminateDebuggee" to true)).exceptionally { null }.get(10, TimeUnit.SECONDS)
        } finally {
            client.close()
            adapter.destroy()
            dir.deleteRecursively()
        }
    }
}

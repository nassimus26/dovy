// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.google.gson.JsonObject
import com.intellij.openapi.util.SystemInfo
import dev.dovy.intellij.debug.DapClient
import dev.dovy.intellij.debug.DebugRecorder
import dev.dovy.intellij.debug.DebugRecorder.State
import dev.dovy.intellij.debug.DebugRecording
import dev.dovy.intellij.debug.jsonOf
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.file.Files
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Recording in the debugger, against the real `dovy dap`, and with an adapter that cannot. */
class DebugRecorderTest {
    private val dovy = File(System.getProperty("dovy.binary") ?: "dovy")

    @Test
    fun anOlderAdapterIsNotAsked() {
        val sent = ByteArrayOutputStream()
        val client = DapClient(ByteArrayInputStream(ByteArray(0)), sent, { _, _ -> })
        val recorder = DebugRecorder(client, {}, {})
        recorder.initialized(jsonOf("supportsConfigurationDoneRequest" to true))
        assertEquals(State.UNABLE, recorder.state)
        recorder.start("cpu").get(1, TimeUnit.SECONDS)
        recorder.stop().get(1, TimeUnit.SECONDS)
        assertEquals(0, sent.size(), "an unknown request ends lldb-dap")
    }

    @Test
    fun aDebuggedProgramIsRecorded() {
        val monitor = dovy.resolveSibling("dovy-monitor" + if (SystemInfo.isWindows) ".exe" else "")
        assumeTrue("dovy and dovy-monitor are built", dovy.canExecute() && monitor.canExecute())
        val dir = Files.createTempDirectory("dovy-record").toFile()
        val source = File(dir, "main.dovy")
        source.writeText(
            "fun hot(n: Int): Int {\n    var x = n\n    for i in 0..<2000000 {\n        x = (x * 1103515245 + 12345 + i) % 2147483647\n    }\n" +
                "    return x\n}\n\nfun main() {\n    var x = 3\n    while true {\n        x = hot(x)\n        sleep(1ms)\n    }\n}\n",
        )
        val adapter = ProcessBuilder(dovy.path, "dap").directory(dir).redirectError(ProcessBuilder.Redirect.DISCARD).start()
        val events = LinkedBlockingQueue<Pair<String, JsonObject>>()
        val made = LinkedBlockingQueue<DebugRecording>()
        val problems = LinkedBlockingQueue<String>()
        lateinit var recorder: DebugRecorder
        val client = DapClient(adapter.inputStream, adapter.outputStream, { e, b ->
            if (e == "dovy/profile") recorder.told(b)
            events.put(e to b)
        })
        recorder = DebugRecorder(client, made::put, problems::put)
        client.start()
        fun next(name: String): JsonObject {
            while (true) {
                val (e, b) = events.poll(120, TimeUnit.SECONDS) ?: error("no $name event")
                if (e == name) return b
            }
        }
        try {
            val hello = jsonOf("adapterID" to "dovy", "linesStartAt1" to true, "pathFormat" to "path")
            recorder.initialized(client.request("initialize", hello).get(30, TimeUnit.SECONDS))
            assertEquals(State.IDLE, recorder.state)
            assertEquals(listOf("cpu", "wall", "memory", "locks"), recorder.kinds)
            val launch = client.request("launch", jsonOf("program" to source.path, "cwd" to dir.path))
            next("initialized")
            client.request("configurationDone").get(30, TimeUnit.SECONDS)
            launch.get(120, TimeUnit.SECONDS)
            next("process")

            client.request("pause", jsonOf("threadId" to 1)).get(30, TimeUnit.SECONDS)
            val thread = next("stopped").get("threadId").asInt
            recorder.start("cpu").get(10, TimeUnit.SECONDS)
            assertEquals(State.IDLE, recorder.state)
            assertTrue("is stopped" in problems.poll(1, TimeUnit.SECONDS).orEmpty())

            client.request("continue", jsonOf("threadId" to thread)).get(30, TimeUnit.SECONDS)
            recorder.start("cpu").get(60, TimeUnit.SECONDS)
            assertEquals(State.RECORDING, recorder.state, "${problems.peek()}")
            Thread.sleep(2000)
            recorder.stop().get(60, TimeUnit.SECONDS)
            assertNull(problems.peek())
            val recording = assertNotNull(made.poll(1, TimeUnit.SECONDS))
            assertNotNull(recording.built)
            assertEquals(State.IDLE, recorder.state)
            val shown = ProcessBuilder(dovy.path, "profile", "export", recording.file.toString(), "--format", "json", "-o", "-")
                .redirectError(ProcessBuilder.Redirect.DISCARD).start().inputStream.bufferedReader().readText()
            assertTrue("\"name\":\"hot\"" in shown, shown.take(500))
            Files.delete(recording.file)
            client.request("disconnect", jsonOf("terminateDebuggee" to true)).exceptionally { null }.get(10, TimeUnit.SECONDS)
        } finally {
            client.close()
            if (!adapter.waitFor(5, TimeUnit.SECONDS)) adapter.destroy()
            dir.deleteRecursively()
        }
    }
}

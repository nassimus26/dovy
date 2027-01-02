// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.execution.Executor
import com.intellij.execution.RunManager
import com.intellij.execution.configurations.ConfigurationTypeUtil
import com.intellij.execution.process.ProcessHandler
import com.intellij.execution.runners.ExecutionEnvironmentBuilder
import com.intellij.execution.ui.RunContentDescriptor
import com.intellij.openapi.util.Disposer
import com.intellij.openapi.util.SystemInfo
import com.intellij.openapi.util.io.FileUtil
import com.intellij.testFramework.FileEditorManagerTestCase
import com.intellij.testFramework.PlatformTestUtil
import dev.dovy.intellij.profile.DovyProfileExecutor
import dev.dovy.intellij.profile.Profiling
import dev.dovy.intellij.profile.Recording
import dev.dovy.intellij.run.DovyCommand
import dev.dovy.intellij.run.DovyConfigurationType
import dev.dovy.intellij.run.DovyRunConfiguration
import java.nio.file.Files
import java.nio.file.Path

/** `dovy` and the `dovy-monitor` beside it, when both are built. */
internal fun builtDovy(): Path? {
    val exe = if (SystemInfo.isWindows) ".exe" else ""
    val dovy = Path.of(System.getProperty("dovy.binary").removeSuffix(".exe") + exe)
    return dovy.takeIf { Files.isExecutable(it) && Files.isExecutable(it.resolveSibling("dovy-monitor$exe")) }
}

/** A project of one file, in a new directory unless [dir] is given. */
internal fun newProject(name: String, source: String, dir: Path = FileUtil.createTempDirectory("dovy-run", name).toPath()): Path {
    Files.createDirectories(dir.resolve("src"))
    Files.writeString(dir.resolve("dovy.toml"), "[package]\nname = \"$name\"\nversion = \"0.1.0\"\n")
    Files.writeString(dir.resolve("src/main.dovy"), source)
    return dir
}

/** Run with Profiling as its button does it: built, started, recorded, and stopped with Stop. */
class ProfilingRunTest : FileEditorManagerTestCase() {
    fun testAProgramIsRecordedToItsEnd() {
        val recording = record(
            "hot",
            "Processor time",
            "fun hot(n: Int): Int {\n    var x = n\n    for i in 0..<200000000 {\n        x = (x * 1103515245 + 12345 + i) % 2147483647\n    }\n" +
                "    return x\n}\n\nfun main() {\n    print(hot(hot(3)))\n}\n",
        ) {} ?: return
        assertEquals("cpu", recording.kind)
        assertEquals("hot", recording.graphs[0].own.functions.first().name)
    }

    fun testStopKeepsTheRecording() {
        val recording = record("endless", "Wall time", "fun main() {\n    while true {\n        sleep(10ms)\n    }\n}\n") { handler ->
            val until = System.nanoTime() + 3_000_000_000
            PlatformTestUtil.waitWithEventsDispatching("three seconds", { System.nanoTime() > until }, 10)
            assertFalse("the program ended by itself", handler.isProcessTerminated)
            handler.destroyProcess()
        } ?: return
        assertEquals("wall", recording.kind)
        assertFalse(recording.isEmpty)
    }

    private fun record(name: String, kind: String, source: String, meanwhile: (ProcessHandler) -> Unit): Recording? {
        val dovy = builtDovy() ?: return null
        val dir = newProject(name, source)
        val settings = DovyProjectSettings.getInstance(project)
        val before = settings.dovyPath
        var content: RunContentDescriptor? = null
        settings.dovyPath = dovy.toString()
        try {
            val factory = ConfigurationTypeUtil.findConfigurationType(DovyConfigurationType::class.java).factory
            val configuration = DovyRunConfiguration(project, factory, name)
            configuration.command = DovyCommand.RUN
            configuration.target = dir.toString()
            val executor = Executor.EXECUTOR_EXTENSION_NAME.extensionList.filterIsInstance<DovyProfileExecutor>().single()
                .childExecutors().single { it.actionName == kind }
            val chosen = RunManager.getInstance(project).createConfiguration(configuration, factory)
            val environment = ExecutionEnvironmentBuilder.create(executor, chosen).build { content = it }
            environment.runner.execute(environment)
            PlatformTestUtil.waitWithEventsDispatching("the program does not start", { content != null }, 180)
            val handler = content!!.processHandler!!
            meanwhile(handler)
            PlatformTestUtil.waitWithEventsDispatching("the recording does not end", { handler.isProcessTerminated }, 120)
            val made = dir.resolve("target/profile")
            val files = if (Files.isDirectory(made)) Files.list(made).use { it.toList() } else emptyList()
            assertEquals("the recordings of $name: $files", 1, files.count { it.toString().endsWith(".dovyrec") })
            val file = files.single { it.toString().endsWith(".dovyrec") }
            PlatformTestUtil.waitWithEventsDispatching("the recording is not opened", {
                manager!!.openFiles.any { it.name == file.fileName.toString() }
            }, 30)
            return Profiling.load(project, file)
        } finally {
            settings.dovyPath = before
            content?.let { Disposer.dispose(it) }
        }
    }
}

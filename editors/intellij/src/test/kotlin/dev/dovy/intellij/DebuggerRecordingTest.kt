// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.execution.RunManager
import com.intellij.execution.configurations.ConfigurationTypeUtil
import com.intellij.execution.executors.DefaultDebugExecutor
import com.intellij.execution.runners.ExecutionEnvironmentBuilder
import com.intellij.execution.ui.layout.impl.RunnerContentUi
import com.intellij.openapi.actionSystem.ActionManager
import com.intellij.openapi.actionSystem.ActionUiKind
import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.actionSystem.DefaultActionGroup
import com.intellij.openapi.actionSystem.Separator
import com.intellij.openapi.actionSystem.impl.SimpleDataContext
import com.intellij.openapi.util.Disposer
import com.intellij.testFramework.FileEditorManagerTestCase
import com.intellij.testFramework.PlatformTestUtil
import com.intellij.ui.docking.DockManager
import com.intellij.xdebugger.XDebugSession
import com.intellij.xdebugger.XDebuggerManager
import dev.dovy.intellij.debug.DebugRecorder
import dev.dovy.intellij.debug.DovyDebugProcess
import dev.dovy.intellij.profile.Profiling
import dev.dovy.intellij.run.DovyCommand
import dev.dovy.intellij.run.DovyConfigurationType
import dev.dovy.intellij.run.DovyRunConfiguration

/** A real debug session whose program is recorded as the toolbar's buttons do it. */
class DebuggerRecordingTest : FileEditorManagerTestCase() {
    /** The debugger's buttons: they record the program, open the recording, and its times come to the source. */
    fun testADebuggedProgramIsRecordedFromTheToolbar() {
        val dovy = builtDovy() ?: return
        val dir = newProject("busy", BUSY)
        val settings = DovyProjectSettings.getInstance(project)
        val before = settings.dovyPath
        settings.dovyPath = dovy.toString()
        var session: XDebugSession? = null
        try {
            val factory = ConfigurationTypeUtil.findConfigurationType(DovyConfigurationType::class.java).factory
            val configuration = DovyRunConfiguration(project, factory, "busy")
            configuration.command = DovyCommand.RUN
            configuration.target = dir.toString()
            val chosen = RunManager.getInstance(project).createConfiguration(configuration, factory)
            val environment = ExecutionEnvironmentBuilder.create(DefaultDebugExecutor.getDebugExecutorInstance(), chosen).build()
            environment.runner.execute(environment)
            PlatformTestUtil.waitWithEventsDispatching("no debug session", {
                session = XDebuggerManager.getInstance(project).debugSessions.firstOrNull()
                session != null
            }, 60)
            val process = session!!.debugProcess as DovyDebugProcess
            val recorder = process.recorder
            PlatformTestUtil.waitWithEventsDispatching("the adapter cannot record", { recorder.state == DebugRecorder.State.IDLE }, 120)
            val toolbar = DefaultActionGroup()
            process.registerAdditionalActions(DefaultActionGroup(), toolbar, DefaultActionGroup())
            val buttons = toolbar.getChildren(ActionManager.getInstance()).filter { it !is Separator }
            val (start, stop) = buttons
            assertTrue(shown(start))
            assertFalse(shown(stop))
            val cpu = (start as DefaultActionGroup).getChildren(ActionManager.getInstance()).first { it.templatePresentation.text == "Processor time" }
            // Refused until the program runs.
            PlatformTestUtil.waitWithEventsDispatching("the recording does not begin", {
                if (recorder.state == DebugRecorder.State.IDLE) press(cpu)
                recorder.state == DebugRecorder.State.RECORDING
            }, 180)
            assertFalse(shown(start))
            assertTrue(shown(stop))
            val until = System.nanoTime() + 2_000_000_000
            PlatformTestUtil.waitWithEventsDispatching("two seconds", { System.nanoTime() > until }, 10)
            press(stop)
            PlatformTestUtil.waitWithEventsDispatching("the recording is not opened", {
                manager!!.openFiles.any { it.extension == "dovyrec" }
            }, 60)
            val file = manager!!.openFiles.first { it.extension == "dovyrec" }.toNioPath()
            assertEquals(dir.resolve("target/profile").toRealPath(), file.parent.toRealPath())
            assertEquals("hot", Profiling.load(project, file).graphs[0].own.functions.first().name)
        } finally {
            settings.dovyPath = before
            session?.let { s ->
                s.stop()
                PlatformTestUtil.waitWithEventsDispatching("the session does not end", { s.isStopped }, 30)
                Disposer.dispose(s.consoleView)
                // The splitters of its tab, which the editors' test would take for an editor's.
                DockManager.getInstance(project).containers.filterIsInstance<RunnerContentUi>().forEach(Disposer::dispose)
            }
        }
    }

    private fun event(action: AnAction): AnActionEvent =
        AnActionEvent.createEvent(SimpleDataContext.getProjectContext(project), action.templatePresentation.clone(), "test", ActionUiKind.TOOLBAR, null)

    private fun shown(action: AnAction): Boolean = event(action).also { action.update(it) }.presentation.isVisible

    private fun press(action: AnAction) = action.actionPerformed(event(action))

    private companion object {
        const val BUSY = "fun hot(n: Int): Int {\n    var x = n\n    for i in 0..<2000000 {\n" +
            "        x = (x * 1103515245 + 12345 + i) % 2147483647\n    }\n    return x\n}\n\n" +
            "fun main() {\n    var x = 3\n    while true {\n        x = hot(x)\n        sleep(1ms)\n    }\n}\n"
    }
}

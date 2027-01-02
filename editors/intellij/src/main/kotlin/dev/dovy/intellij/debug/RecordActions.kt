// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.debug

import com.intellij.icons.AllIcons
import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.actionSystem.DefaultActionGroup
import com.intellij.openapi.project.DumbAwareAction
import dev.dovy.intellij.debug.DebugRecorder.State
import dev.dovy.intellij.profile.ProfileKind

/** The buttons of the debugger's toolbar that record the program. */
object RecordActions {
    /** A menu of what can be recorded, there while nothing is. */
    fun start(recorder: DebugRecorder): AnAction =
        object : DefaultActionGroup("Record the Debugged Program", ProfileKind.entries.map { StartRecording(recorder, it) }) {
            init {
                templatePresentation.icon = AllIcons.Actions.Profile
                templatePresentation.description = "Record the program with a profiler, without the time it is stopped"
                isPopup = true
            }

            override fun getActionUpdateThread(): ActionUpdateThread = ActionUpdateThread.BGT

            override fun update(e: AnActionEvent) {
                e.presentation.isVisible = recorder.state == State.IDLE || recorder.state == State.STARTING
                e.presentation.isEnabled = recorder.state == State.IDLE
            }
        }

    fun stop(recorder: DebugRecorder): AnAction = StopRecording(recorder)

    private class StartRecording(private val recorder: DebugRecorder, private val kind: ProfileKind) :
        DumbAwareAction(kind.title, null, kind.icon) {
        override fun getActionUpdateThread(): ActionUpdateThread = ActionUpdateThread.BGT

        override fun update(e: AnActionEvent) {
            e.presentation.isEnabledAndVisible = kind.id in recorder.kinds
        }

        override fun actionPerformed(e: AnActionEvent) {
            recorder.start(kind.id)
        }
    }

    private class StopRecording(private val recorder: DebugRecorder) :
        DumbAwareAction("Stop the Recording and Show It", null, AllIcons.Debugger.Db_set_breakpoint) {
        override fun getActionUpdateThread(): ActionUpdateThread = ActionUpdateThread.BGT

        override fun update(e: AnActionEvent) {
            e.presentation.isVisible = recorder.state == State.RECORDING || recorder.state == State.STOPPING
            e.presentation.isEnabled = recorder.state == State.RECORDING
        }

        override fun actionPerformed(e: AnActionEvent) {
            recorder.stop()
        }
    }
}

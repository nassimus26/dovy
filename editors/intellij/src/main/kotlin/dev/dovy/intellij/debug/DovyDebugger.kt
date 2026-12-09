// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.debug

import com.intellij.execution.configurations.RunProfile
import com.intellij.execution.configurations.RunProfileState
import com.intellij.execution.executors.DefaultDebugExecutor
import com.intellij.execution.runners.AsyncProgramRunner
import com.intellij.execution.runners.ExecutionEnvironment
import com.intellij.execution.ui.RunContentDescriptor
import com.intellij.openapi.editor.Document
import com.intellij.openapi.editor.EditorFactory
import com.intellij.openapi.fileTypes.FileType
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.xdebugger.XDebugProcess
import com.intellij.xdebugger.XDebugProcessStarter
import com.intellij.xdebugger.XDebugSession
import com.intellij.xdebugger.XDebuggerManager
import com.intellij.xdebugger.XExpression
import com.intellij.xdebugger.XSourcePosition
import com.intellij.xdebugger.breakpoints.XBreakpointProperties
import com.intellij.xdebugger.breakpoints.XLineBreakpointType
import com.intellij.xdebugger.evaluation.EvaluationMode
import com.intellij.xdebugger.evaluation.XDebuggerEditorsProvider
import dev.dovy.intellij.DovyFileType
import dev.dovy.intellij.isDovy
import dev.dovy.intellij.run.DovyCommand
import dev.dovy.intellij.run.DovyRunConfiguration
import org.jetbrains.concurrency.Promise
import org.jetbrains.concurrency.resolvedPromise

/** Line breakpoints in `.dovy` files. */
class DovyLineBreakpointType : XLineBreakpointType<XBreakpointProperties<*>>("dovy-line", "Dovy Line Breakpoints") {
    override fun canPutAt(file: VirtualFile, line: Int, project: Project): Boolean = file.isDovy()
    override fun createBreakpointProperties(file: VirtualFile, line: Int): XBreakpointProperties<*>? = null
}

object DovyEditorsProvider : XDebuggerEditorsProvider() {
    override fun getFileType(): FileType = DovyFileType

    override fun createDocument(
        project: Project,
        expression: XExpression,
        sourcePosition: XSourcePosition?,
        mode: EvaluationMode,
    ): Document = EditorFactory.getInstance().createDocument(expression.expression)
}

/**
 * The Debug button of a Dovy `run` configuration: `dovy dap` builds the
 * program and drives LLVM's lldb-dap; the IDE speaks the Debug Adapter
 * Protocol to it through [DovyDebugProcess].
 */
class DovyDebugRunner : AsyncProgramRunner<com.intellij.execution.configurations.RunnerSettings>() {
    override fun getRunnerId(): String = "DovyDebugRunner"

    override fun canRun(executorId: String, profile: RunProfile): Boolean =
        executorId == DefaultDebugExecutor.EXECUTOR_ID && profile is DovyRunConfiguration &&
            profile.command == DovyCommand.RUN

    override fun execute(environment: ExecutionEnvironment, state: RunProfileState): Promise<RunContentDescriptor?> {
        val configuration = environment.runProfile as DovyRunConfiguration
        val started = XDebuggerManager.getInstance(environment.project)
            .newSessionBuilder(
                object : XDebugProcessStarter() {
                    override fun start(session: XDebugSession): XDebugProcess = DovyDebugProcess(session, configuration)
                },
            )
            .environment(environment)
            .startSession()
        return resolvedPromise(started.runContentDescriptor)
    }
}

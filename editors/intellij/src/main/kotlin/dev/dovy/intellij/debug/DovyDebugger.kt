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
import com.intellij.openapi.util.TextRange
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.xdebugger.XDebugProcess
import com.intellij.xdebugger.XDebugProcessStarter
import com.intellij.xdebugger.XDebugSession
import com.intellij.xdebugger.XDebuggerManager
import com.intellij.xdebugger.XExpression
import com.intellij.xdebugger.XSourcePosition
import com.intellij.xdebugger.breakpoints.XBreakpoint
import com.intellij.xdebugger.breakpoints.XBreakpointProperties
import com.intellij.xdebugger.breakpoints.XBreakpointType
import com.intellij.xdebugger.breakpoints.XLineBreakpoint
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

    /** With it, a breakpoint offers a condition: a Dovy expression. */
    override fun getEditorsProvider(
        breakpoint: XLineBreakpoint<XBreakpointProperties<*>>,
        project: Project,
    ): XDebuggerEditorsProvider = DovyEditorsProvider
}

/**
 * "Any failure" in the Breakpoints window, on until it is turned off: the
 * program stops where it fails.
 */
class DovyFailureBreakpointType :
    XBreakpointType<XBreakpoint<XBreakpointProperties<*>>, XBreakpointProperties<*>>("dovy-failure", "Dovy Failures") {
    override fun getDisplayText(breakpoint: XBreakpoint<XBreakpointProperties<*>>): String = "Any failure"

    override fun createDefaultBreakpoint(
        creator: XBreakpointCreator<XBreakpointProperties<*>>,
    ): XBreakpoint<XBreakpointProperties<*>> = creator.createBreakpoint(null).apply { isEnabled = true }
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

private val NAME = Regex("[\\p{L}_][\\p{L}\\p{N}_]*")

/**
 * The value named at [offset] of [text], with what it is read from before
 * it: `line.price` on `price`, and `line` on `line`. Null where no name is.
 */
fun expressionAt(text: CharSequence, offset: Int): TextRange? {
    fun part(c: Char) = c.isLetterOrDigit() || c == '_'
    var start = offset.coerceAtMost(text.length)
    while (start > 0 && part(text[start - 1])) start--
    var end = offset
    while (end < text.length && part(text[end])) end++
    if (!NAME.matches(text.subSequence(start, end.coerceAtLeast(start)))) return null
    // A call is not evaluated: the debugger does not run the program.
    if (text.getOrNull(end) == '(') return null
    while (start > 0 && text[start - 1] == '.') {
        var at = start - 1
        if (text.getOrNull(at - 1) == '?') at--
        while (text.getOrNull(at - 1) == ']') {
            var depth = 0
            do {
                at--
                if (text[at] == ']') depth++ else if (text[at] == '[') depth--
            } while (at > 0 && depth > 0)
        }
        val before = at
        while (at > 0 && part(text[at - 1])) at--
        if (at == before) return null
        start = at
    }
    return TextRange(start, end)
}

/**
 * The Debug button of a Dovy `run` or `test` configuration: `dovy dap` builds
 * the program, or the tests, and drives LLVM's lldb-dap; the IDE speaks the Debug Adapter
 * Protocol to it through [DovyDebugProcess].
 */
class DovyDebugRunner : AsyncProgramRunner<com.intellij.execution.configurations.RunnerSettings>() {
    override fun getRunnerId(): String = "DovyDebugRunner"

    override fun canRun(executorId: String, profile: RunProfile): Boolean =
        executorId == DefaultDebugExecutor.EXECUTOR_ID && profile is DovyRunConfiguration &&
            (profile.command == DovyCommand.RUN || profile.command == DovyCommand.TEST)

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

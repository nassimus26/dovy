// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.debug

import com.google.gson.JsonObject
import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.process.ProcessHandler
import com.intellij.execution.process.ProcessOutputTypes
import com.intellij.icons.AllIcons
import com.intellij.openapi.diagnostic.thisLogger
import com.intellij.openapi.editor.Document
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.Key
import com.intellij.openapi.ui.MessageType
import com.intellij.openapi.util.TextRange
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.util.execution.ParametersListUtil
import com.intellij.xdebugger.XDebugProcess
import com.intellij.xdebugger.XDebugSession
import com.intellij.xdebugger.XDebuggerUtil
import com.intellij.xdebugger.XSourcePosition
import com.intellij.xdebugger.breakpoints.XBreakpoint
import com.intellij.xdebugger.breakpoints.XBreakpointHandler
import com.intellij.xdebugger.breakpoints.XBreakpointProperties
import com.intellij.xdebugger.breakpoints.XLineBreakpoint
import com.intellij.xdebugger.evaluation.XDebuggerEditorsProvider
import com.intellij.xdebugger.evaluation.XDebuggerEvaluator
import com.intellij.xdebugger.frame.XCompositeNode
import com.intellij.xdebugger.frame.XExecutionStack
import com.intellij.xdebugger.frame.XNamedValue
import com.intellij.xdebugger.frame.XStackFrame
import com.intellij.xdebugger.frame.XSuspendContext
import com.intellij.xdebugger.frame.XValueChildrenList
import com.intellij.xdebugger.frame.XValueNode
import com.intellij.xdebugger.frame.XValuePlace
import com.intellij.ui.ColoredTextContainer
import com.intellij.ui.SimpleTextAttributes
import dev.dovy.intellij.DovySettings
import dev.dovy.intellij.run.DovyCommand
import dev.dovy.intellij.run.DovyRunConfiguration
import java.io.File
import java.io.OutputStream
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit

/** The stops of `dovy dap` where a program fails. */
private const val FAILURES = "failures"

/**
 * What `dovy dap` is asked to launch for [c]: its program, or the tests of
 * its project, the one named or all of them.
 */
fun launchOf(c: DovyRunConfiguration): JsonObject {
    val dir = c.effectiveWorkingDirectory().toString()
    val env = c.env.envs.map { (k, v) -> "$k=$v" }
    val program = c.target.ifEmpty { dir }
    if (c.command == DovyCommand.TEST) {
        // An option is for `dovy test`, not for the debugger.
        val name = c.testArguments().singleOrNull()?.takeIf { !it.startsWith("-") } ?: ""
        return jsonOf("program" to program, "cwd" to dir, "test" to name, "env" to env, "stopOnEntry" to false)
    }
    return jsonOf(
        "program" to program,
        "cwd" to dir,
        "args" to ParametersListUtil.parse(c.arguments),
        "env" to env,
        "stopOnEntry" to false,
    )
}

/** The end of the name of the file of generated code. */
private const val GENERATED = ".generated.dovy"

/**
 * One debugging session through `dovy dap`. The sequence is the protocol's:
 * initialize, launch, then on the adapter's `initialized` event the
 * breakpoints of every file and configurationDone. Fibers appear as the
 * threads lldb reports.
 */

class DovyDebugProcess(session: XDebugSession, private val configuration: DovyRunConfiguration) : XDebugProcess(session) {
    private val log = thisLogger()
    private val adapter: Process
    private val client: DapClient
    private val handler = DapProcessHandler()

    /** The breakpoints of each file, in the order last sent to the adapter. */
    private val breakpoints = ConcurrentHashMap<String, MutableList<XLineBreakpoint<XBreakpointProperties<*>>>>()

    /** Adapter breakpoint id to the IDE's breakpoint. */
    private val byId = ConcurrentHashMap<Int, XLineBreakpoint<XBreakpointProperties<*>>>()

    /** "Any failure" of the Breakpoints window, while it is on. */
    @Volatile
    private var failure: XBreakpoint<XBreakpointProperties<*>>? = null

    @Volatile
    private var configured = false

    @Volatile
    private var stoppedThread: Int? = null

    init {
        val command = GeneralCommandLine(DovySettings.dovyExecutable(configuration.project), "dap")
            .withWorkDirectory(configuration.effectiveWorkingDirectory().toFile())
            .withParentEnvironmentType(GeneralCommandLine.ParentEnvironmentType.CONSOLE)
            .withCharset(Charsets.UTF_8)
        DovySettings.getInstance().lldbDapPath.takeIf { it.isNotEmpty() }?.let {
            command.withEnvironment("DOVY_LLDB_DAP", it)
        }
        adapter = command.createProcess()
        Thread({
            adapter.errorStream.bufferedReader().forEachLine { handler.print("$it\n", ProcessOutputTypes.STDERR) }
        }, "Dovy DAP stderr").apply { isDaemon = true }.start()
        client = DapClient(adapter.inputStream, adapter.outputStream, ::onEvent) {
            handler.finish(adapter.waitFor(2, TimeUnit.SECONDS).let { if (it) adapter.exitValue() else 0 })
        }.start()
    }

    override fun getEditorsProvider(): XDebuggerEditorsProvider = DovyEditorsProvider
    override fun doGetProcessHandler(): ProcessHandler = handler
    override fun getBreakpointHandlers(): Array<XBreakpointHandler<*>> = arrayOf(BreakpointHandler(), FailureHandler())

    override fun sessionInitialized() {
        val launch = launchOf(configuration)
        val program = launch.str("program")
        val what = when (launch.str("test")) {
            null -> program
            "" -> "the tests of $program"
            else -> "the test `${launch.str("test")}` of $program"
        }
        val initialize = jsonOf(
            "clientID" to "intellij",
            "clientName" to "IntelliJ Platform",
            "adapterID" to "dovy",
            "linesStartAt1" to true,
            "columnsStartAt1" to true,
            "pathFormat" to "path",
            "supportsVariableType" to true,
            "supportsRunInTerminalRequest" to false,
        )
        client.request("initialize", initialize).thenCompose {
            handler.print("Building and starting $what under the debugger\n", ProcessOutputTypes.SYSTEM)
            client.request("launch", launch)
        }.exceptionally { e ->
            val message = (e.cause ?: e).message ?: e.toString()
            handler.print("Debugging failed: $message\n", ProcessOutputTypes.STDERR)
            session.reportError(message)
            stop()
            null
        }
    }

    private fun onEvent(event: String, body: JsonObject) {
        when (event) {
            "initialized" -> {
                for (path in breakpoints.keys) sendBreakpoints(path)
                sendFailures()
                client.request("configurationDone")
                configured = true
            }
            "output" -> {
                val text = body.str("output") ?: return
                val type = when (body.str("category")) {
                    "stderr" -> ProcessOutputTypes.STDERR
                    "stdout" -> ProcessOutputTypes.STDOUT
                    "important" -> ProcessOutputTypes.STDERR
                    else -> ProcessOutputTypes.SYSTEM
                }
                handler.print(text, type)
            }
            "stopped" -> onStopped(body)
            "exited" -> handler.exitCode = body.int("exitCode") ?: 0
            "terminated" -> {
                handler.finish(handler.exitCode)
                client.request("disconnect", jsonOf("terminateDebuggee" to true))
            }
            "breakpoint" -> {
                val bp = body.obj("breakpoint") ?: return
                val ide = bp.int("id")?.let { byId[it] } ?: return
                markVerified(ide, bp)
            }
        }
    }

    private fun onStopped(body: JsonObject) {
        val threadId = body.int("threadId") ?: stoppedThread ?: 1
        stoppedThread = threadId
        client.request("threads").thenAccept { threads ->
            val list = threads.arr("threads")
            client.request("stackTrace", jsonOf("threadId" to threadId, "startFrame" to 0, "levels" to 50)).thenAccept { trace ->
                val frames = trace.arr("stackFrames").map { DovyStackFrame(it) }
                leaveGenerated(trace.arr("stackFrames").firstOrNull()?.obj("source")?.str("path"))
                val stacks = list.map { t ->
                    val id = t.int("id") ?: 0
                    DovyExecutionStack(id, t.str("name") ?: "thread $id", if (id == threadId) frames else null)
                }.ifEmpty { listOf(DovyExecutionStack(threadId, "thread $threadId", frames)) }
                val active = stacks.firstOrNull { it.threadId == threadId } ?: stacks.first()
                val context = DovySuspendContext(active, stacks)
                val hit = body.get("hitBreakpointIds")?.takeIf { it.isJsonArray }?.asJsonArray
                    ?.firstNotNullOfOrNull { byId[it.asInt] }
                val failed = failure
                if (body.str("reason") == "exception") {
                    // Why it failed, in the console and beside the variables.
                    client.request("exceptionInfo", jsonOf("threadId" to threadId)).handle { info, _ ->
                        val why = info?.str("description") ?: body.str("text") ?: "the program failed"
                        handler.print("Stopped at a failure: $why\n", ProcessOutputTypes.STDERR)
                        session.reportMessage(why, MessageType.ERROR)
                    }
                }
                if (body.str("reason") == "exception" && failed != null) {
                    if (!session.breakpointReached(failed, null, context)) {
                        client.request("continue", jsonOf("threadId" to threadId))
                    }
                } else if (body.str("reason") == "breakpoint" && hit != null) {
                    if (!session.breakpointReached(hit, null, context)) {
                        client.request("continue", jsonOf("threadId" to threadId))
                    }
                } else {
                    session.positionReached(context)
                }
            }
        }.exceptionally { e ->
            log.warn("cannot read the stopped thread", e)
            null
        }
    }

    private fun sendBreakpoints(path: String) {
        val list = breakpoints[path]?.toList() ?: emptyList()
        val args = jsonOf(
            "source" to jsonOf("path" to path, "name" to File(path).name),
            "breakpoints" to list.map { b ->
                jsonOf(
                    "line" to b.line + 1,
                    "condition" to b.conditionExpression?.expression?.takeIf(String::isNotBlank),
                )
            },
            "sourceModified" to false,
        )
        client.request("setBreakpoints", args).thenAccept { body ->
            val answered = body.arr("breakpoints")
            byId.entries.removeIf { it.value in list }
            for ((i, b) in list.withIndex()) {
                val bp = answered.getOrNull(i) ?: continue
                bp.int("id")?.let { byId[it] = b }
                markVerified(b, bp)
            }
        }.exceptionally { e ->
            log.info("setBreakpoints failed: ${e.message}")
            null
        }
    }

    private fun markVerified(b: XLineBreakpoint<XBreakpointProperties<*>>, bp: JsonObject) {
        if (bp.get("verified")?.asBoolean == true) {
            session.setBreakpointVerified(b)
        } else {
            session.setBreakpointInvalid(b, bp.str("message") ?: "No code at this line")
        }
    }

    private inner class BreakpointHandler :
        XBreakpointHandler<XLineBreakpoint<XBreakpointProperties<*>>>(DovyLineBreakpointType::class.java) {
        override fun registerBreakpoint(breakpoint: XLineBreakpoint<XBreakpointProperties<*>>) {
            val path = breakpoint.presentableFilePath.takeIf { File(it).isAbsolute } ?: breakpoint.fileUrl.removePrefix("file://")
            val list = breakpoints.computeIfAbsent(path) { mutableListOf() }
            synchronized(list) { if (breakpoint !in list) list += breakpoint }
            if (configured) sendBreakpoints(path)
        }

        override fun unregisterBreakpoint(breakpoint: XLineBreakpoint<XBreakpointProperties<*>>, temporary: Boolean) {
            for ((path, list) in breakpoints) {
                if (synchronized(list) { list.remove(breakpoint) } && configured) sendBreakpoints(path)
            }
        }
    }

    private inner class FailureHandler :
        XBreakpointHandler<XBreakpoint<XBreakpointProperties<*>>>(DovyFailureBreakpointType::class.java) {
        override fun registerBreakpoint(breakpoint: XBreakpoint<XBreakpointProperties<*>>) {
            failure = breakpoint
            if (configured) sendFailures()
        }

        override fun unregisterBreakpoint(breakpoint: XBreakpoint<XBreakpointProperties<*>>, temporary: Boolean) {
            failure = null
            if (configured) sendFailures()
        }
    }

    /** Whether the program stops where it fails. */
    private fun sendFailures() {
        client.request("setExceptionBreakpoints", jsonOf("filters" to if (failure == null) emptyList<String>() else listOf(FAILURES)))
    }

    private fun threadOf(context: XSuspendContext?): Int =
        (context?.activeExecutionStack as? DovyExecutionStack)?.threadId ?: stoppedThread ?: 1

    override fun resume(context: XSuspendContext?) {
        client.request("continue", jsonOf("threadId" to threadOf(context)))
    }

    override fun startStepOver(context: XSuspendContext?) {
        client.request("next", jsonOf("threadId" to threadOf(context)))
    }

    override fun startStepInto(context: XSuspendContext?) {
        client.request("stepIn", jsonOf("threadId" to threadOf(context)))
    }

    override fun startStepOut(context: XSuspendContext?) {
        client.request("stepOut", jsonOf("threadId" to threadOf(context)))
    }

    override fun startPausing() {
        client.request("pause", jsonOf("threadId" to (stoppedThread ?: 1)))
    }

    override fun runToPosition(position: XSourcePosition, context: XSuspendContext?) {
        // A temporary breakpoint: set it with the file's others, continue, and
        // the next stop restores the list.
        val path = position.file.path
        val lines = (breakpoints[path]?.map { it.line + 1 } ?: emptyList()) + (position.line + 1)
        client.request(
            "setBreakpoints",
            jsonOf("source" to jsonOf("path" to path), "breakpoints" to lines.distinct().map { jsonOf("line" to it) }),
        ).thenAccept {
            client.request("continue", jsonOf("threadId" to threadOf(context)))
        }
        val restore = object : com.intellij.xdebugger.XDebugSessionListener {
            override fun sessionPaused() {
                session.removeSessionListener(this)
                sendBreakpoints(path)
            }
        }
        session.addSessionListener(restore)
    }

    /**
     * The file a build writes beside its output with the code the compiler
     * generates for annotations (`@Data`, `@Builder`): it is shown while the
     * program is stopped in that code, and closed once the debugger is back
     * in a file of the program (`top`, the file of the frame on top) or done.
     */
    private fun leaveGenerated(top: String?) {
        if (top != null && top.endsWith(GENERATED)) return
        val project = session.project
        com.intellij.openapi.application.ApplicationManager.getApplication().invokeLater {
            if (project.isDisposed) return@invokeLater
            val editors = com.intellij.openapi.fileEditor.FileEditorManager.getInstance(project)
            editors.openFiles.filter { it.path.endsWith(GENERATED) }.forEach { editors.closeFile(it) }
        }
    }

    override fun stop() {
        leaveGenerated(null)
        client.request("disconnect", jsonOf("terminateDebuggee" to true)).whenComplete { _, _ ->
            client.close()
            adapter.destroy()
            handler.finish(handler.exitCode)
        }
        if (!adapter.isAlive) handler.finish(handler.exitCode)
    }

    override fun getEvaluator(): XDebuggerEvaluator = object : XDebuggerEvaluator() {
        override fun getExpressionRangeAtOffset(project: Project, document: Document, offset: Int, sideEffectsAllowed: Boolean): TextRange? =
            expressionAt(document.immutableCharSequence, offset)

        override fun evaluate(expression: String, callback: XEvaluationCallback, expressionPosition: XSourcePosition?) {
            val frame = (session.currentStackFrame as? DovyStackFrame)?.id
            client.request("evaluate", jsonOf("expression" to expression, "frameId" to frame, "context" to "watch"))
                .thenAccept { body ->
                    callback.evaluated(
                        DovyValue(expression, body.str("result") ?: "", body.str("type"), body.int("variablesReference") ?: 0, expression),
                    )
                }
                .exceptionally { e ->
                    callback.errorOccurred((e.cause ?: e).message ?: "cannot evaluate")
                    null
                }
        }
    }

    inner class DovySuspendContext(private val active: DovyExecutionStack, private val all: List<DovyExecutionStack>) :
        XSuspendContext() {
        override fun getActiveExecutionStack(): XExecutionStack = active
        override fun getExecutionStacks(): Array<XExecutionStack> = all.toTypedArray()
    }

    inner class DovyExecutionStack(val threadId: Int, name: String, private var frames: List<DovyStackFrame>?) :
        XExecutionStack(name, AllIcons.Debugger.ThreadSuspended) {
        override fun getTopFrame(): XStackFrame? = frames?.firstOrNull()

        override fun computeStackFrames(firstFrameIndex: Int, container: XStackFrameContainer) {
            val known = frames
            if (known != null) {
                container.addStackFrames(known.drop(firstFrameIndex), true)
                return
            }
            client.request("stackTrace", jsonOf("threadId" to threadId, "startFrame" to 0, "levels" to 200))
                .thenAccept { trace ->
                    val loaded = trace.arr("stackFrames").map { DovyStackFrame(it) }
                    frames = loaded
                    container.addStackFrames(loaded.drop(firstFrameIndex), true)
                }
                .exceptionally { e ->
                    container.errorOccurred((e.cause ?: e).message ?: "cannot read the stack")
                    null
                }
        }
    }

    inner class DovyStackFrame(private val frame: JsonObject) : XStackFrame() {
        val id: Int = frame.int("id") ?: 0
        private val path: String? = frame.obj("source")?.str("path")
        private val line: Int = (frame.int("line") ?: 1) - 1

        private val position: XSourcePosition? by lazy {
            // The generated file is written by the build that just ran.
            path?.let { LocalFileSystem.getInstance().refreshAndFindFileByPath(it) }?.let {
                XDebuggerUtil.getInstance().createPosition(it, line)
            }
        }

        override fun getSourcePosition(): XSourcePosition? = position
        override fun getEqualityObject(): Any = id
        override fun getEvaluator(): XDebuggerEvaluator = this@DovyDebugProcess.evaluator

        override fun customizePresentation(component: ColoredTextContainer) {
            val name = frame.str("name") ?: "?"
            if (path == null) {
                component.append(name, SimpleTextAttributes.GRAYED_ATTRIBUTES)
                return
            }
            component.append(name, SimpleTextAttributes.REGULAR_ATTRIBUTES)
            component.append(":${line + 1}, ${File(path).name}", SimpleTextAttributes.GRAY_ATTRIBUTES)
            component.setIcon(AllIcons.Debugger.Frame)
        }

        override fun computeChildren(node: XCompositeNode) {
            client.request("scopes", jsonOf("frameId" to id)).thenAccept { body ->
                val scopes = body.arr("scopes")
                val list = XValueChildrenList()
                val locals = scopes.firstOrNull()
                if (locals == null) {
                    node.addChildren(list, true)
                    return@thenAccept
                }
                for (scope in scopes.drop(1)) {
                    list.addTopGroup(DovyScope(scope.str("name") ?: "scope", scope.int("variablesReference") ?: 0))
                }
                variables(locals.int("variablesReference") ?: 0, node, list)
            }.exceptionally { e ->
                node.setErrorMessage((e.cause ?: e).message ?: "cannot read the variables")
                null
            }
        }
    }

    private fun variables(reference: Int, node: XCompositeNode, into: XValueChildrenList = XValueChildrenList()) {
        if (reference == 0) {
            node.addChildren(into, true)
            return
        }
        client.request("variables", jsonOf("variablesReference" to reference)).thenAccept { body ->
            for (v in body.arr("variables")) {
                into.add(DovyValue(v.str("name") ?: "?", v.str("value") ?: "", v.str("type"), v.int("variablesReference") ?: 0, v.str("evaluateName")))
            }
            node.addChildren(into, true)
        }.exceptionally { e ->
            node.setErrorMessage((e.cause ?: e).message ?: "cannot read the variables")
            null
        }
    }

    inner class DovyScope(name: String, private val reference: Int) : com.intellij.xdebugger.frame.XValueGroup(name) {
        override fun computeChildren(node: XCompositeNode) = variables(reference, node)
    }

    /** A value; [path] is the expression by which a watch finds it again. */
    inner class DovyValue(
        name: String,
        private val value: String,
        private val type: String?,
        private val reference: Int,
        private val path: String?,
    ) : XNamedValue(name) {
        override fun getEvaluationExpression(): String? = path

        override fun computePresentation(node: XValueNode, place: XValuePlace) {
            node.setPresentation(AllIcons.Nodes.Variable, type, value, reference > 0)
        }

        override fun computeChildren(node: XCompositeNode) = variables(reference, node)
    }
}

/** The debuggee as the IDE sees it: output, and the end of the session. */
class DapProcessHandler : ProcessHandler() {
    @Volatile
    var exitCode: Int = 0

    init {
        startNotify()
    }

    fun print(text: String, type: Key<*>) = notifyTextAvailable(text, type)

    fun finish(code: Int) {
        if (!isProcessTerminated && !isProcessTerminating) notifyProcessTerminated(code)
    }

    override fun destroyProcessImpl() = notifyProcessTerminated(exitCode)
    override fun detachProcessImpl() = notifyProcessDetached()
    override fun detachIsDefault(): Boolean = false
    override fun getProcessInput(): OutputStream? = null
}

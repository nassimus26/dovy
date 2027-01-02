// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

import com.intellij.execution.DefaultExecutionResult
import com.intellij.execution.ExecutionException
import com.intellij.execution.RunManager
import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.configurations.RunProfile
import com.intellij.execution.configurations.RunProfileState
import com.intellij.execution.configurations.RunnerSettings
import com.intellij.execution.filters.TextConsoleBuilderFactory
import com.intellij.execution.process.CapturingProcessHandler
import com.intellij.execution.process.KillableColoredProcessHandler
import com.intellij.execution.process.NopProcessHandler
import com.intellij.execution.process.ProcessEvent
import com.intellij.execution.process.ProcessHandler
import com.intellij.execution.process.ProcessListener
import com.intellij.execution.process.ProcessOutput
import com.intellij.execution.process.ProcessOutputType
import com.intellij.execution.process.ProcessTerminatedListener
import com.intellij.execution.runners.AsyncProgramRunner
import com.intellij.execution.runners.ExecutionEnvironment
import com.intellij.execution.runners.RunContentBuilder
import com.intellij.execution.ui.ConsoleViewContentType
import com.intellij.execution.ui.RunContentDescriptor
import com.intellij.notification.NotificationGroupManager
import com.intellij.notification.NotificationType
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.PathManager
import com.intellij.openapi.fileEditor.FileDocumentManager
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.progress.ProgressIndicator
import com.intellij.openapi.progress.Task
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.Key
import com.intellij.openapi.util.SystemInfo
import com.intellij.openapi.util.text.StringUtil
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.util.execution.ParametersListUtil
import dev.dovy.intellij.DovySettings
import dev.dovy.intellij.isDovy
import dev.dovy.intellij.preview.Previews
import dev.dovy.intellij.run.DovyCommand
import dev.dovy.intellij.run.DovyFileLinkFilter
import dev.dovy.intellij.run.DovyRunConfiguration
import org.jetbrains.concurrency.AsyncPromise
import org.jetbrains.concurrency.Promise
import java.nio.file.Files
import java.nio.file.Path
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter

/** The `dovy profile` commands the plugin runs, and what their answers mean. */
object Profiling {
    /** Said on Windows before anything is built, and when a recording is opened, with a Dovy that cannot. */
    const val NOT_ON_WINDOWS = "On Windows, recording a program and reading a recording need a version of Dovy after 0.5.8."

    /** Whether this toolchain records a program from its start; else why not, for the user. */
    fun problem(output: String, windows: Boolean = SystemInfo.isWindows): String? = when {
        // `dovy` found `dovy-monitor`, and its usage has what is needed.
        "-- PROGRAM" in output -> null
        // No release for Windows up to 0.5.8 has `dovy-monitor`.
        windows -> NOT_ON_WINDOWS
        "dovy-monitor" in output && "which is not beside" in output ->
            "dovy-monitor is missing: it does the recording, and the release archives of Dovy have it beside dovy. " +
                "Choose a downloaded toolchain in Settings | Languages & Frameworks | Dovy, or set DOVY_MONITOR to its path."
        else ->
            "This version of Dovy cannot record a program from its start: Run with Profiling needs Dovy 0.5.8 or later. " +
                "Tools | Download Dovy Toolchain… has the releases."
    }

    /** `dovy build --release` of what [configuration] runs; a file outside a project is built to [script]. */
    fun buildArguments(configuration: DovyRunConfiguration, release: Boolean, script: Path?): List<String> {
        val args = mutableListOf(if (configuration.command == DovyCommand.TEST) "test" else "build")
        if (release) args += "--release"
        if (configuration.command == DovyCommand.TEST) {
            args += "--no-run"
            args += ParametersListUtil.parse(configuration.arguments).filter { it != "--release" }
        } else {
            if (configuration.target.isNotEmpty()) args += configuration.target
            if (script != null) args += listOf("-o", script.toString())
        }
        return args
    }

    /** The programs that `dovy build` or `dovy test --no-run` says it built. */
    fun built(output: String): List<String> =
        output.lines().filter { it.startsWith("Built ") }.map { it.removePrefix("Built ").trim() }

    fun recordArguments(kind: ProfileKind, file: Path, program: String, arguments: List<String>): List<String> =
        listOf("profile", kind.id, "--quiet") + kind.options + listOf("-o", file.toString(), "--", program) + arguments

    /**
     * Where a recording goes: `target/profile` of the project at [root],
     * which version control leaves out with the rest of the build, or
     * [elsewhere] for a file of no project.
     */
    fun recordingFile(root: Path?, elsewhere: Path, name: String, kind: ProfileKind, at: LocalDateTime): Path {
        val dir = root?.resolve("target")?.resolve("profile") ?: elsewhere
        val safe = name.replace(Regex("[^A-Za-z0-9._-]+"), "-").trim('-').ifEmpty { "program" }
        return dir.resolve("$safe-${kind.id}-${at.format(DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss"))}.dovyrec")
    }

    /** A release build needs LLVM's tools, which a dev build does without. */
    fun lacksReleaseTools(output: String): Boolean =
        Regex("(?i)\\b(clang|llvm)\\b").containsMatchIn(output) &&
            Regex("(?i)not found|could not be run|cannot run|needs|install").containsMatchIn(output)

    /** A line of the test runner for `dovy test`: what to show of it, null for nothing. */
    fun testLine(line: String): String? {
        if (!line.startsWith('\u0001')) return line
        val words = line.drop(1).trim().split(' ')
        return when (words[0]) {
            "pass" -> "test passed (${words.getOrElse(2) { "0" }} ms)\n"
            "fail" -> "test failed (${words.getOrElse(2) { "0" }} ms)\n"
            else -> null
        }
    }

    /** The file where the library's source [name], `<prelude>` or `<std>/json/json.dovy`, is shown; null when it has none. */
    fun librarySource(project: Project?, name: String): Path? {
        val line = GeneralCommandLine(DovySettings.dovyExecutable(project), "lsp", "--source", name).withCharset(Charsets.UTF_8)
        val out = try {
            CapturingProcessHandler(line).runProcess(10_000)
        } catch (_: ExecutionException) {
            return null
        }
        return if (out.exitCode == 0) Path.of(out.stdout.trim()).takeIf { Files.isRegularFile(it) } else null
    }

    /** The recording in [file], read by `dovy`, which alone knows the format, with the change since [against]. */
    fun load(project: Project?, file: Path, against: Path? = null): Recording {
        val line = GeneralCommandLine(DovySettings.dovyExecutable(project), "profile", "export", file.toString(), "--format", "json", "-o", "-")
            .withCharset(Charsets.UTF_8)
        if (against != null) line.addParameters("--against", against.toString())
        val out = try {
            CapturingProcessHandler(line).runProcess(60_000)
        } catch (e: ExecutionException) {
            throw IllegalArgumentException("dovy does not run: ${e.message}", e)
        }
        if (out.exitCode != 0) {
            if ("unknown format" in out.stderr) throw IllegalArgumentException(problem(""))
            throw IllegalArgumentException(
                if ("which is not beside" in out.stderr) problem(out.stderr) else out.stderr.trim().removePrefix("error: ").ifEmpty { "dovy profile export failed" },
            )
        }
        return Recording.parse(out.stdout)
    }
}

/**
 * Run with Profiling: builds the program of a `run` or `test` configuration,
 * optimized, starts it under `dovy profile KIND -- PROGRAM`, which records it
 * until it ends or is stopped, and opens the recording.
 */
class DovyProfileRunner : AsyncProgramRunner<RunnerSettings>() {
    override fun getRunnerId(): String = "DovyProfileRunner"

    override fun canRun(executorId: String, profile: RunProfile): Boolean =
        runs(profile) && DovyProfileExecutor.kindOf(executorId) != null

    override fun execute(environment: ExecutionEnvironment, state: RunProfileState): Promise<RunContentDescriptor?> {
        val project = environment.project
        val configuration = environment.runProfile as DovyRunConfiguration
        val kind = DovyProfileExecutor.kindOf(environment.executor.id) ?: throw ExecutionException("Nothing to record")
        FileDocumentManager.getInstance().saveAllDocuments()
        val promise = AsyncPromise<RunContentDescriptor?>()
        object : Task.Backgroundable(project, "Building ${configuration.name} for profiling", true) {
            override fun run(indicator: ProgressIndicator) {
                val ready = prepare(configuration, kind, indicator)
                ApplicationManager.getApplication().invokeLater {
                    if (project.isDisposed) promise.setResult(null) else promise.setResult(show(environment, configuration, ready))
                }
            }

            override fun onCancel() = promise.setResult(null)

            override fun onThrowable(error: Throwable) {
                // The platform says an ExecutionException in the Run tool window.
                promise.setError(error as? ExecutionException ?: ExecutionException(error.message ?: error.toString(), error))
            }
        }.queue()
        return promise
    }

    /** What to start, or the output of a build that failed. */
    private class Ready(val record: GeneralCommandLine?, val last: LastRecording, val output: String) {
        val file: Path get() = last.file
    }

    private fun prepare(configuration: DovyRunConfiguration, kind: ProfileKind, indicator: ProgressIndicator): Ready {
        fun run(args: List<String>): ProcessOutput {
            val out = CapturingProcessHandler(configuration.dovy(args)).runProcessWithProgressIndicator(indicator)
            indicator.checkCanceled()
            return out
        }
        val usage = run(listOf("profile"))
        Profiling.problem(usage.stdout + usage.stderr)?.let { throw ExecutionException(it) }

        val start = configuration.target.takeIf { it.isNotEmpty() }?.let { Path.of(it) } ?: configuration.effectiveWorkingDirectory()
        val root = Previews.projectRoot(start)
        val elsewhere = Path.of(PathManager.getSystemPath(), "dovy", "profile")
        val name = start.fileName?.toString()?.removeSuffix(".dovy") ?: "program"
        val file = Profiling.recordingFile(root, elsewhere, name, kind, LocalDateTime.now())
        Files.createDirectories(file.parent)
        val script = if (root == null) file.parent.resolve(name) else null

        var log = ""
        fun build(release: Boolean): ProcessOutput {
            val args = Profiling.buildArguments(configuration, release, script)
            val out = run(args)
            log += "dovy ${ParametersListUtil.join(args)}\n${out.stdout}${out.stderr}"
            return out
        }
        var built = build(release = true)
        if (built.exitCode != 0 && Profiling.lacksReleaseTools(built.stdout + built.stderr)) {
            log += "\nThe release build needs tools that are not here: the dev build is measured instead, which is not optimized.\n\n"
            built = build(release = false)
        }
        if (built.exitCode != 0) return Ready(null, LastRecording(file), log)
        val programs = Profiling.built(built.stdout + "\n" + built.stderr)
        val program = programs.singleOrNull() ?: throw ExecutionException(
            if (programs.isEmpty()) "There is no program here to profile: dovy built none."
            else "${programs.size} programs were built: name one member of the workspace in the configuration's File or directory.",
        )
        val arguments = if (configuration.command == DovyCommand.RUN) ParametersListUtil.parse(configuration.arguments) else emptyList()
        // The places of a recording are from where the compiler ran.
        val cwd = configuration.effectiveWorkingDirectory()
        val last = LastRecording(file, LastRecording.builtAt(cwd.resolve(program)), listOf(cwd))
        return Ready(configuration.dovy(Profiling.recordArguments(kind, file, program, arguments)), last, log)
    }

    private fun show(environment: ExecutionEnvironment, configuration: DovyRunConfiguration, ready: Ready): RunContentDescriptor {
        val project = environment.project
        val builder = TextConsoleBuilderFactory.getInstance().createBuilder(project)
        builder.addFilter(DovyFileLinkFilter(project, configuration.effectiveWorkingDirectory()))
        val console = builder.console
        val handler: ProcessHandler = if (ready.record == null) NopProcessHandler() else {
            RecordingHandler(ready.record, configuration.command == DovyCommand.TEST)
        }
        console.attachToProcess(handler)
        console.print(ready.output, if (ready.record == null) ConsoleViewContentType.ERROR_OUTPUT else ConsoleViewContentType.SYSTEM_OUTPUT)
        if (ready.record != null) {
            ProcessTerminatedListener.attach(handler)
            handler.addProcessListener(Finished(project, configuration.name, ready.last))
        }
        val content = RunContentBuilder(DefaultExecutionResult(console, handler), environment).showRunContent(environment.contentToReuse)
        if (ready.record == null) {
            handler.startNotify()
            handler.destroyProcess()
        }
        return content
    }

    /** `dovy profile`, whose program writes to the same console. */
    private class RecordingHandler(line: GeneralCommandLine, private val tests: Boolean) : KillableColoredProcessHandler(line) {
        private val pending = StringBuilder()

        override fun coloredTextAvailable(text: String, outputType: Key<*>) {
            if (!tests || !ProcessOutputType.isStdout(outputType)) {
                return super.coloredTextAvailable(text, outputType)
            }
            // The test runner speaks to `dovy test` in marked lines.
            pending.append(text)
            while (true) {
                val end = pending.indexOf("\n")
                if (end < 0) return
                val whole = pending.substring(0, end + 1)
                pending.delete(0, end + 1)
                Profiling.testLine(whole)?.let { super.coloredTextAvailable(it, outputType) }
            }
        }
    }

    /** At the end: opens the recording, or says why there is none. */
    private class Finished(private val project: Project, private val name: String, private val last: LastRecording) : ProcessListener {
        private var error: String? = null

        override fun onTextAvailable(event: ProcessEvent, outputType: Key<*>) {
            event.text.lineSequence().firstOrNull { it.startsWith("error: ") }?.let { error = it.removePrefix("error: ").trim() }
        }

        override fun processTerminated(event: ProcessEvent) {
            if (!Files.isRegularFile(last.file)) {
                tell(project, "$name was not recorded", error ?: "The program was ended before its recording was read.", NotificationType.ERROR)
                return
            }
            open(project, name, last)
        }
    }

    companion object {
        /**
         * Opens a recording of [name] that was made, and shows its times in
         * the sources, or says why there is nothing to show. Not on the
         * interface's thread.
         */
        fun open(project: Project, name: String, last: LastRecording) {
            val file = last.file
            val recording = try {
                Profiling.load(project, file)
            } catch (e: IllegalArgumentException) {
                tell(project, "$name was recorded, but the recording cannot be read", e.message.orEmpty(), NotificationType.ERROR)
                return
            }
            if (recording.isEmpty) {
                val why = when (recording.kind) {
                    "locks" -> "No fiber waited for a lock, a channel, a task or a call to C."
                    "memory" -> "It allocated less than the 512 KiB between two samples."
                    else -> "It ended after ${Graph.duration(recording.nanos)}, before the first sample: give it more to do."
                }
                tell(project, "$name ended with nothing recorded", why, NotificationType.WARNING)
                return
            }
            DovyLineTimes.getInstance(project).show(last)
            val found = LocalFileSystem.getInstance().refreshAndFindFileByNioFile(file) ?: return
            ApplicationManager.getApplication().invokeLater {
                if (!project.isDisposed) FileEditorManager.getInstance(project).openFile(found, true)
            }
        }

        fun runs(profile: RunProfile): Boolean =
            profile is DovyRunConfiguration && (profile.command == DovyCommand.RUN || profile.command == DovyCommand.TEST)

        /** Whether the action belongs in [project]; asked often, so without the index. */
        fun isDovy(project: Project): Boolean {
            if (project.isDisposed) return false
            val base = project.basePath?.let { Path.of(it) }
            return (base != null && Files.isRegularFile(base.resolve("dovy.toml"))) ||
                FileEditorManager.getInstance(project).openFiles.any { it.isDovy() } ||
                RunManager.getInstance(project).allConfigurationsList.any { it is DovyRunConfiguration }
        }

        fun tell(project: Project, title: String, text: String, type: NotificationType) {
            NotificationGroupManager.getInstance().getNotificationGroup("Dovy")
                .createNotification(title, StringUtil.escapeXmlEntities(text), type)
                .notify(project)
        }
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.run

import com.intellij.execution.DefaultExecutionResult
import com.intellij.execution.ExecutionException
import com.intellij.execution.ExecutionResult
import com.intellij.execution.Executor
import com.intellij.execution.configuration.EnvironmentVariablesData
import com.intellij.execution.configurations.CommandLineState
import com.intellij.execution.configurations.ConfigurationFactory
import com.intellij.execution.configurations.ConfigurationTypeBase
import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.configurations.LocatableConfigurationBase
import com.intellij.execution.configurations.RunConfiguration
import com.intellij.execution.configurations.RunProfileState
import com.intellij.execution.configurations.RuntimeConfigurationError
import com.intellij.execution.process.KillableColoredProcessHandler
import com.intellij.execution.process.ProcessHandler
import com.intellij.execution.process.ProcessTerminatedListener
import com.intellij.execution.runners.ExecutionEnvironment
import com.intellij.execution.runners.ProgramRunner
import com.intellij.execution.testframework.sm.SMTestRunnerConnectionUtil
import com.intellij.openapi.options.SettingsEditor
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.NotNullLazyValue
import com.intellij.openapi.util.io.FileUtil
import com.intellij.util.execution.ParametersListUtil
import dev.dovy.intellij.DovyIcons
import dev.dovy.intellij.DovySettings
import dev.dovy.intellij.inspector.Inspector
import org.jdom.Element
import java.io.File
import java.nio.file.Path

/** What a Dovy run configuration does: one `dovy` subcommand. */
enum class DovyCommand(val id: String, val title: String) {
    RUN("run", "Run"),
    BUILD("build", "Build"),
    TEST("test", "Test"),
    CHECK("check", "Check");

    override fun toString(): String = title

    companion object {
        fun of(id: String?): DovyCommand = entries.firstOrNull { it.id == id } ?: RUN
    }
}

class DovyConfigurationType : ConfigurationTypeBase(
    ID,
    "Dovy",
    "Build, run or test a Dovy project or file with the dovy command",
    NotNullLazyValue.createValue { DovyIcons.FILE },
) {
    init {
        addFactory(DovyConfigurationFactory(this))
    }

    val factory: ConfigurationFactory get() = configurationFactories[0]

    companion object {
        const val ID = "DovyRunConfiguration"
    }
}

class DovyConfigurationFactory(type: DovyConfigurationType) : ConfigurationFactory(type) {
    override fun getId(): String = "Dovy"
    override fun createTemplateConfiguration(project: Project): RunConfiguration =
        DovyRunConfiguration(project, this, "Dovy")
}

class DovyRunConfiguration(project: Project, factory: ConfigurationFactory, name: String) :
    LocatableConfigurationBase<RunProfileState>(project, factory, name) {

    var command: DovyCommand = DovyCommand.RUN

    /** A `.dovy` file or a directory inside a project; empty means the working directory's project. */
    var target: String = ""

    /** Program arguments for `run`; the test filter for `test`. */
    var arguments: String = ""
    var release: Boolean = false
    var workingDirectory: String = ""
    var env: EnvironmentVariablesData = EnvironmentVariablesData.DEFAULT

    override fun getConfigurationEditor(): SettingsEditor<out RunConfiguration> = DovyRunConfigurationEditor(project)

    override fun checkConfiguration() {
        if (target.isNotEmpty() && !File(target).exists()) {
            throw RuntimeConfigurationError("$target does not exist")
        }
    }

    override fun suggestedName(): String {
        val what = when {
            command == DovyCommand.TEST && arguments.isNotEmpty() -> arguments
            target.isNotEmpty() -> File(target).name
            else -> project.name
        }
        return "${command.title} $what"
    }

    /**
     * The arguments of `dovy test`: options and a filter, or the name of a
     * test as the gutter gives it, whose spaces do not part it.
     */
    fun testArguments(): List<String> {
        val parts = ParametersListUtil.parse(arguments)
        return if (parts.size > 1 && parts.none { it.startsWith("-") }) listOf(arguments.trim()) else parts
    }

    /** The directory `dovy` runs in. */
    fun effectiveWorkingDirectory(): Path {
        if (workingDirectory.isNotEmpty()) return Path.of(workingDirectory)
        if (target.isNotEmpty()) {
            val t = File(target)
            return (if (t.isDirectory) t else t.parentFile ?: t).toPath()
        }
        return Path.of(project.basePath ?: ".")
    }

    fun commandLine(): GeneralCommandLine {
        val args = mutableListOf(command.id)
        if (release) args += "--release"
        val extra = ParametersListUtil.parse(arguments)
        when (command) {
            // The results as TeamCity service messages, for the test tree.
            DovyCommand.TEST -> {
                args += listOf("--format", "teamcity")
                args += testArguments()
            }
            DovyCommand.RUN -> {
                if (target.isNotEmpty()) args += target
                if (extra.isNotEmpty()) {
                    args += "--"
                    args += extra
                }
            }
            DovyCommand.BUILD, DovyCommand.CHECK -> {
                if (target.isNotEmpty()) args += target
                args += extra
            }
        }
        return dovy(args)
    }

    /** `dovy` with [args], in this configuration's directory and environment. */
    fun dovy(args: List<String>): GeneralCommandLine =
        GeneralCommandLine(DovySettings.dovyExecutable(project))
            .withParameters(args)
            .withWorkingDirectory(effectiveWorkingDirectory())
            .withParentEnvironmentType(
                if (env.isPassParentEnvs) GeneralCommandLine.ParentEnvironmentType.CONSOLE
                else GeneralCommandLine.ParentEnvironmentType.NONE,
            )
            .withEnvironment(env.envs)
            .withCharset(Charsets.UTF_8)
            .also {
                // A Dovy-UI program's windows write their tree for the inspector.
                if (command == DovyCommand.RUN) {
                    it.withEnvironment("DOVY_UI_INSPECT", Inspector.file(project).toString())
                }
            }

    override fun getState(executor: Executor, environment: ExecutionEnvironment): RunProfileState =
        object : CommandLineState(environment) {
            init {
                addConsoleFilters(DovyFileLinkFilter(project, effectiveWorkingDirectory()))
            }

            @Throws(ExecutionException::class)
            override fun execute(executor: Executor, runner: ProgramRunner<*>): ExecutionResult {
                if (command != DovyCommand.TEST) return super.execute(executor, runner)
                val handler = startProcess()
                val properties = DovyTestConsoleProperties(this@DovyRunConfiguration, executor)
                val console = SMTestRunnerConnectionUtil.createAndAttachConsole(
                    DovyTestConsoleProperties.FRAMEWORK,
                    handler,
                    properties,
                )
                console.addMessageFilter(DovyFileLinkFilter(project, effectiveWorkingDirectory()))
                return DefaultExecutionResult(console, handler, *createActions(console, handler, executor))
            }

            @Throws(ExecutionException::class)
            override fun startProcess(): ProcessHandler {
                val handler = KillableColoredProcessHandler(commandLine())
                ProcessTerminatedListener.attach(handler)
                return handler
            }
        }

    override fun writeExternal(element: Element) {
        super.writeExternal(element)
        element.setAttribute("command", command.id)
        element.setAttribute("target", FileUtil.toSystemIndependentName(target))
        element.setAttribute("arguments", arguments)
        element.setAttribute("release", release.toString())
        element.setAttribute("workingDirectory", FileUtil.toSystemIndependentName(workingDirectory))
        env.writeExternal(element)
    }

    override fun readExternal(element: Element) {
        super.readExternal(element)
        command = DovyCommand.of(element.getAttributeValue("command"))
        target = FileUtil.toSystemDependentName(element.getAttributeValue("target") ?: "")
        arguments = element.getAttributeValue("arguments") ?: ""
        release = element.getAttributeValue("release") == "true"
        workingDirectory = FileUtil.toSystemDependentName(element.getAttributeValue("workingDirectory") ?: "")
        env = EnvironmentVariablesData.readExternal(element)
    }
}

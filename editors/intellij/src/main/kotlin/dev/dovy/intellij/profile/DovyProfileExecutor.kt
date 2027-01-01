// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

import com.intellij.execution.configurations.RunProfile
import com.intellij.execution.executors.ExecutorGroup
import com.intellij.execution.executors.RunExecutorSettings
import com.intellij.icons.AllIcons
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.IconLoader
import com.intellij.openapi.wm.ToolWindowId
import javax.swing.Icon

/** What is recorded: a word of `dovy profile`. */
enum class ProfileKind(val id: String, val title: String, val icon: Icon, val options: List<String> = emptyList()) {
    // Ten times the command's own rate: short calls show in the call tree, for well under 1% of the time.
    CPU("cpu", "Processor time", AllIcons.Actions.ProfileCPU, listOf("--hz", "999")),
    WALL("wall", "Wall time", AllIcons.Actions.Profile),
    MEMORY("memory", "Memory", AllIcons.Actions.ProfileMemory),
    LOCKS("locks", "Locks and waits", AllIcons.Actions.ProfileYellow);

    companion object {
        fun of(id: String): ProfileKind? = entries.firstOrNull { it.id == id }
    }
}

class DovyProfileSettings(val kind: ProfileKind) : RunExecutorSettings {
    override val icon: Icon get() = kind.icon
    override val actionName: String get() = kind.title
    override val startActionText: String get() = "Run with Profiling: ${kind.title}"
    override fun getStartActionText(configurationName: String): String =
        if (configurationName.isEmpty()) startActionText else "Run '$configurationName' with Profiling: ${kind.title}"

    override fun isApplicable(project: Project): Boolean = DovyProfileRunner.isDovy(project)
    override fun canRun(profile: RunProfile): Boolean = DovyProfileRunner.runs(profile)
}

/**
 * "Run with Profiling", beside Run and Debug wherever those are: the
 * toolbar, the gutter and the menu of a configuration, with one entry for
 * each [ProfileKind].
 */
class DovyProfileExecutor : ExecutorGroup<DovyProfileSettings>() {
    init {
        ProfileKind.entries.forEach { registerSettings(DovyProfileSettings(it)) }
    }

    override fun getId(): String = ID
    override fun getToolWindowId(): String = ToolWindowId.RUN
    override fun getToolWindowIcon(): Icon = AllIcons.Toolwindows.ToolWindowRun
    override fun getIcon(): Icon = AllIcons.Actions.Profile
    override fun getDisabledIcon(): Icon = IconLoader.getDisabledIcon(icon)
    override fun getDescription(): String = "Run the program and record where its time or memory goes"
    override fun getActionName(): String = "Run with Profiling"
    override fun getStartActionText(): String = "Run with Profiling"
    override fun getStartActionText(configurationName: String): String =
        if (configurationName.isEmpty()) startActionText else "Run '$configurationName' with Profiling"

    override fun isApplicable(project: Project): Boolean = DovyProfileRunner.isDovy(project)
    override fun getContextActionId(): String = "DovyProfileContext"
    override fun getHelpId(): String? = null
    override fun getRunToolbarActionText(param: String): String = "Profile: $param"
    override fun getRunToolbarChooserText(): String = "Profile"

    companion object {
        const val ID = "DovyProfile"

        /** The kind the executor [id] records, null for another's. */
        fun kindOf(id: String): ProfileKind? {
            val group = EXECUTOR_EXTENSION_NAME.extensionList.filterIsInstance<DovyProfileExecutor>().firstOrNull()
            return group?.getRegisteredSettings(id)?.kind
        }
    }
}

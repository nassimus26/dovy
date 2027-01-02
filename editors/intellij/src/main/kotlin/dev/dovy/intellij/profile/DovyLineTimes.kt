// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

import com.google.gson.JsonObject
import com.intellij.openapi.Disposable
import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.service
import com.intellij.openapi.diagnostic.logger
import com.intellij.openapi.project.DumbAwareToggleAction
import com.intellij.openapi.project.Project
import com.intellij.openapi.project.ProjectManager
import com.intellij.platform.lsp.api.LspClient
import com.intellij.platform.lsp.api.LspClientManager
import com.intellij.platform.lsp.api.LspClientManagerListener
import com.intellij.platform.lsp.api.LspServerState
import dev.dovy.intellij.DovyLspServerSupportProvider
import dev.dovy.intellij.DovySettings
import dev.dovy.intellij.debug.jsonOf
import org.eclipse.lsp4j.ExecuteCommandParams
import java.nio.file.Files
import java.nio.file.Path

/** A recording, and what is known of its program. */
class LastRecording(
    val file: Path,
    /** When the program was built, in milliseconds since 1970. */
    val built: Long? = null,
    /** Directories that the places of the recording may be relative to. */
    val bases: List<Path> = emptyList(),
) {
    fun arguments(): JsonObject =
        jsonOf("path" to file.toString(), "built" to built, "bases" to bases.map { it.toString() })

    companion object {
        fun builtAt(program: Path): Long? = runCatching { Files.getLastModifiedTime(program).toMillis() }.getOrNull()
    }
}

/**
 * The times of the last recording at the ends of the lines (chapter 20.9):
 * `dovy lsp` works them out and gives them as inlay hints. This tells it
 * which recording is the last, also when it starts again, and when to show
 * none.
 */
@Service(Service.Level.PROJECT)
class DovyLineTimes(private val project: Project) : Disposable {
    @Volatile
    private var recording: LastRecording? = null

    init {
        LspClientManager.getInstance(project).addListener(
            object : LspClientManagerListener {
                override fun serverStateChanged(lspClient: LspClient) {
                    if (recording != null && lspClient.providerClass == DovyLspServerSupportProvider::class.java) tell(lspClient)
                }
            },
            this,
            false,
        )
    }

    fun show(last: LastRecording) {
        recording = last
        tell()
    }

    /** Shows a recording that was opened, unless its lines are shown already. */
    fun opened(file: Path) {
        if (recording?.file != file) show(LastRecording(file, bases = listOfNotNull(project.basePath?.let { Path.of(it) })))
    }

    fun tell() = LspClientManager.getInstance(project).getClients(DovyLspServerSupportProvider::class.java).forEach(::tell)

    private fun tell(client: LspClient) {
        if (client.state != LspServerState.Running) return
        // A `dovy` up to 0.5.8 has no such command.
        if (ANNOTATE !in client.initializeResult?.capabilities?.executeCommandProvider?.commands.orEmpty()) return
        val params = recording?.takeIf { DovySettings.getInstance().lineTimes }
            ?.let { ExecuteCommandParams(ANNOTATE, listOf(it.arguments())) } ?: ExecuteCommandParams(CLEAR, emptyList())
        ApplicationManager.getApplication().executeOnPooledThread {
            try {
                client.sendRequestSync(60_000) { it.workspaceService.executeCommand(params) }
            } catch (e: Exception) {
                // The recording itself is shown, or says why not.
                LOG.info("the times of the lines are not shown: ${e.message}")
            }
        }
    }

    override fun dispose() {}

    companion object {
        const val ANNOTATE = "dovy.profile.annotate"
        const val CLEAR = "dovy.profile.clear"
        private val LOG = logger<DovyLineTimes>()

        fun getInstance(project: Project): DovyLineTimes = project.service()

        /** Shows or hides them in every project. */
        fun toggle(on: Boolean) {
            DovySettings.getInstance().lineTimes = on
            for (p in ProjectManager.getInstance().openProjects) if (!p.isDisposed) getInstance(p).tell()
        }
    }
}

/** Tools > Show Times of the Last Recording in Sources. */
class ShowLineTimesAction : DumbAwareToggleAction() {
    override fun getActionUpdateThread(): ActionUpdateThread = ActionUpdateThread.BGT

    override fun update(e: AnActionEvent) {
        super.update(e)
        e.presentation.isEnabledAndVisible = e.project?.let { DovyProfileRunner.isDovy(it) } == true
    }

    override fun isSelected(e: AnActionEvent): Boolean = DovySettings.getInstance().lineTimes
    override fun setSelected(e: AnActionEvent, state: Boolean) = DovyLineTimes.toggle(state)
}

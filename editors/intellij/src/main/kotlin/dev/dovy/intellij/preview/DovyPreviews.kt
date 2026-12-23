// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.preview

import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.process.CapturingProcessHandler
import com.intellij.openapi.Disposable
import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.actionSystem.CommonDataKeys
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.components.Service
import com.intellij.openapi.fileEditor.FileDocumentManager
import com.intellij.openapi.fileEditor.FileDocumentManagerListener
import com.intellij.openapi.editor.Document
import com.intellij.openapi.progress.ProgressIndicator
import com.intellij.openapi.progress.Task
import com.intellij.openapi.project.DumbAware
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.Disposer
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.openapi.wm.ToolWindow
import com.intellij.openapi.wm.ToolWindowFactory
import com.intellij.openapi.wm.ToolWindowManager
import com.intellij.ui.components.JBLabel
import com.intellij.ui.components.JBScrollPane
import com.intellij.ui.content.ContentFactory
import com.intellij.util.ui.JBUI
import dev.dovy.intellij.DovySettings
import java.awt.BorderLayout
import java.awt.FlowLayout
import java.awt.Image
import java.nio.file.Files
import java.nio.file.Path
import javax.imageio.ImageIO
import javax.swing.BoxLayout
import javax.swing.ImageIcon
import javax.swing.JPanel
import javax.swing.SwingConstants

/** One preview drawn: its name and its PNG file. */
data class PreviewImage(val name: String, val file: Path)

/**
 * Dovy-UI previews (spec 30.8): every function marked `@Preview` drawn by
 * `dovy test --previews DIR` with the reference rasterizer, shown side by
 * side in the Dovy Previews tool window and drawn again when a Dovy file
 * of the project is saved.
 */
object Previews {
    /** The command that draws the previews of the project into [dir]. */
    fun command(dovy: String, dir: Path): List<String> = listOf(dovy, "test", "--previews", dir.toString())

    /** The previews `dovy` wrote into [dir], by name. */
    fun images(dir: Path): List<PreviewImage> {
        if (!Files.isDirectory(dir)) return emptyList()
        val files = dir.toFile().listFiles() ?: return emptyList()
        return files.filter { it.isFile && it.name.endsWith(".png") }
            .map { PreviewImage(it.name.removeSuffix(".png"), it.toPath()) }
            .sortedBy { it.name }
    }

    /** The nearest folder at or above [dir] with a dovy.toml. */
    fun projectRoot(dir: Path?): Path? {
        var at = dir
        while (at != null && !Files.isRegularFile(at.resolve("dovy.toml"))) at = at.parent
        return at
    }
}

/** What the tool window shows and how it is drawn again, one per project. */
@Service(Service.Level.PROJECT)
class DovyPreviewService(private val project: Project) : Disposable {
    private val base: Path = Files.createTempDirectory("dovy-previews-")
    private var round = 0
    private var root: Path? = null
    private var running = false
    internal var panel: PreviewPanel? = null

    init {
        // Saves are told on the application's bus.
        val connection = ApplicationManager.getApplication().messageBus.connect(this)
        connection.subscribe(
            FileDocumentManagerListener.TOPIC,
            object : FileDocumentManagerListener {
                override fun beforeDocumentSaving(document: Document) {
                    val file = FileDocumentManager.getInstance().getFile(document) ?: return
                    if (file.extension == "dovy" && isShown() && root != null && file.path.startsWith(root.toString())) {
                        ApplicationManager.getApplication().invokeLater { refresh() }
                    }
                }
            },
        )
    }

    private fun isShown(): Boolean =
        ToolWindowManager.getInstance(project).getToolWindow(TOOL_WINDOW)?.isVisible == true

    /** Shows the previews of the project of [file], or of the project's base. */
    fun show(file: VirtualFile?) {
        val start = file?.parent?.toNioPath() ?: project.basePath?.let { Path.of(it) }
        root = Previews.projectRoot(start)
        ToolWindowManager.getInstance(project).getToolWindow(TOOL_WINDOW)?.show { refresh() }
    }

    /** Draws the previews again, in the background, into a folder of their own. */
    fun refresh() {
        val dir = root ?: run {
            panel?.note("Open a Dovy file of a project with a dovy.toml, then Show UI Previews.")
            return
        }
        if (running) return
        running = true
        round += 1
        val out = base.resolve(round.toString())
        panel?.note("Drawing…")
        object : Task.Backgroundable(project, "Drawing Dovy previews", false) {
            override fun run(indicator: ProgressIndicator) {
                val line = GeneralCommandLine(Previews.command(DovySettings.dovyExecutable(project), out))
                    .withWorkDirectory(dir.toFile())
                    .withCharset(Charsets.UTF_8)
                val result = CapturingProcessHandler(line).runProcess(10 * 60 * 1000)
                val images = if (result.exitCode == 0) Previews.images(out) else emptyList()
                val error = if (result.exitCode == 0) null else result.stderr.ifBlank { "dovy test --previews failed" }
                ApplicationManager.getApplication().invokeLater {
                    running = false
                    // Earlier rounds are no longer shown.
                    base.toFile().listFiles()?.filter { it.name != round.toString() }?.forEach { it.deleteRecursively() }
                    if (error != null) panel?.note(error) else panel?.show(images)
                }
            }
        }.queue()
    }

    override fun dispose() {
        base.toFile().deleteRecursively()
    }

    companion object {
        const val TOOL_WINDOW = "Dovy Previews"

        fun getInstance(project: Project): DovyPreviewService = project.getService(DovyPreviewService::class.java)
    }
}

/** The tool window's content: a note above the images, side by side. */
class PreviewPanel : JPanel(BorderLayout()) {
    private val message = JBLabel()
    private val grid = JPanel(FlowLayout(FlowLayout.LEFT, 16, 16))

    init {
        message.border = JBUI.Borders.empty(8)
        add(message, BorderLayout.NORTH)
        add(JBScrollPane(grid), BorderLayout.CENTER)
    }

    fun note(text: String) {
        message.text = "<html><pre>${text.replace("&", "&amp;").replace("<", "&lt;")}</pre></html>"
        message.isVisible = true
    }

    fun show(images: List<PreviewImage>) {
        grid.removeAll()
        for (image in images) {
            val read = ImageIO.read(image.file.toFile()) ?: continue
            // Drawn at two pixels per dp: shown at one.
            val scaled = read.getScaledInstance(read.width / 2, read.height / 2, Image.SCALE_SMOOTH)
            val cell = JPanel()
            cell.layout = BoxLayout(cell, BoxLayout.Y_AXIS)
            cell.add(JBLabel(ImageIcon(scaled)))
            cell.add(JBLabel(image.name, SwingConstants.LEFT))
            grid.add(cell)
        }
        message.isVisible = images.isEmpty()
        if (images.isEmpty()) message.text = "No previews."
        grid.revalidate()
        grid.repaint()
    }
}

class DovyPreviewToolWindowFactory : ToolWindowFactory, DumbAware {
    override fun createToolWindowContent(project: Project, toolWindow: ToolWindow) {
        val panel = PreviewPanel()
        panel.note("Show UI Previews draws the project's @Preview functions here.")
        val service = DovyPreviewService.getInstance(project)
        service.panel = panel
        val content = ContentFactory.getInstance().createContent(panel, null, false)
        Disposer.register(content) { if (service.panel === panel) service.panel = null }
        toolWindow.contentManager.addContent(content)
    }
}

/** Tools > Show UI Previews, and the editor's menu on a Dovy file. */
class ShowPreviewsAction : AnAction(), DumbAware {
    override fun getActionUpdateThread(): ActionUpdateThread = ActionUpdateThread.BGT

    override fun update(e: AnActionEvent) {
        e.presentation.isEnabledAndVisible = e.project != null
    }

    override fun actionPerformed(e: AnActionEvent) {
        val project = e.project ?: return
        DovyPreviewService.getInstance(project).show(e.getData(CommonDataKeys.VIRTUAL_FILE))
    }
}


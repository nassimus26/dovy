// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.process.CapturingProcessHandler
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.platform.lsp.api.LspClientManager
import com.intellij.platform.lsp.api.LspServerState
import com.intellij.testFramework.HeavyPlatformTestCase
import com.intellij.testFramework.PlatformTestUtil
import dev.dovy.intellij.profile.DovyLineTimes
import dev.dovy.intellij.profile.LastRecording
import org.eclipse.lsp4j.DidOpenTextDocumentParams
import org.eclipse.lsp4j.InlayHintParams
import org.eclipse.lsp4j.Position
import org.eclipse.lsp4j.Range
import org.eclipse.lsp4j.TextDocumentIdentifier
import org.eclipse.lsp4j.TextDocumentItem
import java.nio.file.Files
import java.nio.file.Path

/** The times of a real recording at the ends of the lines, through the IDE's own client of `dovy lsp`. */
class LineTimesTest : HeavyPlatformTestCase() {
    fun testTheLastRecordingIsShownAndHidden() {
        val dovy = builtDovy() ?: return
        val dir = newProject(
            "hot",
            "fun hot(n: Int): Int {\n    var x = n\n    for i in 0..<100000000 {\n        x = (x * 1103515245 + 12345 + i) % 2147483647\n    }\n" +
                "    return x\n}\n\nfun main() {\n    print(hot(3))\n}\n",
            // The client shows the server only the files of the IDE's project.
            Path.of(project.basePath!!),
        ).toRealPath()
        fun run(vararg args: String) {
            val out = CapturingProcessHandler(GeneralCommandLine(dovy.toString(), *args).withWorkingDirectory(dir)).runProcess(120_000)
            assertEquals(out.stdout + out.stderr, 0, out.exitCode)
        }
        val program = dir.resolve("hot")
        val recording = dir.resolve("hot.dovyrec")
        run("build", "-o", program.toString())
        run("profile", "cpu", "--quiet", "-o", recording.toString(), "--", program.toString())

        val settings = DovyProjectSettings.getInstance(project)
        val before = settings.dovyPath
        settings.dovyPath = dovy.toString()
        try {
            val file = LocalFileSystem.getInstance().refreshAndFindFileByNioFile(dir.resolve("src/main.dovy"))!!
            val servers = LspClientManager.getInstance(project)
            servers.ensureClientStarted(DovyLspServerSupportProvider::class.java, DovyLspServerDescriptor(project))
            fun client() = servers.getClients(DovyLspServerSupportProvider::class.java).firstOrNull { it.state == LspServerState.Running }
            PlatformTestUtil.waitWithEventsDispatching("dovy lsp does not run", { client() != null }, 60)
            // The editors of a test are not the IDE's, which tell the server of each file they open.
            val uri = client()!!.descriptor.getFileUri(file)
            val text = TextDocumentItem(uri, "dovy", 1, Files.readString(file.toNioPath()))
            client()!!.sendNotification { it.textDocumentService.didOpen(DidOpenTextDocumentParams(text)) }
            assertTrue(client()!!.descriptor.clientCapabilities.workspace.inlayHint.refreshSupport)
            fun shares(): List<Int> {
                val all = InlayHintParams(TextDocumentIdentifier(uri), Range(Position(0, 0), Position(100, 0)))
                val hints = client()!!.sendRequestSync(30_000) { it.textDocumentService.inlayHint(all) }.orEmpty()
                return hints.filter { Regex("\\d+\\.\\d% · ").containsMatchIn(it.label.left) }.map { it.position.line }
            }
            fun await(what: String, done: () -> Boolean) = PlatformTestUtil.waitWithEventsDispatching(what, done, 60)
            val times = DovyLineTimes.getInstance(project)
            times.show(LastRecording(recording, LastRecording.builtAt(program), listOf(dir)))
            await("no share at the end of the loop's line") { 3 in shares() }
            DovyLineTimes.toggle(false)
            await("the shares stay") { shares().isEmpty() }
            DovyLineTimes.toggle(true)
            await("the shares do not come back") { 3 in shares() }
        } finally {
            DovySettings.getInstance().lineTimes = true
            settings.dovyPath = before
            LspClientManager.getInstance(project).stopClients(DovyLspServerSupportProvider::class.java)
        }
    }
}

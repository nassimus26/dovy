// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.execution.Executor
import com.intellij.execution.configurations.ConfigurationTypeUtil
import com.intellij.execution.executors.DefaultRunExecutor
import com.intellij.execution.runners.ProgramRunner
import com.intellij.openapi.actionSystem.IdeActions
import com.intellij.openapi.editor.ex.EditorEx
import com.intellij.openapi.util.io.FileUtil
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.testFramework.fixtures.BasePlatformTestCase
import dev.dovy.intellij.profile.DovyProfileExecutor
import dev.dovy.intellij.profile.DovyProfileRunner
import dev.dovy.intellij.profile.DovyRecordingEditorProvider
import dev.dovy.intellij.profile.DovyRecordingFileType
import dev.dovy.intellij.run.DovyCommand
import dev.dovy.intellij.run.DovyConfigurationType
import dev.dovy.intellij.run.DovyFileLinkFilter
import dev.dovy.intellij.run.DovyRunConfiguration
import dev.dovy.intellij.run.DovyRunLineMarkerContributor
import dev.dovy.intellij.run.isMainName
import dev.dovy.intellij.run.testName
import java.io.File
import java.nio.file.Path

/** The plugin inside a headless IDE: file type, highlighting, commenting, gutter and links. */
class DovyPluginTest : BasePlatformTestCase() {
    private val source = """
        /// Adds.
        fun add(a: Int, b: Int): Int { a + b }

        fun main() {
            print("sum: ${'$'}{add(1, 2)}")
        }

        test "adds two numbers" {
            assert add(1, 2) == 3
        }
    """.trimIndent()

    fun testFileTypeAndPsi() {
        val file = myFixture.configureByText("main.dovy", source)
        assertEquals(DovyFileType, file.virtualFile.fileType)
        assertInstanceOf(file, DovyFile::class.java)
        assertEquals(source, file.text)
    }

    fun testTextMateHighlighting() {
        myFixture.configureByText("main.dovy", source)
        val iterator = (myFixture.editor as EditorEx).highlighter.createIterator(source.indexOf("fun main"))
        val scope = iterator.tokenType.toString()
        assertTrue("`fun` is coloured by the Dovy grammar, got $scope", scope.contains("source.dovy") && scope.contains("keyword"))
    }

    fun testCommentLine() {
        myFixture.configureByText("main.dovy", "fun <caret>main() {}\n")
        myFixture.performEditorAction(IdeActions.ACTION_COMMENT_LINE)
        assertEquals("//fun main() {}\n", myFixture.editor.document.text)
    }

    fun testRunGutterOnMainAndTests() {
        val file = myFixture.configureByText("main.dovy", source)
        val main = file.findElementAt(source.indexOf("main"))!!
        val test = file.findElementAt(source.indexOf("test \""))!!
        assertTrue(isMainName(main))
        assertEquals("adds two numbers", testName(test))
        assertNotNull(DovyRunLineMarkerContributor().getInfo(main))
        assertNotNull(DovyRunLineMarkerContributor().getInfo(test))
        assertNull(DovyRunLineMarkerContributor().getInfo(file.findElementAt(source.indexOf("add("))!!))
    }

    fun testErrorLinks() {
        val file = myFixture.configureByText("main.dovy", source)
        val dir = Path.of(file.virtualFile.parent.path)
        val line = " --> main.dovy:5:11\n"
        val result = DovyFileLinkFilter(project, dir).applyFilter(line, line.length)
        // The light fixture's files live in memory, not on disk, so only the pattern is checked here.
        val m = DovyFileLinkFilter.PATTERN.find(line)!!
        assertEquals("main.dovy", m.groupValues[1])
        assertEquals("5", m.groupValues[2])
        assertEquals("11", m.groupValues[3])
        assertTrue(result == null || result.resultItems.isNotEmpty())
    }

    fun testRunWithProfilingIsOfferedForProgramsAndTests() {
        myFixture.configureByText("main.dovy", source)
        val group = Executor.EXECUTOR_EXTENSION_NAME.extensionList.filterIsInstance<DovyProfileExecutor>().single()
        assertEquals("Run with Profiling", group.actionName)
        assertTrue(group.isApplicable(project))
        val children = group.childExecutors()
        assertEquals(listOf("Processor time", "Wall time", "Memory", "Locks and waits"), children.map { it.actionName })
        val factory = ConfigurationTypeUtil.findConfigurationType(DovyConfigurationType::class.java).factory
        val configuration = DovyRunConfiguration(project, factory, "shop")
        for (child in children) {
            for (command in DovyCommand.entries) {
                configuration.command = command
                val runner = ProgramRunner.getRunner(child.id, configuration)
                assertEquals("$command", command == DovyCommand.RUN || command == DovyCommand.TEST, runner is DovyProfileRunner)
            }
        }
        // Run and Debug keep their runners.
        configuration.command = DovyCommand.RUN
        assertFalse(ProgramRunner.getRunner(DefaultRunExecutor.EXECUTOR_ID, configuration) is DovyProfileRunner)
    }

    fun testRecordingsHaveAnEditorOfTheirOwn() {
        val dir = FileUtil.createTempDirectory("dovy-recording", null)
        val file = File(dir, "a.dovyrec").apply { writeText("dovyrec 1 99\n") }
        val found = LocalFileSystem.getInstance().refreshAndFindFileByIoFile(file)!!
        assertEquals(DovyRecordingFileType, found.fileType)
        assertTrue(DovyRecordingEditorProvider().accept(project, found))
    }
}

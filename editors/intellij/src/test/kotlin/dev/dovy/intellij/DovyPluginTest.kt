// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.execution.Executor
import com.intellij.execution.configurations.ConfigurationTypeUtil
import com.intellij.execution.executors.DefaultDebugExecutor
import com.intellij.execution.executors.DefaultRunExecutor
import com.intellij.execution.runners.ProgramRunner
import com.intellij.openapi.actionSystem.IdeActions
import com.intellij.openapi.Disposable
import com.intellij.openapi.application.runReadActionBlocking
import com.intellij.openapi.editor.DefaultLanguageHighlighterColors
import com.intellij.openapi.editor.colors.EditorColorsManager
import com.intellij.openapi.editor.ex.EditorEx
import com.intellij.openapi.util.Disposer
import com.intellij.openapi.util.SystemInfo
import com.intellij.openapi.util.io.FileUtil
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.platform.lsp.api.customization.LspDocumentHighlightsSupport
import com.intellij.platform.lsp.api.customization.LspFormattingSupport
import com.intellij.platform.lsp.api.customization.LspRenameSupport
import com.intellij.platform.lsp.api.customization.LspSemanticTokensSupport
import com.intellij.testFramework.PlatformTestUtil
import com.intellij.testFramework.fixtures.BasePlatformTestCase
import com.intellij.xdebugger.XDebuggerManager
import com.intellij.xdebugger.breakpoints.XBreakpointType
import dev.dovy.intellij.debug.DovyDebugRunner
import dev.dovy.intellij.debug.DovyFailureBreakpointType
import dev.dovy.intellij.debug.launchOf
import dev.dovy.intellij.debug.str
import dev.dovy.intellij.profile.DovyProfileExecutor
import dev.dovy.intellij.profile.DovyProfileRunner
import dev.dovy.intellij.profile.DovyRecordingEditorProvider
import dev.dovy.intellij.profile.DovyRecordingFileType
import dev.dovy.intellij.project.DovyDependencies
import dev.dovy.intellij.project.DovyDependency
import dev.dovy.intellij.run.DovyCommand
import dev.dovy.intellij.run.DovyConfigurationType
import dev.dovy.intellij.run.DovyFileLinkFilter
import dev.dovy.intellij.run.DovyRunConfiguration
import dev.dovy.intellij.run.DovyRunLineMarkerContributor
import dev.dovy.intellij.run.isMainName
import dev.dovy.intellij.run.testName
import java.awt.Color
import java.io.File
import java.nio.file.Files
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

    /** The colours that are really drawn, in the light and the dark schemes. */
    fun testEachKindOfWordHasItsColour() {
        myFixture.configureByText("main.dovy", source)
        val highlighter = (myFixture.editor as EditorEx).highlighter
        for (name in listOf("Default", "Darcula")) {
            val scheme = EditorColorsManager.getInstance().getScheme(name)!!
            highlighter.setColorScheme(scheme)
            fun colour(text: String): Color? =
                highlighter.createIterator(source.indexOf(text)).textAttributes.foregroundColor
            val seen = mapOf(
                "keyword" to colour("fun main"),
                "string" to colour("sum: "),
                "comment" to colour("/// Adds"),
                "number" to colour("3"),
                "type" to colour("Int"),
            )
            assertEquals(scheme.getAttributes(DefaultLanguageHighlighterColors.KEYWORD).foregroundColor, seen["keyword"])
            assertEquals(scheme.getAttributes(DefaultLanguageHighlighterColors.STRING).foregroundColor, seen["string"])
            assertEquals(scheme.getAttributes(DovyColours.TYPE).foregroundColor, seen["type"])
            for ((kind, colour) in seen) {
                assertTrue("a $kind looks like plain text in $name: $seen", colour != null && colour != scheme.defaultForeground)
            }
            assertEquals("two kinds share a colour in $name: $seen", seen.size, seen.values.toSet().size)
        }
    }

    fun testEveryReservedWordHasAKeywordsColour() {
        val plain = mutableListOf<String>()
        for (word in DovyGrammar.KEYWORDS) {
            for (line in listOf("x $word y", "x $word (y)", "x $word(y)", "x $word: y", "x $word")) {
                myFixture.configureByText("main.dovy", line)
                val highlighter = (myFixture.editor as EditorEx).highlighter
                // The key, not the colour: some schemes draw operators like keywords, others like plain text.
                val it = highlighter.createIterator(2)
                if (it.textAttributesKeys.lastOrNull() != DefaultLanguageHighlighterColors.KEYWORD) {
                    plain += "`$line`: ${it.tokenType} ${it.textAttributesKeys.map { key -> key.externalName }}"
                }
            }
        }
        assertTrue("${plain.size} without a keyword's colour:\n" + plain.joinToString("\n"), plain.isEmpty())
    }

    fun testTheServerIsAskedForItsColours() {
        val file = myFixture.configureByText("main.dovy", source)
        val tokens = DovyLspServerDescriptor(project).lspCustomization.semanticTokensCustomizer as LspSemanticTokensSupport
        assertTrue(tokens.shouldAskServerForSemanticTokens(file))
        assertEquals(DovyColours.TYPE, tokens.getTextAttributesKey("struct", emptyList()))
        assertEquals(DefaultLanguageHighlighterColors.KEYWORD, tokens.getTextAttributesKey("keyword", emptyList()))
    }

    /** What the platform leaves to files without a language, unless told otherwise. */
    fun testTheServerRenamesFormatsAndMarksTheUses() {
        val file = myFixture.configureByText("main.dovy", source)
        val asked = DovyLspServerDescriptor(project).lspCustomization
        assertTrue((asked.renameCustomizer as LspRenameSupport).shouldRunRename(file))
        assertTrue((asked.documentHighlightsCustomizer as LspDocumentHighlightsSupport).shouldAskServerForDocumentHighlights(file))
        assertTrue((asked.formattingCustomizer as LspFormattingSupport).shouldFormatThisFileExclusivelyByServer(file.virtualFile, false, false))
    }

    /** The IDE asks for the libraries under a read action, where waiting for a program freezes it. */
    fun testDependenciesAreReadInTheBackground() {
        if (SystemInfo.isWindows) return
        val dir = FileUtil.createTempDirectory("dovy", "libraries").toPath()
        Files.writeString(dir.resolve("dovy.lock"), "")
        val dovy = dir.resolve("dovy")
        // It answers only once the first question has been answered without it.
        Files.writeString(dovy, "#!/bin/sh\nwhile [ ! -f '$dir/asked' ]; do sleep 0.05; done\necho '[{\"name\": \"shapes\", \"version\": \"1.2.0\", \"root\": \"$dir\"}]'\n")
        dovy.toFile().setExecutable(true)
        val settings = DovyProjectSettings.getInstance(project)
        val before = settings.dovyPath
        settings.dovyPath = dovy.toString()
        try {
            val first = runReadActionBlocking { DovyDependencies.of(dir, project) }
            assertEquals(emptyList<DovyDependency>(), first)
            Files.writeString(dir.resolve("asked"), "")
            PlatformTestUtil.waitWithEventsDispatching("the dependencies are not read", {
                runReadActionBlocking { DovyDependencies.of(dir, project) }.map { it.name } == listOf("shapes")
            }, 20)
        } finally {
            settings.dovyPath = before
        }
    }

    fun testARecordingsViewIsReleasedWithItsEditor() {
        val file = FileUtil.createTempFile("kept", ".dovyrec")
        val editor = DovyRecordingEditorProvider().createEditor(project, LocalFileSystem.getInstance().refreshAndFindFileByIoFile(file)!!)
        var released = false
        Disposer.register(editor.component as Disposable) { released = true }
        Disposer.dispose(editor)
        assertTrue("what the view registered is still held", released)
    }

    fun testCommentLine() {
        myFixture.configureByText("main.dovy", "fun <caret>main() {}\n")
        myFixture.performEditorAction(IdeActions.ACTION_COMMENT_LINE)
        assertEquals("//fun main() {}\n", myFixture.editor.document.text)
    }

    /** [keys] typed where `|` is: what the text is then, with `|` at the caret. */
    private fun typed(before: String, keys: String): String {
        myFixture.configureByText("main.dovy", before.replace("|", "<caret>"))
        for (k in keys) if (k == '\b') myFixture.performEditorAction(IdeActions.ACTION_EDITOR_BACKSPACE) else myFixture.type(k)
        val at = myFixture.editor.caretModel.offset
        return myFixture.editor.document.text.let { it.substring(0, at) + "|" + it.substring(at) }
    }

    fun testBracketsAndQuotesAreClosed() {
        assertEquals("print(|)", typed("print|", "("))
        assertEquals("print(halve(4))|", typed("|", "print(halve(4))"))
        assertEquals("print(f(1)|)", typed("print(f(1|)", ")"))
        assertEquals("print(\"a\")|", typed("print|", "(\"a\")"))
        assertEquals("let t = \"\"\"|", typed("let t = |", "\"\"\""))
        assertEquals("let c = 'a'|", typed("let c = |", "'a'"))
        assertEquals("let xs = [1, 2]|", typed("let xs = |", "[1, 2]"))
        // In front of a word, in a comment and in a string, nothing is added.
        assertEquals("(|sum", typed("|sum", "("))
        assertEquals("// it's (|", typed("// it|", "'s ("))
        assertEquals("let t = \"it's (|\"", typed("let t = \"it|\"", "'s ("))
        assertEquals("let t = \"a ${'$'}{b}|\"", typed("let t = \"a |\"", "${'$'}{b}"))
        // One that the line has already is not added again.
        assertEquals("f(|)", typed("f|)", "("))
    }

    fun testBackspaceRemovesBothOfAPair() {
        assertEquals("print|", typed("print|", "(\b"))
        assertEquals("let t = |", typed("let t = |", "\"\b"))
        assertEquals("f|a)", typed("f(|a)", "\b"))
    }

    fun testEnterKeepsTheShape() {
        assertEquals("fun f() {\n    |\n}", typed("fun f() |", "{\n"))
        assertEquals("    f(\n        |\n    )", typed("    f|", "(\n"))
        assertEquals("fun f() {\n    |let a = 1\n}", typed("fun f() {| let a = 1\n}", "\n"))
        assertEquals("    let a = 1\n    |", typed("    let a = 1|", "\n"))
        assertEquals("    /// One.\n    /// |\n    fun f() {}", typed("    /// One.|\n    fun f() {}", "\n"))
        assertEquals("let t = \"{\"\n|", typed("let t = \"{\"|", "\n"))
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

    fun testDebugIsOfferedForProgramsAndTests() {
        val factory = ConfigurationTypeUtil.findConfigurationType(DovyConfigurationType::class.java).factory
        val configuration = DovyRunConfiguration(project, factory, "shop")
        for (command in DovyCommand.entries) {
            configuration.command = command
            val runner = ProgramRunner.getRunner(DefaultDebugExecutor.EXECUTOR_ID, configuration)
            assertEquals("$command", command == DovyCommand.RUN || command == DovyCommand.TEST, runner is DovyDebugRunner)
        }
    }

    /** The name of a test has spaces: it is one filter to run it, and one name to debug it. */
    fun testATestIsAskedForByItsWholeName() {
        val factory = ConfigurationTypeUtil.findConfigurationType(DovyConfigurationType::class.java).factory
        val configuration = DovyRunConfiguration(project, factory, "shop")
        configuration.command = DovyCommand.TEST
        configuration.workingDirectory = FileUtil.getTempDirectory()
        fun test(arguments: String): String? {
            configuration.arguments = arguments
            return launchOf(configuration).str("test")
        }
        assertEquals("adds two numbers", test("adds two numbers"))
        assertEquals(listOf("test", "--format", "teamcity", "adds two numbers"), configuration.commandLine().parametersList.parameters)
        assertEquals("adds two numbers", test("\"adds two numbers\""))
        assertEquals("", test(""))
        assertEquals("", test("--tag slow"))
        assertEquals(listOf("test", "--format", "teamcity", "--tag", "slow"), configuration.commandLine().parametersList.parameters)
        // A program has arguments, and no test.
        configuration.command = DovyCommand.RUN
        configuration.arguments = "a b"
        val launch = launchOf(configuration)
        assertNull(launch.str("test"))
        assertEquals(2, launch.getAsJsonArray("args").size())
    }

    /** "Any failure" is there, and on, before anyone opens the Breakpoints window. */
    fun testTheDebuggerStopsAtFailuresUntilToldNotTo() {
        val breakpoints = XDebuggerManager.getInstance(project).breakpointManager
        val any = breakpoints.getDefaultBreakpoints(
            XBreakpointType.EXTENSION_POINT_NAME.findExtensionOrFail(DovyFailureBreakpointType::class.java),
        ).single()
        assertTrue(any.isEnabled)
    }

    fun testRecordingsHaveAnEditorOfTheirOwn() {
        val dir = FileUtil.createTempDirectory("dovy-recording", null)
        val file = File(dir, "a.dovyrec").apply { writeText("dovyrec 1 99\n") }
        val found = LocalFileSystem.getInstance().refreshAndFindFileByIoFile(file)!!
        assertEquals(DovyRecordingFileType, found.fileType)
        assertTrue(DovyRecordingEditorProvider().accept(project, found))
    }
}

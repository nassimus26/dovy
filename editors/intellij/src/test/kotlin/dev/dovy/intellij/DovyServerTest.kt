// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.codeInsight.completion.CompletionType
import com.intellij.codeInsight.daemon.impl.HighlightInfo
import com.intellij.codeInsight.lookup.LookupManager
import com.intellij.codeInsight.template.impl.TemplateManagerImpl
import com.intellij.lang.annotation.HighlightSeverity
import com.intellij.openapi.actionSystem.IdeActions
import com.intellij.openapi.util.io.FileUtil
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.openapi.vfs.newvfs.impl.VfsRootAccess
import com.intellij.platform.lsp.api.LspClientManager
import com.intellij.platform.lsp.api.LspServerState
import com.intellij.testFramework.PlatformTestUtil
import com.intellij.testFramework.PsiTestUtil
import com.intellij.testFramework.fixtures.BasePlatformTestCase
import com.intellij.testFramework.fixtures.impl.CodeInsightTestFixtureImpl
import java.io.File

/**
 * Editing with the real `dovy lsp`: each thing is done through the action or
 * the key a person uses, and what counts is the text after it.
 */
class DovyServerTest : BasePlatformTestCase() {
    private val dovy = System.getProperty("dovy.binary")?.let(::File)?.takeIf { it.canExecute() }

    private val source = """
        import dovy.math.{PI}

        /// Adds two numbers.
        fun add(first: Int, second: Int): Int = first + second

        fun main() {
            print(PI)
            print(add(1, 2))
            print(add(3, 4))
        }
    """.trimIndent() + "\n"

    /** Opens a program on the disk, as the server reads it, and waits for the server. */
    private fun open(text: String): Boolean {
        val binary = dovy ?: return false
        before = DovySettings.getInstance().dovyPath
        DovySettings.getInstance().dovyPath = binary.path
        val dir = FileUtil.createTempDirectory("dovy", "edited").canonicalFile
        VfsRootAccess.allowRootAccess(testRootDisposable, dir.path)
        File(dir, "dovy.toml").writeText("[package]\nname = \"edited\"\nversion = \"0.1.0\"\n")
        val main = File(dir, "src/main.dovy").apply { parentFile.mkdirs(); writeText(text.replace("|", "")) }
        // A server starts for the files of the project only.
        val root = LocalFileSystem.getInstance().refreshAndFindFileByIoFile(dir)!!
        PsiTestUtil.addContentRoot(module, root)
        content = root
        myFixture.openFileInEditor(LocalFileSystem.getInstance().refreshAndFindFileByIoFile(main)!!)
        myFixture.editor.caretModel.moveToOffset(text.indexOf('|').coerceAtLeast(0))
        LspClientManager.getInstance(project).startClientsIfNeeded(DovyLspServerSupportProvider::class.java)
        until("the server runs") {
            LspClientManager.getInstance(project).getClients(DovyLspServerSupportProvider::class.java).any { it.state == LspServerState.Running }
        }
        highlights()
        return true
    }

    private var content: VirtualFile? = null
    private var before: String? = null

    override fun tearDown() {
        try {
            content?.let { PsiTestUtil.removeContentEntry(module, it) }
            LspClientManager.getInstance(project).stopClients(DovyLspServerSupportProvider::class.java)
        } finally {
            before?.let { DovySettings.getInstance().dovyPath = it }
            super.tearDown()
        }
    }

    private fun until(what: String, done: () -> Boolean) {
        val end = System.currentTimeMillis() + 30_000
        while (!done()) {
            assertTrue("waited for: $what; the text is\n${myFixture.editor.document.text}", System.currentTimeMillis() < end)
            PlatformTestUtil.dispatchAllInvocationEventsInIdeEventQueue()
            Thread.sleep(20)
        }
    }

    /** What is highlighted now; the server's answers may arrive meanwhile. */
    private fun highlights(): List<HighlightInfo> =
        CodeInsightTestFixtureImpl.instantiateAndRun(myFixture.file, myFixture.editor, IntArray(0), true)

    private val text get() = myFixture.editor.document.text

    fun testRenameReachesEveryUse() {
        if (!open(source.replace("print(add(1", "print(a|dd(1"))) return
        TemplateManagerImpl.setTemplateTesting(testRootDisposable)
        myFixture.performEditorAction(IdeActions.ACTION_RENAME)
        until("the name can be typed") { TemplateManagerImpl.getTemplateState(myFixture.editor) != null }
        myFixture.type("plus\n")
        until("all are renamed") { text == source.replace("add", "plus") }
    }

    fun testFormatting() {
        if (!open(source.replace("print(add(1, 2))", "print( add(1,2) )"))) return
        myFixture.performEditorAction(IdeActions.ACTION_EDITOR_REFORMAT)
        until("the file is formatted") { text == source }
    }

    fun testFormattingASelection() {
        val messy = source.replace("print(add(1, 2))", "print( add(1,2) )").replace("print(add(3, 4))", "print( add(3,4) )")
        if (!open(messy)) return
        val at = messy.indexOf("    print( add(3")
        myFixture.editor.selectionModel.setSelection(at, messy.indexOf('\n', at))
        myFixture.performEditorAction(IdeActions.ACTION_EDITOR_REFORMAT)
        until("the line is formatted") { "print(add(3, 4))" in text }
        assertTrue(text, "print( add(1,2) )" in text)
    }

    fun testWhatIsAtHandComesFirst() {
        if (!open(source.replace("    print(add(3, 4))\n", "    print(add(3, 4))\n    let sum = ad|\n"))) return
        myFixture.complete(CompletionType.BASIC)
        until("the list") { LookupManager.getActiveLookup(myFixture.editor) != null }
        val names = myFixture.lookupElementStrings!!
        assertTrue(names.toString(), names.first().startsWith("add("))
    }

    fun testChoosingANameAddsItsImport() {
        if (!open(source.replace("    print(PI)\n", "    print(PI)\n    print(BigIn|)\n"))) return
        myFixture.complete(CompletionType.BASIC)
        val lookup = LookupManager.getActiveLookup(myFixture.editor)
        if (lookup != null) {
            val item = myFixture.lookupElements!!.first { it.lookupString == "BigInt" }
            assertTrue("it stays while it is typed", item.isWorthShowingInAutoPopup)
            lookup.currentItem = item
            myFixture.finishLookup('\n')
        }
        until("the import") { "dovy.math.BigInt" in text || "{BigInt, PI}" in text || "{PI, BigInt}" in text }
    }

    fun testOrganisingImports() {
        if (!open("import dovy.math.{PI, E}\nimport dovy.fs\n\nfun main() {\n    print(E + PI)\n}\n")) return
        myFixture.performEditorAction("OptimizeImports")
        until("the imports are in order") { text.startsWith("import dovy.math.{E, PI}\n\n") }
    }

    fun testProblemsAndTheirFixes() {
        if (!open("enum Mood {\n    Calm\n    Angry\n}\n\nfun said(m: Mood): String = match |m {\n    Mood.Calm -> \"calm\"\n}\n\nfun main() {\n    print(said(Mood.Calm))\n}\n")) return
        until("the error") { highlights().any { it.description?.contains("does not handle every case") == true } }
        myFixture.launchAction(myFixture.findSingleIntention("Add the missing arms"))
        until("the arm") { "    Mood.Angry ->" in text }
        until("no error") { highlights().none { it.severity == HighlightSeverity.ERROR } }
    }

    fun testGoingToTheDeclarationAndFolding() {
        if (!open(source.replace("print(add(1", "print(a|dd(1"))) return
        myFixture.performEditorAction(IdeActions.ACTION_GOTO_DECLARATION)
        until("the caret is on the declaration") { text.startsWith("add(first", myFixture.editor.caretModel.offset) }
        until("main folds") {
            highlights()
            myFixture.editor.foldingModel.allFoldRegions.any { text.substring(it.startOffset, it.endOffset).contains("print(add(3, 4))") }
        }
    }
}

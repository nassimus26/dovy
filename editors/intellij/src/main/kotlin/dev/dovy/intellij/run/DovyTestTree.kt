// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.run

import com.intellij.execution.Executor
import com.intellij.execution.Location
import com.intellij.execution.PsiLocation
import com.intellij.execution.configurations.RunConfiguration
import com.intellij.execution.testframework.sm.runner.SMTRunnerConsoleProperties
import com.intellij.execution.testframework.sm.runner.SMTestLocator
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.psi.PsiDocumentManager
import com.intellij.psi.PsiManager
import com.intellij.psi.search.GlobalSearchScope

/**
 * The test tree of a `dovy test` run. `dovy test --format teamcity` prints
 * TeamCity service messages in the id-based form: a node per file under the
 * run, a node per test under its file, each as the test ends.
 */
class DovyTestConsoleProperties(configuration: RunConfiguration, executor: Executor) :
    SMTRunnerConsoleProperties(configuration, FRAMEWORK, executor) {
    init {
        isIdBasedTestTree = true
    }

    override fun getTestLocator(): SMTestLocator = DovyTestLocator

    companion object {
        const val FRAMEWORK = "Dovy"
    }
}

/** Finds the file and line of a `dovy://FILE[:LINE]` location hint. */
object DovyTestLocator : SMTestLocator {
    override fun getLocation(
        protocol: String,
        path: String,
        project: Project,
        scope: GlobalSearchScope,
    ): List<Location<*>> {
        if (protocol != "dovy") return emptyList()
        val (file, line) = split(path)
        val vf = LocalFileSystem.getInstance().findFileByPath(file) ?: return emptyList()
        val psi = PsiManager.getInstance(project).findFile(vf) ?: return emptyList()
        if (line == null) return listOf(PsiLocation(psi))
        val document = PsiDocumentManager.getInstance(project).getDocument(psi) ?: return listOf(PsiLocation(psi))
        if (line < 1 || line > document.lineCount) return listOf(PsiLocation(psi))
        val start = document.getLineStartOffset(line - 1)
        val end = document.getLineEndOffset(line - 1)
        val text = document.charsSequence
        var offset = start
        while (offset < end && text[offset].isWhitespace()) offset++
        val element = psi.findElementAt(offset) ?: psi
        return listOf(PsiLocation(element))
    }

    /** `FILE:LINE` into the file and the line; a path with no line is a file. */
    fun split(path: String): Pair<String, Int?> {
        val colon = path.lastIndexOf(':')
        if (colon > 0) {
            val line = path.substring(colon + 1).toIntOrNull()
            if (line != null) return path.substring(0, colon) to line
        }
        return path to null
    }
}

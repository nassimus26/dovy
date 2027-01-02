// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.run

import com.intellij.execution.actions.ConfigurationContext
import com.intellij.execution.actions.LazyRunConfigurationProducer
import com.intellij.execution.configurations.ConfigurationFactory
import com.intellij.execution.configurations.ConfigurationTypeUtil
import com.intellij.execution.lineMarker.ExecutorAction
import com.intellij.execution.lineMarker.RunLineMarkerContributor
import com.intellij.icons.AllIcons
import com.intellij.openapi.util.Ref
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiWhiteSpace
import com.intellij.psi.util.PsiTreeUtil
import com.intellij.util.execution.ParametersListUtil
import dev.dovy.intellij.DovyTokens
import dev.dovy.intellij.isDovy

/** The directory holding the `dovy.toml` of the project [file] is in, if any. */
fun projectRoot(file: VirtualFile): VirtualFile? {
    var dir: VirtualFile? = if (file.isDirectory) file else file.parent
    while (dir != null) {
        if (dir.findChild("dovy.toml") != null) return dir
        dir = dir.parent
    }
    return null
}

private fun PsiElement.nextToken(): PsiElement? {
    var e = PsiTreeUtil.nextLeaf(this)
    while (e is PsiWhiteSpace) e = PsiTreeUtil.nextLeaf(e)
    return e
}

private fun PsiElement.prevToken(): PsiElement? {
    var e = PsiTreeUtil.prevLeaf(this)
    while (e is PsiWhiteSpace) e = PsiTreeUtil.prevLeaf(e)
    return e
}

private fun PsiElement.isIdentifier(text: String) = node.elementType == DovyTokens.IDENTIFIER && this.text == text

private fun PsiElement.isKeyword(text: String) = node.elementType == DovyTokens.KEYWORD && this.text == text

/** `main` in `fun main(`. */
fun isMainName(e: PsiElement): Boolean =
    e.isIdentifier("main") && e.prevToken()?.isKeyword("fun") == true && e.nextToken()?.text == "("

/** The name of the test that `test "name"` at [e] declares, or null. */
fun testName(e: PsiElement): String? {
    if (!e.isIdentifier("test")) return null
    val next = e.nextToken() ?: return null
    if (next.node.elementType != DovyTokens.STRING) return null
    // `test` starts its line, or follows an annotation or a modifier.
    val before = PsiTreeUtil.prevLeaf(e)
    if (before != null && !(before is PsiWhiteSpace && before.textContains('\n'))) {
        val prev = e.prevToken()
        if (prev != null && prev.node.elementType != DovyTokens.ANNOTATION && prev.text != ")") return null
    }
    return next.text.removePrefix("\"").removeSuffix("\"")
}

class DovyRunLineMarkerContributor : RunLineMarkerContributor() {
    override fun getInfo(element: PsiElement): Info? {
        if (element.firstChild != null) return null
        return when {
            isMainName(element) -> Info(AllIcons.RunConfigurations.TestState.Run, ExecutorAction.getActions(0)) { "Run main" }
            testName(element) != null -> Info(AllIcons.RunConfigurations.TestState.Run, ExecutorAction.getActions(0)) {
                "Run test ${testName(element)}"
            }
            else -> null
        }
    }
}

/**
 * Run configurations from context: `test "name"` runs that test; a file
 * under a project's `tests/` runs the project's tests; any other file of a
 * project, or the project's directory, runs the project; a file outside any
 * project runs as a script.
 */
class DovyRunConfigurationProducer : LazyRunConfigurationProducer<DovyRunConfiguration>() {
    override fun getConfigurationFactory(): ConfigurationFactory =
        ConfigurationTypeUtil.findConfigurationType(DovyConfigurationType::class.java).factory

    private data class Plan(val command: DovyCommand, val target: String, val arguments: String, val workDir: String, val name: String)

    private fun plan(context: ConfigurationContext): Plan? {
        val location = context.location ?: return null
        val element = location.psiElement
        val file = location.virtualFile ?: element.containingFile?.virtualFile ?: return null
        if (!file.isDirectory && !file.isDovy()) return null
        val root = projectRoot(file)
        if (file.isDirectory) {
            root ?: return null
            return Plan(DovyCommand.RUN, root.path, "", root.path, "Run ${root.name}")
        }
        val test = if (element.firstChild == null) testName(element) else null
        if (test != null) {
            val dir = root?.path ?: file.parent.path
            // Quoted, since the arguments are split at their spaces.
            return Plan(DovyCommand.TEST, "", ParametersListUtil.join(test), dir, "Test $test")
        }
        if (root != null) {
            val inTests = generateSequence(file.parent) { it.parent }.takeWhile { it != root }.any { it.name == "tests" }
            return if (inTests) {
                Plan(DovyCommand.TEST, "", "", root.path, "Test ${root.name}")
            } else {
                Plan(DovyCommand.RUN, root.path, "", root.path, "Run ${root.name}")
            }
        }
        return Plan(DovyCommand.RUN, file.path, "", file.parent.path, "Run ${file.name}")
    }

    override fun setupConfigurationFromContext(
        configuration: DovyRunConfiguration,
        context: ConfigurationContext,
        sourceElement: Ref<PsiElement>,
    ): Boolean {
        val p = plan(context) ?: return false
        configuration.command = p.command
        configuration.target = p.target
        configuration.arguments = p.arguments
        configuration.workingDirectory = p.workDir
        configuration.name = p.name
        return true
    }

    override fun isConfigurationFromContext(configuration: DovyRunConfiguration, context: ConfigurationContext): Boolean {
        val p = plan(context) ?: return false
        return configuration.command == p.command && configuration.target == p.target &&
            configuration.arguments == p.arguments && configuration.workingDirectory == p.workDir
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.project

import com.google.gson.JsonParser
import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.util.ExecUtil
import com.intellij.navigation.ItemPresentation
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.ModalityState
import com.intellij.openapi.application.runWriteAction
import com.intellij.openapi.project.Project
import com.intellij.openapi.roots.AdditionalLibraryRootsListener
import com.intellij.openapi.roots.AdditionalLibraryRootsProvider
import com.intellij.openapi.roots.SyntheticLibrary
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VirtualFile
import dev.dovy.intellij.DovyIcons
import dev.dovy.intellij.DovySettings
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.ConcurrentHashMap
import javax.swing.Icon

/** A dependency of the project, as `dovy tree --json` lists it. */
data class DovyDependency(val name: String, val version: String?, val root: String)

/**
 * The project's Dovy dependencies under External Libraries, so their
 * sources open, search and navigate like the project's own. The list comes
 * from `dovy tree --json --offline`, read in the background, and is read
 * again when `dovy.lock` changes.
 */
class DovyLibraries : AdditionalLibraryRootsProvider() {
    override fun getAdditionalProjectLibraries(project: Project): Collection<SyntheticLibrary> {
        val base = project.basePath ?: return emptyList()
        return DovyDependencies.of(Path.of(base), project).mapNotNull { dep ->
            LocalFileSystem.getInstance().findFileByPath(dep.root)?.let { DovyLibrary(dep, it) }
        }
    }

    override fun getRootsToWatch(project: Project): Collection<VirtualFile> {
        val base = project.basePath ?: return emptyList()
        return listOfNotNull(LocalFileSystem.getInstance().findFileByPath("$base/dovy.lock"))
    }
}

class DovyLibrary(private val dependency: DovyDependency, private val root: VirtualFile) :
    SyntheticLibrary(), ItemPresentation {
    override fun getSourceRoots(): Collection<VirtualFile> = listOf(root)
    override fun equals(other: Any?): Boolean = other is DovyLibrary && other.root == root
    override fun hashCode(): Int = root.hashCode()
    override fun getPresentableText(): String =
        dependency.version?.let { "${dependency.name} $it" } ?: dependency.name
    override fun getIcon(unused: Boolean): Icon = DovyIcons.FILE
}

object DovyDependencies {
    private class Entry(val stamp: Long, val deps: List<DovyDependency>)

    private val cache = ConcurrentHashMap<Path, Entry>()

    /** The lists being read. */
    private val reading = ConcurrentHashMap.newKeySet<Path>()

    /**
     * The dependencies of the project at [base] as last read; none when it
     * has no `dovy.lock`. The IDE asks under a read action, where no program
     * may be waited for: a list that is not read yet, or is older than the
     * lock file, is read in the background, then the IDE is told.
     */
    fun of(base: Path, project: Project): List<DovyDependency> {
        val lock = base.resolve("dovy.lock")
        if (!Files.isRegularFile(lock)) return emptyList()
        val stamp = Files.getLastModifiedTime(lock).toMillis()
        cache[base]?.let { if (it.stamp == stamp) return it.deps }
        val last = cache[base]?.deps.orEmpty()
        if (reading.add(base)) {
            ApplicationManager.getApplication().executeOnPooledThread {
                try {
                    if (project.isDisposed) return@executeOnPooledThread
                    val deps = read(base, project)
                    cache[base] = Entry(stamp, deps)
                    if (deps != last) changed(project, roots(last), roots(deps))
                } finally {
                    reading.remove(base)
                }
            }
        }
        return last
    }

    private fun roots(deps: List<DovyDependency>): List<VirtualFile> =
        deps.mapNotNull { LocalFileSystem.getInstance().refreshAndFindFileByPath(it.root) }

    private fun changed(project: Project, before: List<VirtualFile>, after: List<VirtualFile>) {
        ApplicationManager.getApplication().invokeLater({
            runWriteAction {
                AdditionalLibraryRootsListener.fireAdditionalLibraryChanged(project, "Dovy", before, after, "Dovy dependencies")
            }
        }, ModalityState.nonModal(), project.disposed)
    }

    private fun read(base: Path, project: Project): List<DovyDependency> = try {
        val command = GeneralCommandLine(DovySettings.dovyExecutable(project), "--offline", "tree", "--json")
            .withWorkingDirectory(base)
            .withCharset(Charsets.UTF_8)
        val out = ExecUtil.execAndGetOutput(command, 20_000)
        if (out.exitCode != 0) emptyList() else parse(out.stdout)
    } catch (e: Exception) {
        emptyList()
    }

    /** The objects `dovy tree --json` prints. */
    fun parse(json: String): List<DovyDependency> =
        JsonParser.parseString(json).asJsonArray.map {
            val o = it.asJsonObject
            DovyDependency(
                o.get("name").asString,
                o.get("version")?.takeUnless { v -> v.isJsonNull }?.asString,
                o.get("root").asString,
            )
        }
}

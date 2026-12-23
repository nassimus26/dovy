// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.toolchain

import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.configurations.PathEnvironmentVariableUtil
import com.intellij.execution.process.CapturingProcessHandler
import com.intellij.notification.NotificationAction
import com.intellij.notification.NotificationGroupManager
import com.intellij.notification.NotificationType
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.options.ShowSettingsUtil
import com.intellij.openapi.progress.ProgressIndicator
import com.intellij.openapi.progress.ProgressManager
import com.intellij.openapi.progress.Task
import com.intellij.openapi.project.Project
import com.intellij.openapi.project.ProjectManager
import com.intellij.openapi.startup.ProjectActivity
import com.intellij.openapi.util.SystemInfo
import com.intellij.platform.lsp.api.LspClientManager
import com.intellij.util.io.Decompressor
import com.intellij.util.io.HttpRequests
import dev.dovy.intellij.DovyLspServerSupportProvider
import dev.dovy.intellij.DovyProjectSettings
import dev.dovy.intellij.DovySettings
import dev.dovy.intellij.DovySettingsConfigurable
import java.io.File
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.ConcurrentHashMap

/** The releases a fetch found, and what went wrong with the sources that failed. */
data class Releases(val releases: List<DovyRelease>, val errors: List<String>)

/**
 * Finds, checks and downloads the `dovy` toolchain (spec 18.5): the one the
 * settings or the PATH give, or a release listed by GitHub or the dovy.cc
 * mirror, installed under `~/.dovy/toolchains/VERSION`.
 */
object DovyToolchain {
    /** `~/.dovy/toolchains`, or `$DOVY_HOME/toolchains` as for `dovy toolchain`. */
    val home: Path
        get() = System.getenv("DOVY_HOME")?.takeIf { it.isNotBlank() }?.let { Path.of(it, "toolchains") }
            ?: Path.of(System.getProperty("user.home"), ".dovy", "toolchains")

    val store: ToolchainStore get() = ToolchainStore(home, SystemInfo.isWindows)

    private val exe = if (SystemInfo.isWindows) "dovy.exe" else "dovy"

    /** The release asset for this machine, as `site/install.sh` and `install.ps1` name it. */
    fun asset(): String? = ToolchainStore.assetFor(System.getProperty("os.name"), System.getProperty("os.arch"))

    /** `[package] dovy` of the `dovy.toml` in [dir], if it has one. */
    fun requirement(dir: Path): VersionReq? {
        val manifest = dir.resolve("dovy.toml").takeIf { Files.isRegularFile(it) } ?: return null
        var inPackage = false
        for (line in Files.readAllLines(manifest)) {
            val t = line.substringBefore('#').trim()
            if (t.startsWith("[")) {
                inPackage = t == "[package]"
                continue
            }
            if (!inPackage) continue
            val m = Regex("""^dovy\s*=\s*"([^"]*)"$""").find(t) ?: continue
            return VersionReq.parse(m.groupValues[1])
        }
        return null
    }

    fun requirement(project: Project?): VersionReq? = project?.basePath?.let { requirement(Path.of(it)) }

    private val versions = ConcurrentHashMap<String, Pair<Long, Version?>>()

    /** The version `dovy --version` prints, or null when it does not run. Cached while the file is unchanged. */
    fun versionOf(executable: String): Version? {
        val stamp = File(executable).takeIf { it.isFile }?.lastModified() ?: -1L
        versions[executable]?.let { (s, v) -> if (s == stamp && stamp != -1L) return v }
        val v = try {
            val out = CapturingProcessHandler(GeneralCommandLine(executable, "--version")).runProcess(10_000)
            if (out.exitCode == 0) Version.parseAny(out.stdout.lineSequence().firstOrNull().orEmpty()) else null
        } catch (_: Exception) {
            null
        }
        versions[executable] = stamp to v
        return v
    }

    /** The toolchains downloaded before, newest first. */
    fun downloaded(): List<Pair<Version, Path>> = store.downloaded()

    /**
     * Every `dovy` the IDE knows: the downloaded ones, the one on the PATH
     * (and the install scripts' `~/.dovy/bin`), local builds in and above
     * [project], and the configured paths that are none of those.
     */
    fun known(project: Project?): List<ToolchainEntry> {
        val seen = mutableSetOf<Path>()
        val out = mutableListOf<ToolchainEntry>()
        fun add(kind: ToolchainKind, path: Path, version: Version? = null) {
            val key = runCatching { path.toRealPath() }.getOrDefault(path.toAbsolutePath().normalize())
            if (seen.add(key)) out += ToolchainEntry(kind, path, version ?: versionOf(path.toString()))
        }
        for ((v, p) in downloaded()) add(ToolchainKind.DOWNLOADED, p, v)
        PathEnvironmentVariableUtil.findInPath(exe)?.let { add(ToolchainKind.PATH, it.toPath()) }
        val userHome = System.getProperty("user.home")
        listOf("$userHome/.dovy/bin/$exe", "$userHome/.cargo/bin/$exe", "/opt/homebrew/bin/$exe", "/usr/local/bin/$exe")
            .map { Path.of(it) }.filter { Files.isRegularFile(it) }.forEach { add(ToolchainKind.PATH, it) }
        val base = project?.basePath?.let { Path.of(it) }
        ToolchainStore.checkouts(base, exe).forEach { add(ToolchainKind.CHECKOUT, it) }
        val custom = listOfNotNull(
            DovySettings.getInstance().dovyPath.takeIf { it.isNotEmpty() },
            project?.let { DovyProjectSettings.getInstance(it).dovyPath }?.takeIf { it.isNotEmpty() },
        )
        for (c in custom) {
            val p = Path.of(DovySettings.expandHome(c))
            if (Files.isRegularFile(p)) add(if (store.owns(p)) ToolchainKind.DOWNLOADED else ToolchainKind.CUSTOM, p)
        }
        return out
    }

    /**
     * The releases, newest first, from GitHub and the dovy.cc mirror at once;
     * one failing source does not hide the other's.
     */
    fun fetchReleases(indicator: ProgressIndicator?): Releases {
        val errors = mutableListOf<String>()
        val github = runCatching {
            ReleaseCatalog.parseGitHub(
                HttpRequests.request(ReleaseCatalog.GITHUB_API).accept("application/vnd.github+json").readString(indicator),
            )
        }.onFailure { errors += "GitHub: ${it.message}" }.getOrDefault(emptyList())
        val index = ReleaseCatalog.mirrorIndex
        val mirror = runCatching {
            ReleaseCatalog.parseMirror(HttpRequests.request(index).readString(indicator), index)
        }.onFailure { errors += "dovy.cc mirror: ${it.message}" }.getOrDefault(emptyList())
        return Releases(ReleaseCatalog.merge(github, mirror), errors)
    }

    /** The released versions, newest first (pre-releases left out). */
    fun released(indicator: ProgressIndicator?): List<Version> =
        fetchReleases(indicator).releases.filter { it.channel == ReleaseChannel.STABLE }.map { it.version }

    /**
     * Downloads [release]'s archive for this machine (each of its URLs in
     * turn), checks its SHA-256 against the source's digest or the
     * release's `SHA256SUMS`, unpacks it into the store and returns the binary.
     */
    fun install(release: DovyRelease, indicator: ProgressIndicator): Path {
        val name = asset() ?: error("no prebuilt dovy for ${System.getProperty("os.name")} on ${System.getProperty("os.arch")}")
        val asset = release.asset(name) ?: error("dovy ${release.version} has no $name")
        val tmp = Files.createTempDirectory("dovy-download")
        try {
            val expected = asset.sha256 ?: release.sumsUrls.firstNotNullOfOrNull { url ->
                runCatching { ReleaseCatalog.sha256In(HttpRequests.request(url).readString(indicator), name) }.getOrNull()
            } ?: error("no checksum for $name of dovy ${release.version}: SHA256SUMS could not be read or does not list it")
            val archive = tmp.resolve(name)
            var lastError: Throwable? = null
            for (url in asset.urls) {
                indicator.checkCanceled()
                indicator.text = "Downloading dovy ${release.version} (${ReleaseRows.size(asset.size).ifEmpty { name }})"
                indicator.text2 = url
                indicator.isIndeterminate = false
                try {
                    HttpRequests.request(url).saveToFile(archive, indicator)
                    lastError = null
                    break
                } catch (e: com.intellij.openapi.progress.ProcessCanceledException) {
                    throw e
                } catch (e: Exception) {
                    lastError = e
                }
            }
            lastError?.let { throw IllegalStateException("could not download $name: ${it.message}", it) }
            indicator.text = "Checking the SHA-256 of $name"
            indicator.text2 = ""
            val actual = ToolchainStore.sha256(archive)
            check(actual.equals(expected, ignoreCase = true)) {
                "checksum mismatch for $name of dovy ${release.version}: expected $expected, got $actual"
            }
            indicator.text = "Unpacking $name"
            val unpacked = tmp.resolve("unpacked")
            if (name.endsWith(".zip")) Decompressor.Zip(archive).extract(unpacked) else Decompressor.Tar(archive).extract(unpacked)
            return store.place(release.version, unpacked)
        } finally {
            tmp.toFile().deleteRecursively()
        }
    }

    /**
     * Use [binary] from now on: for [project] only when [projectOnly], else
     * for the IDE (and then a project that had its own choice keeps it).
     * Restarts the language servers.
     */
    fun use(binary: Path, project: Project? = null, projectOnly: Boolean = false) {
        if (projectOnly && project != null) {
            DovyProjectSettings.getInstance(project).dovyPath = binary.toString()
        } else {
            DovySettings.getInstance().dovyPath = binary.toString()
        }
        restartServers()
    }

    fun restartServers() {
        ApplicationManager.getApplication().invokeLater {
            for (p in ProjectManager.getInstance().openProjects) {
                if (!p.isDisposed) LspClientManager.getInstance(p).stopAndRestartClientsIfNeeded(DovyLspServerSupportProvider::class.java)
            }
        }
    }

    /**
     * In the background: downloads [release] unless it is downloaded already,
     * then uses it; [then] runs on the UI thread with the binary.
     */
    fun downloadAndUse(project: Project?, release: DovyRelease, projectOnly: Boolean, then: (Path) -> Unit = {}) {
        ProgressManager.getInstance().run(object : Task.Backgroundable(project, "Downloading dovy ${release.version}", true) {
            override fun run(indicator: ProgressIndicator) {
                val binary = store.binary(release.version) ?: install(release, indicator)
                use(binary, project, projectOnly)
                ApplicationManager.getApplication().invokeLater { then(binary) }
                notify(project, "Dovy ${release.version} is ready: $binary", NotificationType.INFORMATION)
            }

            override fun onThrowable(error: Throwable) {
                notify(
                    project,
                    "Could not download dovy ${release.version}: ${error.message}",
                    NotificationType.ERROR,
                    NotificationAction.createSimpleExpiring("Choose another…") { DovyDownloadDialog.show(project) },
                )
            }
        })
    }

    /** In the background: downloads [release] (not used yet: the settings' list adds it); [then] gets the binary. */
    fun download(project: Project?, release: DovyRelease, then: (Path) -> Unit) {
        ProgressManager.getInstance().run(object : Task.Backgroundable(project, "Downloading dovy ${release.version}", true) {
            override fun run(indicator: ProgressIndicator) {
                val binary = store.binary(release.version) ?: install(release, indicator)
                ApplicationManager.getApplication().invokeLater({ then(binary) }, com.intellij.openapi.application.ModalityState.any())
            }

            override fun onThrowable(error: Throwable) {
                notify(project, "Could not download dovy ${release.version}: ${error.message}", NotificationType.ERROR)
            }
        })
    }

    fun notify(project: Project?, text: String, type: NotificationType, vararg actions: NotificationAction) {
        val n = NotificationGroupManager.getInstance().getNotificationGroup("Dovy").createNotification(text, type)
        actions.forEach { n.addAction(it) }
        n.notify(project)
    }
}

/**
 * When a project opens: tells the user when no `dovy` runs, or when the
 * one in use does not satisfy the project's `[package] dovy`, and offers
 * the toolchain dialog, or a downloaded version that fits.
 */
class DovyToolchainCheck : ProjectActivity {
    override suspend fun execute(project: Project) {
        val base = project.basePath?.let { Path.of(it) } ?: return
        val req = DovyToolchain.requirement(base)
        val isDovyProject = req != null || Files.isRegularFile(base.resolve("dovy.toml"))
        if (!isDovyProject) return
        val executable = DovySettings.dovyExecutable(project)
        val version = DovyToolchain.versionOf(executable)
        val download = NotificationAction.createSimpleExpiring("Download Dovy…") { DovyDownloadDialog.show(project) }
        val settings = NotificationAction.createSimple("Settings…") {
            ShowSettingsUtil.getInstance().showSettingsDialog(project, DovySettingsConfigurable::class.java)
        }
        if (version == null) {
            DovyToolchain.notify(
                project,
                "Dovy needs the dovy command, and `$executable` does not run.",
                NotificationType.WARNING,
                download,
                settings,
            )
            return
        }
        if (req != null && !req.matches(version)) {
            val have = DovyToolchain.downloaded().firstOrNull { req.matches(it.first) }
            val actions = listOfNotNull(
                have?.let { (v, p) ->
                    NotificationAction.createSimpleExpiring("Use dovy $v for this project") { DovyToolchain.use(p, project, projectOnly = true) }
                },
                download,
                settings,
            )
            DovyToolchain.notify(
                project,
                "This project builds with dovy $req (dovy.toml), and the IDE uses dovy $version (${File(executable).path}).",
                NotificationType.WARNING,
                *actions.toTypedArray(),
            )
        }
    }
}

/** Tools > Download Dovy Toolchain: the list of releases to choose from. */
class DownloadToolchainAction : com.intellij.openapi.actionSystem.AnAction() {
    override fun getActionUpdateThread() = com.intellij.openapi.actionSystem.ActionUpdateThread.BGT

    override fun actionPerformed(e: com.intellij.openapi.actionSystem.AnActionEvent) {
        DovyDownloadDialog.show(e.project)
    }
}

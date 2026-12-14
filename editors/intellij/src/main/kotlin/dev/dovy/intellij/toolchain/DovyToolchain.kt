// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.toolchain

import com.intellij.execution.configurations.GeneralCommandLine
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
import dev.dovy.intellij.DovySettings
import dev.dovy.intellij.DovySettingsConfigurable
import java.io.File
import java.nio.file.Files
import java.nio.file.Path
import java.security.MessageDigest

/** A release version, `major.minor.patch`. */
data class Version(val major: Int, val minor: Int, val patch: Int) : Comparable<Version> {
    override fun compareTo(other: Version): Int =
        compareValuesBy(this, other, Version::major, Version::minor, Version::patch)

    override fun toString(): String = "$major.$minor.$patch"

    companion object {
        /** `1.4.2`, `v1.4.2`, or the version in `dovy 1.4.2`; null for a pre-release or anything else. */
        fun parse(text: String): Version? {
            val m = Regex("""^v?(\d+)\.(\d+)\.(\d+)$""").find(text.trim().removePrefix("dovy ").trim()) ?: return null
            val (a, b, c) = m.destructured
            return Version(a.toInt(), b.toInt(), c.toInt())
        }
    }
}

/**
 * A version requirement as `[package] dovy` writes it (spec 12.3), with the
 * meaning `dovy` gives a dependency's: `0.1` and `^0.1` (compatible),
 * `~0.1.2`, `=0.1.2`, `>=`, `>`, `<=`, `<`, joined by commas.
 */
class VersionReq private constructor(val text: String, private val bounds: List<(Version) -> Boolean>) {
    fun matches(v: Version): Boolean = bounds.all { it(v) }

    override fun toString(): String = text

    companion object {
        fun parse(text: String): VersionReq? {
            val bounds = mutableListOf<(Version) -> Boolean>()
            for (raw in text.split(',')) {
                val part = raw.trim()
                if (part.isEmpty()) return null
                val op = listOf(">=", "<=", ">", "<", "=", "~", "^").firstOrNull { part.startsWith(it) } ?: "^"
                val nums = part.removePrefix(op).trim().split('.')
                if (nums.isEmpty() || nums.size > 3) return null
                val n = nums.map { it.toIntOrNull() ?: return null }
                val lo = Version(n[0], n.getOrElse(1) { 0 }, n.getOrElse(2) { 0 })
                val bound: (Version) -> Boolean = when (op) {
                    ">=" -> { v -> v >= lo }
                    ">" -> { v -> v > lo }
                    "<=" -> { v -> v <= lo }
                    "<" -> { v -> v < lo }
                    "=" -> when (n.size) {
                        1 -> { v -> v.major == lo.major }
                        2 -> { v -> v.major == lo.major && v.minor == lo.minor }
                        else -> { v -> v == lo }
                    }
                    "~" -> {
                        val hi = if (n.size == 1) Version(lo.major + 1, 0, 0) else Version(lo.major, lo.minor + 1, 0)
                        inRange(lo, hi)
                    }
                    else -> {
                        // Caret: the leftmost non-zero part written stays.
                        val hi = when {
                            lo.major > 0 || n.size == 1 -> Version(lo.major + 1, 0, 0)
                            lo.minor > 0 || n.size == 2 -> Version(0, lo.minor + 1, 0)
                            else -> Version(0, 0, lo.patch + 1)
                        }
                        inRange(lo, hi)
                    }
                }
                bounds += bound
            }
            return VersionReq(text.trim(), bounds)
        }

        private fun inRange(lo: Version, hi: Version): (Version) -> Boolean = { v -> v >= lo && v < hi }
    }
}

/**
 * Finds, checks and downloads the `dovy` toolchain (spec 18.5): the one the
 * settings or the PATH give, or a release from GitHub that satisfies the
 * project's `[package] dovy`, installed under `~/.dovy/toolchains/VERSION`.
 */
object DovyToolchain {
    private const val REPO = "nassimus26/dovy"

    val home: Path get() = Path.of(System.getProperty("user.home"), ".dovy", "toolchains")

    private val exe = if (SystemInfo.isWindows) "dovy.exe" else "dovy"

    /** The release asset for this machine, as `site/install.sh` and `install.ps1` name it. */
    fun asset(): String? {
        val arch = when (System.getProperty("os.arch").lowercase()) {
            "amd64", "x86_64" -> "x64"
            "aarch64", "arm64" -> "arm64"
            else -> return null
        }
        return when {
            SystemInfo.isMac -> "dovy-macos-$arch.tar.gz"
            SystemInfo.isLinux -> "dovy-linux-$arch.tar.gz"
            SystemInfo.isWindows -> "dovy-windows-$arch.zip"
            else -> null
        }
    }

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

    /** The version `dovy --version` prints, or null when it does not run. */
    fun versionOf(executable: String): Version? = try {
        val out = CapturingProcessHandler(GeneralCommandLine(executable, "--version")).runProcess(10_000)
        if (out.exitCode == 0) Version.parse(out.stdout.lineSequence().firstOrNull().orEmpty()) else null
    } catch (_: Exception) {
        null
    }

    /** The toolchains downloaded before, newest first. */
    fun downloaded(): List<Pair<Version, Path>> {
        val dir = home.toFile().listFiles() ?: return emptyList()
        return dir.mapNotNull { d ->
            val v = Version.parse(d.name) ?: return@mapNotNull null
            val bin = d.toPath().resolve(exe)
            if (Files.isExecutable(bin) || (SystemInfo.isWindows && Files.isRegularFile(bin))) v to bin else null
        }.sortedByDescending { it.first }
    }

    /** The released versions, newest first, from the GitHub API (pre-releases left out). */
    fun released(indicator: ProgressIndicator?): List<Version> {
        val json = HttpRequests.request("https://api.github.com/repos/$REPO/releases?per_page=100")
            .accept("application/vnd.github+json")
            .readString(indicator)
        return Regex(""""tag_name"\s*:\s*"([^"]+)"""").findAll(json)
            .mapNotNull { Version.parse(it.groupValues[1]) }
            .distinct()
            .sortedDescending()
            .toList()
    }

    /** Downloads [version], checks it against the release's `SHA256SUMS`, and returns the binary. */
    fun install(version: Version, indicator: ProgressIndicator): Path {
        val asset = asset() ?: error("no prebuilt dovy for ${System.getProperty("os.name")} on ${System.getProperty("os.arch")}")
        val base = "https://github.com/$REPO/releases/download/v$version"
        val tmp = Files.createTempDirectory("dovy-download")
        try {
            indicator.text = "Downloading $asset ($version)"
            val sums = HttpRequests.request("$base/SHA256SUMS").readString(indicator)
            val expected = sums.lineSequence()
                .map { it.trim().split(Regex("\\s+")) }
                .firstOrNull { it.size == 2 && it[1].removePrefix("*") == asset }
                ?.get(0) ?: error("SHA256SUMS of v$version does not list $asset")
            val archive = tmp.resolve(asset)
            HttpRequests.request("$base/$asset").saveToFile(archive, indicator)
            val actual = MessageDigest.getInstance("SHA-256").digest(Files.readAllBytes(archive))
                .joinToString("") { "%02x".format(it) }
            check(actual.equals(expected, ignoreCase = true)) { "checksum mismatch for $asset" }
            indicator.text = "Unpacking $asset"
            val unpacked = tmp.resolve("unpacked")
            if (asset.endsWith(".zip")) Decompressor.Zip(archive).extract(unpacked) else Decompressor.Tar(archive).extract(unpacked)
            val folder = unpacked.resolve(asset.removeSuffix(".tar.gz").removeSuffix(".zip"))
            val source = folder.toFile().takeIf { it.isDirectory } ?: unpacked.toFile()
            val dest = home.resolve(version.toString())
            dest.toFile().deleteRecursively()
            source.copyRecursively(dest.toFile(), overwrite = true)
            val bin = dest.resolve(exe)
            check(Files.isRegularFile(bin)) { "$asset does not contain $exe" }
            bin.toFile().setExecutable(true)
            return bin
        } finally {
            tmp.toFile().deleteRecursively()
        }
    }

    /** Use [binary] from now on, and restart the language servers. */
    fun use(binary: Path) {
        DovySettings.getInstance().dovyPath = binary.toString()
        ApplicationManager.getApplication().invokeLater {
            for (project in ProjectManager.getInstance().openProjects) {
                LspClientManager.getInstance(project).stopAndRestartClientsIfNeeded(DovyLspServerSupportProvider::class.java)
            }
        }
    }

    /**
     * In the background: the newest release that satisfies [req] (any
     * release when null), downloaded unless it is already, then used.
     */
    fun downloadAndUse(project: Project?, req: VersionReq?) {
        ProgressManager.getInstance().run(object : Task.Backgroundable(project, "Downloading Dovy", true) {
            override fun run(indicator: ProgressIndicator) {
                val have = downloaded().firstOrNull { req == null || req.matches(it.first) }
                val chosen = released(indicator).firstOrNull { req == null || req.matches(it) }
                val binary = when {
                    have != null && (chosen == null || have.first >= chosen) -> have.second
                    chosen != null -> install(chosen, indicator)
                    else -> error("no release of dovy satisfies ${req ?: "any version"}")
                }
                use(binary)
                notify(project, "Dovy ${versionOf(binary.toString()) ?: ""} is ready: $binary", NotificationType.INFORMATION)
            }

            override fun onThrowable(error: Throwable) {
                notify(project, "Could not download Dovy: ${error.message}", NotificationType.ERROR)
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
 * to download one that does.
 */
class DovyToolchainCheck : ProjectActivity {
    override suspend fun execute(project: Project) {
        val base = project.basePath?.let { Path.of(it) } ?: return
        val req = DovyToolchain.requirement(base)
        val isDovyProject = req != null || Files.isRegularFile(base.resolve("dovy.toml"))
        if (!isDovyProject) return
        val executable = DovySettings.dovyExecutable()
        val version = DovyToolchain.versionOf(executable)
        val settings = NotificationAction.createSimple("Set the path…") {
            ShowSettingsUtil.getInstance().showSettingsDialog(project, DovySettingsConfigurable::class.java)
        }
        if (version == null) {
            DovyToolchain.notify(
                project,
                "Dovy needs the dovy command, and `$executable` does not run.",
                NotificationType.WARNING,
                NotificationAction.createSimpleExpiring("Download Dovy") { DovyToolchain.downloadAndUse(project, req) },
                settings,
            )
            return
        }
        if (req != null && !req.matches(version)) {
            val have = DovyToolchain.downloaded().firstOrNull { req.matches(it.first) }
            val action = if (have != null) {
                NotificationAction.createSimpleExpiring("Use dovy ${have.first}") { DovyToolchain.use(have.second) }
            } else {
                NotificationAction.createSimpleExpiring("Download it") { DovyToolchain.downloadAndUse(project, req) }
            }
            DovyToolchain.notify(
                project,
                "This project builds with dovy $req (dovy.toml), and the IDE uses dovy $version (${File(executable).path}).",
                NotificationType.WARNING,
                action,
                settings,
            )
        }
    }
}

/** Tools > Download Dovy Toolchain: the release the project asks for, or the latest. */
class DownloadToolchainAction : com.intellij.openapi.actionSystem.AnAction() {
    override fun getActionUpdateThread() = com.intellij.openapi.actionSystem.ActionUpdateThread.BGT

    override fun actionPerformed(e: com.intellij.openapi.actionSystem.AnActionEvent) {
        val project = e.project
        val req = project?.basePath?.let { DovyToolchain.requirement(Path.of(it)) }
        DovyToolchain.downloadAndUse(project, req)
    }
}

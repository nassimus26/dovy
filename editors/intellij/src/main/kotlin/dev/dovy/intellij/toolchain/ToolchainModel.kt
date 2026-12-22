// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.toolchain

// What the toolchain dialog shows, without the IDE: versions and version
// requirements, the releases read from GitHub and from the dovy.cc mirror,
// and the store of downloaded toolchains (`~/.dovy/toolchains/VERSION`),
// shared with the VS Code extension. Kept free of IntelliJ classes so that
// it can be tested on its own (ToolchainCatalogTest).

import com.google.gson.JsonArray
import com.google.gson.JsonElement
import com.google.gson.JsonObject
import com.google.gson.JsonParser
import java.io.File
import java.nio.file.Files
import java.nio.file.Path
import java.security.MessageDigest

/** A release version, `major.minor.patch`, with an optional pre-release part (`0.5.0-rc.1`). */
data class Version(val major: Int, val minor: Int, val patch: Int, val pre: String = "") : Comparable<Version> {
    val isPrerelease: Boolean get() = pre.isNotEmpty()

    override fun compareTo(other: Version): Int {
        val core = compareValuesBy(this, other, Version::major, Version::minor, Version::patch)
        if (core != 0) return core
        // A release comes after its own pre-releases (semver 11).
        if (pre.isEmpty() || other.pre.isEmpty()) return other.pre.length.coerceAtMost(1) - pre.length.coerceAtMost(1)
        val a = pre.split('.')
        val b = other.pre.split('.')
        for (i in 0 until minOf(a.size, b.size)) {
            val x = a[i].toLongOrNull()
            val y = b[i].toLongOrNull()
            val c = when {
                x != null && y != null -> x.compareTo(y)
                x != null -> -1
                y != null -> 1
                else -> a[i].compareTo(b[i])
            }
            if (c != 0) return c
        }
        return a.size.compareTo(b.size)
    }

    override fun toString(): String = if (pre.isEmpty()) "$major.$minor.$patch" else "$major.$minor.$patch-$pre"

    companion object {
        private val pattern = Regex("""^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$""")

        /** `1.4.2`, `v1.4.2`, or the version in `dovy 1.4.2`; null for a pre-release or anything else. */
        fun parse(text: String): Version? = parseAny(text)?.takeIf { !it.isPrerelease }

        /** As [parse], and pre-releases too: `0.5.0-rc.1`, `v0.5.0-nightly.20261222`. */
        fun parseAny(text: String): Version? {
            val word = text.trim().removePrefix("dovy ").trim().substringBefore(' ')
            val m = pattern.find(word) ?: return null
            val (a, b, c, pre) = m.destructured
            return Version(a.toInt(), b.toInt(), c.toInt(), pre)
        }
    }
}

/**
 * A version requirement as `[package] dovy` writes it (spec 12.3), with the
 * meaning `dovy` gives a dependency's: `0.1` and `^0.1` (compatible),
 * `~0.1.2`, `=0.1.2`, `>=`, `>`, `<=`, `<`, joined by commas. A
 * pre-release never satisfies one, as with dependencies.
 */
class VersionReq private constructor(val text: String, private val bounds: List<(Version) -> Boolean>) {
    fun matches(v: Version): Boolean = !v.isPrerelease && bounds.all { it(v) }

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

/** Where a release was listed. */
enum class ReleaseSource(val label: String) {
    GITHUB("GitHub"),
    MIRROR("dovy.cc"),
}

/** The channel of a release: what the pre-release filter hides. */
enum class ReleaseChannel(val label: String) {
    STABLE("Release"),
    PRERELEASE("Pre-release"),
    NIGHTLY("Nightly"),
}

/**
 * One archive of a release. [urls] are tried in order (GitHub first, then
 * the mirror); [sha256] is known when the source lists it (the mirror's
 * index, GitHub's asset digest), else it comes from the release's
 * `SHA256SUMS` when downloading.
 */
data class ReleaseAsset(val name: String, val size: Long, val urls: List<String>, val sha256: String?)

data class DovyRelease(
    val version: Version,
    /** `yyyy-mm-dd`, empty when the source does not say. */
    val date: String,
    val channel: ReleaseChannel,
    val assets: List<ReleaseAsset>,
    val sources: Set<ReleaseSource>,
    /** Where the release's `SHA256SUMS` is, tried in order. */
    val sumsUrls: List<String>,
) {
    fun asset(name: String?): ReleaseAsset? = name?.let { n -> assets.firstOrNull { it.name == n } }

    val sourceLabel: String get() = ReleaseSource.entries.filter { it in sources }.joinToString(" + ") { it.label }
}

/** Reads the release lists of GitHub and of the dovy.cc mirror, and merges them. */
object ReleaseCatalog {
    const val REPO = "nassimus26/dovy"
    const val GITHUB_API = "https://api.github.com/repos/$REPO/releases?per_page=100"

    /** The mirror's index; `DOVY_RELEASES_MIRROR` (or the system property `dovy.releases.mirror`) names another. */
    val mirrorIndex: String
        get() = System.getProperty("dovy.releases.mirror")
            ?: System.getenv("DOVY_RELEASES_MIRROR")?.takeIf { it.isNotBlank() }
            ?: "https://dovy.cc/releases/index.json"

    /** The answer of `GET /repos/OWNER/REPO/releases`. Drafts and tags that are not versions are left out. */
    fun parseGitHub(json: String): List<DovyRelease> {
        val list = JsonParser.parseString(json) as? JsonArray ?: return emptyList()
        return list.mapNotNull { e ->
            val o = e as? JsonObject ?: return@mapNotNull null
            if (o.bool("draft")) return@mapNotNull null
            val tag = o.str("tag_name") ?: return@mapNotNull null
            val version = Version.parseAny(tag) ?: return@mapNotNull null
            val assets = (o.get("assets") as? JsonArray).orEmpty().mapNotNull { a ->
                val ao = a as? JsonObject ?: return@mapNotNull null
                val name = ao.str("name") ?: return@mapNotNull null
                val url = ao.str("browser_download_url") ?: return@mapNotNull null
                val digest = ao.str("digest")?.takeIf { it.startsWith("sha256:") }?.removePrefix("sha256:")
                ReleaseAsset(name, ao.long("size"), listOf(url), digest)
            }
            val sums = assets.firstOrNull { it.name == "SHA256SUMS" }?.urls
                ?: listOf("https://github.com/$REPO/releases/download/$tag/SHA256SUMS")
            DovyRelease(
                version = version,
                date = (o.str("published_at") ?: o.str("created_at")).orEmpty().take(10),
                channel = channelOf(version, o.bool("prerelease"), tag),
                assets = assets.filter { it.name != "SHA256SUMS" },
                sources = setOf(ReleaseSource.GITHUB),
                sumsUrls = sums,
            )
        }
    }

    /**
     * The mirror's `releases/index.json` (written by tools/site/release_index.py):
     * `{"releases": [{"version", "date", "channel", "sums", "assets": [{"name", "size", "sha256", "url"}]}]}`.
     * Relative URLs are read against [indexUrl].
     */
    fun parseMirror(json: String, indexUrl: String): List<DovyRelease> {
        val root = JsonParser.parseString(json) as? JsonObject ?: return emptyList()
        val base = indexUrl.substringBeforeLast('/') + "/"
        fun abs(u: String) = if (Regex("^[a-z]+://").containsMatchIn(u)) u else base + u.removePrefix("/")
        return (root.get("releases") as? JsonArray).orEmpty().mapNotNull { e ->
            val o = e as? JsonObject ?: return@mapNotNull null
            val version = o.str("version")?.let { Version.parseAny(it) } ?: return@mapNotNull null
            val assets = (o.get("assets") as? JsonArray).orEmpty().mapNotNull { a ->
                val ao = a as? JsonObject ?: return@mapNotNull null
                val name = ao.str("name") ?: return@mapNotNull null
                val urls = listOfNotNull(ao.str("url")) + (ao.get("mirrors") as? JsonArray).orEmpty().mapNotNull { it.asStringOrNull() }
                if (urls.isEmpty()) return@mapNotNull null
                ReleaseAsset(name, ao.long("size"), urls.map(::abs), ao.str("sha256"))
            }
            val channel = when (o.str("channel")) {
                "nightly" -> ReleaseChannel.NIGHTLY
                "prerelease" -> ReleaseChannel.PRERELEASE
                "stable" -> ReleaseChannel.STABLE
                else -> channelOf(version, o.bool("prerelease"), o.str("version").orEmpty())
            }
            DovyRelease(version, o.str("date").orEmpty().take(10), channel, assets, setOf(ReleaseSource.MIRROR),
                listOfNotNull(o.str("sums")?.let(::abs)))
        }
    }

    private fun channelOf(v: Version, prerelease: Boolean, tag: String): ReleaseChannel = when {
        "nightly" in tag.lowercase() || v.pre.startsWith("nightly") -> ReleaseChannel.NIGHTLY
        prerelease || v.isPrerelease -> ReleaseChannel.PRERELEASE
        else -> ReleaseChannel.STABLE
    }

    /**
     * One list, newest first, one entry per version: the sources' assets
     * merged, GitHub's URL tried first and the mirror's next, and a checksum
     * kept from whichever source gave one.
     */
    fun merge(vararg lists: List<DovyRelease>): List<DovyRelease> {
        val byVersion = LinkedHashMap<Version, DovyRelease>()
        for (r in lists.flatMap { it }) {
            val had = byVersion[r.version]
            byVersion[r.version] = if (had == null) r else {
                val names = (had.assets.map { it.name } + r.assets.map { it.name }).distinct()
                val assets = names.map { n ->
                    val a = had.asset(n)
                    val b = r.asset(n)
                    when {
                        a == null -> b!!
                        b == null -> a
                        else -> a.copy(
                            size = if (a.size > 0) a.size else b.size,
                            urls = (a.urls + b.urls).distinct(),
                            sha256 = a.sha256 ?: b.sha256,
                        )
                    }
                }
                had.copy(
                    date = had.date.ifEmpty { r.date },
                    assets = assets,
                    sources = had.sources + r.sources,
                    sumsUrls = (had.sumsUrls + r.sumsUrls).distinct(),
                )
            }
        }
        return byVersion.values.sortedByDescending { it.version }
    }

    /** The checksum `SHA256SUMS` gives [asset] (`HEX  NAME` or `HEX *NAME` lines). */
    fun sha256In(sums: String, asset: String): String? = sums.lineSequence()
        .map { it.trim().split(Regex("\\s+")) }
        .firstOrNull { it.size == 2 && it[1].removePrefix("*") == asset }
        ?.get(0)?.lowercase()

    private fun JsonObject.str(k: String): String? = get(k)?.asStringOrNull()
    private fun JsonObject.bool(k: String): Boolean = get(k)?.takeIf { it.isJsonPrimitive }?.asBoolean ?: false
    private fun JsonObject.long(k: String): Long = get(k)?.takeIf { it.isJsonPrimitive && it.asJsonPrimitive.isNumber }?.asLong ?: 0L
    private fun JsonElement.asStringOrNull(): String? = takeIf { it.isJsonPrimitive && it.asJsonPrimitive.isString }?.asString
    private fun JsonArray?.orEmpty(): List<JsonElement> = this?.toList() ?: emptyList()
}

/** Where a toolchain in the settings' list comes from. */
enum class ToolchainKind(val label: String) {
    DOWNLOADED("Downloaded"),
    PATH("On the PATH"),
    CHECKOUT("Local checkout"),
    CUSTOM("Custom"),
}

/** A `dovy` the IDE can use; [version] is null until it has been asked (or when it does not run). */
data class ToolchainEntry(val kind: ToolchainKind, val path: Path, val version: Version?) {
    val title: String get() = "dovy ${version ?: "?"}"
}

/**
 * The toolchains downloaded under [home] (`~/.dovy/toolchains`), one folder
 * per version holding the release archive's files: `dovy` (or `dovy.exe`)
 * and what came beside it. The VS Code extension and the install scripts
 * use the same layout.
 */
class ToolchainStore(val home: Path, private val windows: Boolean = File.separatorChar == '\\') {
    val exe: String get() = if (windows) "dovy.exe" else "dovy"

    /** The binary of a downloaded [version], or null. */
    fun binary(version: Version): Path? = home.resolve(version.toString()).resolve(exe).takeIf(::runnable)

    /** The toolchains downloaded before, newest first. */
    fun downloaded(): List<Pair<Version, Path>> {
        val dirs = home.toFile().listFiles() ?: return emptyList()
        return dirs.mapNotNull { d ->
            val v = Version.parseAny(d.name) ?: return@mapNotNull null
            val bin = d.toPath().resolve(exe)
            if (runnable(bin)) v to bin else null
        }.sortedByDescending { it.first }
    }

    /** Deletes a downloaded toolchain; false when there was none. */
    fun remove(version: Version): Boolean {
        val dir = home.resolve(version.toString()).toFile()
        return dir.isDirectory && dir.deleteRecursively()
    }

    /** Whether [path] is inside this store. */
    fun owns(path: Path): Boolean = path.toAbsolutePath().normalize().startsWith(home.toAbsolutePath().normalize())

    /**
     * Puts the files of an unpacked archive in place for [version]: the
     * archive's single top folder if it has one (`dovy-linux-x64/dovy`),
     * else its root. Replaces what was there; returns the binary.
     */
    fun place(version: Version, unpacked: Path): Path {
        val top = unpacked.toFile().listFiles().orEmpty()
        val source = top.singleOrNull()?.takeIf { it.isDirectory && !File(unpacked.toFile(), exe).exists() } ?: unpacked.toFile()
        val dest = home.resolve(version.toString())
        val staging = home.resolve(".${version}.partial")
        staging.toFile().deleteRecursively()
        Files.createDirectories(home)
        source.copyRecursively(staging.toFile(), overwrite = true)
        val bin = staging.resolve(exe)
        check(Files.isRegularFile(bin)) { "the archive of dovy $version does not contain $exe" }
        bin.toFile().setExecutable(true)
        staging.toFile().walkTopDown().filter { it.isFile && it.parentFile.name == "bin" }.forEach { it.setExecutable(true) }
        dest.toFile().deleteRecursively()
        Files.move(staging, dest)
        return dest.resolve(exe)
    }

    private fun runnable(bin: Path): Boolean = Files.isRegularFile(bin) && (windows || Files.isExecutable(bin))

    companion object {
        fun sha256(file: Path): String {
            val md = MessageDigest.getInstance("SHA-256")
            Files.newInputStream(file).use { input ->
                val buf = ByteArray(1 shl 16)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    md.update(buf, 0, n)
                }
            }
            return md.digest().joinToString("") { "%02x".format(it) }
        }

        /** The release asset for a machine, as `site/install.sh` and `install.ps1` name it. */
        fun assetFor(osName: String, osArch: String): String? {
            val arch = when (osArch.lowercase()) {
                "amd64", "x86_64", "x64" -> "x64"
                "aarch64", "arm64" -> "arm64"
                else -> return null
            }
            val os = osName.lowercase()
            return when {
                os.startsWith("mac") || os.startsWith("darwin") -> "dovy-macos-$arch.tar.gz"
                os.startsWith("linux") -> "dovy-linux-$arch.tar.gz"
                os.startsWith("windows") -> "dovy-windows-$arch.zip"
                else -> null
            }
        }

        /**
         * Local builds of the compiler: `target/release/dovy` and
         * `target/debug/dovy` in [dir] and its parents (a project inside a
         * checkout of the dovy repository).
         */
        fun checkouts(dir: Path?, exe: String): List<Path> {
            val found = mutableListOf<Path>()
            var d = dir?.toAbsolutePath()
            var depth = 0
            while (d != null && depth < 6) {
                for (profile in listOf("release", "debug")) {
                    val bin = d.resolve("target").resolve(profile).resolve(exe)
                    if (Files.isRegularFile(bin)) found.add(bin)
                }
                d = d.parent
                depth++
            }
            return found
        }
    }
}

/** A line of the download dialog. */
data class ReleaseRow(
    val release: DovyRelease,
    /** The archive for this machine, or null when the release has none. */
    val asset: ReleaseAsset?,
    /** The binary when this version is downloaded already. */
    val installed: Path?,
    /** Whether it satisfies the project's `[package] dovy`; null when the project names none. */
    val matches: Boolean?,
) {
    val version: Version get() = release.version
    val downloadable: Boolean get() = asset != null || installed != null
}

object ReleaseRows {
    /**
     * The dialog's lines, newest first: every release (pre-releases and
     * nightlies only when [showPrereleases]), each with whether it is
     * downloaded and whether it fits [req].
     */
    fun of(
        releases: List<DovyRelease>,
        installed: List<Pair<Version, Path>>,
        req: VersionReq?,
        assetName: String?,
        showPrereleases: Boolean,
    ): List<ReleaseRow> {
        val have = installed.toMap()
        // Downloaded versions that no source lists any more (or offline) still show.
        val listed = releases.map { it.version }.toSet()
        val local = installed.filter { it.first !in listed }.map { (v, _) ->
            DovyRelease(v, "", if (v.isPrerelease) ReleaseChannel.PRERELEASE else ReleaseChannel.STABLE, emptyList(), emptySet(), emptyList())
        }
        return (releases + local)
            .filter { showPrereleases || it.channel == ReleaseChannel.STABLE || it.version in have }
            .sortedByDescending { it.version }
            .map { r -> ReleaseRow(r, r.asset(assetName), have[r.version], req?.matches(r.version)) }
    }

    /** The line to select first: the newest that fits the project, downloadable; else the newest stable. */
    fun preferred(rows: List<ReleaseRow>): ReleaseRow? =
        rows.firstOrNull { it.matches == true && it.downloadable }
            ?: rows.firstOrNull { it.matches != false && it.release.channel == ReleaseChannel.STABLE && it.downloadable }
            ?: rows.firstOrNull { it.downloadable }

    /** `12.3 MB`. */
    fun size(bytes: Long): String = when {
        bytes <= 0 -> ""
        bytes < 1024 * 1024 -> String.format(java.util.Locale.ROOT, "%.0f KB", bytes / 1024.0)
        else -> String.format(java.util.Locale.ROOT, "%.1f MB", bytes / (1024.0 * 1024.0))
    }
}

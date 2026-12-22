// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import dev.dovy.intellij.toolchain.ReleaseCatalog
import dev.dovy.intellij.toolchain.ReleaseChannel
import dev.dovy.intellij.toolchain.ReleaseRows
import dev.dovy.intellij.toolchain.ReleaseSource
import dev.dovy.intellij.toolchain.ToolchainStore
import dev.dovy.intellij.toolchain.Version
import dev.dovy.intellij.toolchain.VersionReq
import org.junit.Test
import java.nio.file.Files
import java.nio.file.Path
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * The download dialog's data: the GitHub answer recorded from the real
 * releases (plus a made-up pre-release and draft), the mirror's index,
 * merging them, the rows and the store. Fixtures in editors/test/fixtures,
 * shared with the VS Code extension's test.
 */
class ToolchainCatalogTest {
    private val fixtures: Path = listOf("../test/fixtures", "editors/test/fixtures")
        .map { Path.of(it) }.first { Files.isDirectory(it) }

    private fun v(s: String) = Version.parseAny(s)!!

    private val github = ReleaseCatalog.parseGitHub(Files.readString(fixtures.resolve("github-releases.json")))
    private val mirror = ReleaseCatalog.parseMirror(
        Files.readString(fixtures.resolve("mirror-index.json")),
        "https://dovy.cc/releases/index.json",
    )

    @Test
    fun preReleasesSortBeforeTheirRelease() {
        assertTrue(v("0.4.0-rc.1") < v("0.4.0"))
        assertTrue(v("0.4.0-rc.2") > v("0.4.0-rc.1"))
        assertTrue(v("0.4.0-rc.10") > v("0.4.0-rc.9"))
        assertTrue(v("0.4.0-rc.1") > v("0.3.9"))
        assertEquals("0.5.0-nightly.20261222", v("v0.5.0-nightly.20261222").toString())
        assertNull(Version.parse("0.4.0-rc.1"))
        assertEquals(Version(0, 4, 0), Version.parseAny("dovy 0.4.0 (abc123 2026-12-20)"))
        assertFalse(VersionReq.parse("0.4")!!.matches(v("0.4.0-rc.1")))
    }

    @Test
    fun gitHubReleasesAreRead() {
        assertEquals(listOf("0.4.0-rc.1", "0.3.0", "0.2.0", "0.1.1", "0.1.0"), github.map { it.version.toString() })
        val rc = github.first()
        assertEquals(ReleaseChannel.PRERELEASE, rc.channel)
        val r = github[1]
        assertEquals(ReleaseChannel.STABLE, r.channel)
        assertEquals("2026-12-18", r.date)
        val linux = assertNotNull(r.asset("dovy-linux-x64.tar.gz"))
        assertTrue(linux.size > 1_000_000)
        assertEquals(64, linux.sha256?.length, "GitHub's digest is the checksum")
        assertEquals(listOf("https://github.com/nassimus26/dovy/releases/download/v0.3.0/SHA256SUMS"), r.sumsUrls)
        assertNull(r.asset("SHA256SUMS"), "SHA256SUMS is not an archive")
    }

    @Test
    fun theMirrorIsMergedWithGitHub() {
        assertEquals(ReleaseChannel.NIGHTLY, mirror.first { it.version.isPrerelease }.channel)
        val m = mirror.first { it.version == v("0.3.0") }
        assertEquals(listOf("https://dovy.cc/releases/v0.3.0/dovy-linux-x64.tar.gz"), m.asset("dovy-linux-x64.tar.gz")!!.urls)
        assertEquals(listOf("https://dovy.cc/releases/v0.3.0/SHA256SUMS"), m.sumsUrls)

        val all = ReleaseCatalog.merge(github, mirror)
        assertEquals("0.5.0-nightly.20261222", all.first().version.toString())
        val both = all.first { it.version == v("0.3.0") }
        assertEquals(setOf(ReleaseSource.GITHUB, ReleaseSource.MIRROR), both.sources)
        assertEquals("GitHub + dovy.cc", both.sourceLabel)
        val urls = both.asset("dovy-linux-x64.tar.gz")!!.urls
        assertEquals(2, urls.size)
        assertTrue(urls[0].startsWith("https://github.com/"), "GitHub first, the mirror next")
        assertEquals(both.asset("dovy-macos-arm64.tar.gz")!!.urls.size, 1)
        // With GitHub blocked, the mirror's releases still list.
        assertEquals(2, ReleaseCatalog.merge(emptyList(), mirror).size)
    }

    @Test
    fun rowsShowWhatIsDownloadedAndWhatFits() {
        val all = ReleaseCatalog.merge(github, mirror)
        val installed = listOf(v("0.2.0") to Path.of("/t/0.2.0/dovy"), v("0.0.9") to Path.of("/t/0.0.9/dovy"))
        val req = VersionReq.parse("0.2")
        val rows = ReleaseRows.of(all, installed, req, "dovy-linux-x64.tar.gz", showPrereleases = false)
        assertEquals(listOf("0.3.0", "0.2.0", "0.1.1", "0.1.0", "0.0.9"), rows.map { it.version.toString() })
        assertEquals(Path.of("/t/0.2.0/dovy"), rows[1].installed)
        assertEquals(listOf(false, true, false, false, false), rows.map { it.matches })
        assertNull(rows.last().asset, "a version only on this machine")
        assertTrue(rows.last().downloadable)
        assertEquals(v("0.2.0"), ReleaseRows.preferred(rows)?.version)
        assertEquals(v("0.3.0"), ReleaseRows.preferred(ReleaseRows.of(all, emptyList(), null, "dovy-linux-x64.tar.gz", false))?.version)

        val withPre = ReleaseRows.of(all, installed, null, "dovy-linux-x64.tar.gz", showPrereleases = true)
        assertEquals(listOf("0.5.0-nightly.20261222", "0.4.0-rc.1", "0.3.0"), withPre.take(3).map { it.version.toString() })
        assertTrue(withPre.all { it.matches == null })
        // A machine with no build: the line shows, and cannot be chosen.
        val freebsd = ReleaseRows.of(all, emptyList(), null, "dovy-freebsd-x64.tar.gz", false)
        assertTrue(freebsd.none { it.downloadable })
        assertNull(ReleaseRows.preferred(freebsd))
        assertEquals("1.5 MB", ReleaseRows.size(1_572_864))
        assertEquals("", ReleaseRows.size(0))
    }

    @Test
    fun checksumsAndAssetNames() {
        val sums = "${"ab".repeat(32)}  dovy-linux-x64.tar.gz\n${"CD".repeat(32)} *dovy-windows-x64.zip\n"
        assertEquals("ab".repeat(32), ReleaseCatalog.sha256In(sums, "dovy-linux-x64.tar.gz"))
        assertEquals("cd".repeat(32), ReleaseCatalog.sha256In(sums, "dovy-windows-x64.zip"))
        assertNull(ReleaseCatalog.sha256In(sums, "dovy-macos-arm64.tar.gz"))
        assertEquals("dovy-macos-arm64.tar.gz", ToolchainStore.assetFor("Mac OS X", "aarch64"))
        assertEquals("dovy-linux-x64.tar.gz", ToolchainStore.assetFor("Linux", "amd64"))
        assertEquals("dovy-windows-arm64.zip", ToolchainStore.assetFor("Windows 11", "arm64"))
        assertNull(ToolchainStore.assetFor("Linux", "riscv64"))
        val f = Files.createTempFile("dovy-sum", ".txt")
        Files.writeString(f, "abc")
        assertEquals("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", ToolchainStore.sha256(f))
    }

    @Test
    fun theStorePlacesListsAndRemovesToolchains() {
        val home = Files.createTempDirectory("dovy-toolchains")
        val store = ToolchainStore(home, windows = false)
        assertTrue(store.downloaded().isEmpty())
        for ((version, top) in listOf("0.2.0" to "dovy-linux-x64", "0.3.0" to null)) {
            val unpacked = Files.createTempDirectory("dovy-unpacked")
            val dir = if (top != null) Files.createDirectories(unpacked.resolve(top)) else unpacked
            Files.writeString(dir.resolve("dovy"), "#!/bin/sh\necho dovy $version\n")
            Files.writeString(dir.resolve("LICENSE"), "MIT")
            val bin = store.place(v(version), unpacked)
            assertEquals(home.resolve(version).resolve("dovy"), bin)
            assertTrue(Files.isExecutable(bin))
            assertTrue(Files.isRegularFile(home.resolve(version).resolve("LICENSE")))
        }
        Files.createDirectories(home.resolve("not-a-version"))
        Files.createDirectories(home.resolve("0.1.0")) // empty: an interrupted download
        assertEquals(listOf("0.3.0", "0.2.0"), store.downloaded().map { it.first.toString() })
        assertNotNull(store.binary(v("0.2.0")))
        assertNull(store.binary(v("0.1.0")))
        assertTrue(store.owns(home.resolve("0.2.0/dovy")))
        assertFalse(store.owns(Path.of("/usr/bin/dovy")))
        assertTrue(store.remove(v("0.2.0")))
        assertFalse(store.remove(v("0.2.0")))
        assertEquals(listOf("0.3.0"), store.downloaded().map { it.first.toString() })

        val broken = Files.createTempDirectory("dovy-unpacked")
        Files.writeString(broken.resolve("README"), "no binary")
        val e = runCatching { store.place(v("0.4.0"), broken) }.exceptionOrNull()
        assertTrue(e?.message.orEmpty().contains("does not contain dovy"))
        assertNull(store.binary(v("0.4.0")))
    }

    @Test
    fun localCheckoutsAreFoundAboveTheProject() {
        val repo = Files.createTempDirectory("dovy-checkout")
        Files.createDirectories(repo.resolve("target/release"))
        Files.writeString(repo.resolve("target/release/dovy"), "")
        val project = Files.createDirectories(repo.resolve("examples/hello"))
        assertEquals(listOf(repo.resolve("target/release/dovy").toAbsolutePath()), ToolchainStore.checkouts(project, "dovy"))
        assertTrue(ToolchainStore.checkouts(null, "dovy").isEmpty())
    }
}

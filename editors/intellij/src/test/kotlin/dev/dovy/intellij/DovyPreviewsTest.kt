// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import dev.dovy.intellij.preview.PreviewImage
import dev.dovy.intellij.preview.Previews
import java.nio.file.Files
import org.junit.Test
import kotlin.test.assertEquals

class DovyPreviewsTest {
    @Test
    fun previewsAreDrawnByDovyTestAndListedByName() {
        val dir = Files.createTempDirectory("previews")
        assertEquals(listOf("dovy", "test", "--previews", dir.toString()), Previews.command("dovy", dir))
        Files.writeString(dir.resolve("board.png"), "")
        Files.writeString(dir.resolve("board-phone-dark.png"), "")
        Files.writeString(dir.resolve("notes.txt"), "")
        assertEquals(
            listOf(
                PreviewImage("board", dir.resolve("board.png")),
                PreviewImage("board-phone-dark", dir.resolve("board-phone-dark.png")),
            ),
            Previews.images(dir),
        )
        assertEquals(emptyList(), Previews.images(dir.resolve("missing")))
    }

    @Test
    fun theProjectIsTheNearestFolderWithDovyToml() {
        val root = Files.createTempDirectory("proj")
        Files.writeString(root.resolve("dovy.toml"), "[package]\nname = \"p\"\n")
        val src = Files.createDirectories(root.resolve("src/ui"))
        assertEquals(root, Previews.projectRoot(src))
        assertEquals(null, Previews.projectRoot(Files.createTempDirectory("none")))
    }
}

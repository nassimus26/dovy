// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.openapi.actionSystem.ActionManager
import com.intellij.testFramework.fixtures.BasePlatformTestCase
import com.intellij.util.ui.UIUtil
import dev.dovy.intellij.toolchain.DovyToolchain
import dev.dovy.intellij.toolchain.ToolchainKind
import java.nio.file.Files

/** The toolchain settings inside a headless IDE: the IDE's choice, the project's own, the page and the actions. */
class DovyToolchainSettingsTest : BasePlatformTestCase() {
    override fun tearDown() {
        try {
            DovySettings.getInstance().dovyPath = ""
            DovySettings.getInstance().customToolchains = emptyList()
            DovyProjectSettings.getInstance(project).dovyPath = ""
        } finally {
            super.tearDown()
        }
    }

    fun testTheProjectsChoiceComesBeforeTheIdes() {
        val ide = Files.createTempFile("dovy-ide", "").toString()
        val own = Files.createTempFile("dovy-project", "").toString()
        DovySettings.getInstance().dovyPath = ide
        assertEquals(ide, DovySettings.dovyExecutable(project))
        DovyProjectSettings.getInstance(project).dovyPath = own
        assertEquals(own, DovySettings.dovyExecutable(project))
        assertEquals(ide, DovySettings.dovyExecutable(null))
        DovyProjectSettings.getInstance(project).dovyPath = ""
        assertEquals(ide, DovySettings.dovyExecutable(project))
    }

    fun testKnownToolchainsIncludeTheConfiguredOne() {
        val binary = System.getProperty("dovy.binary")?.takeIf { Files.isExecutable(java.nio.file.Path.of(it)) } ?: return
        DovySettings.getInstance().dovyPath = binary
        val entry = DovyToolchain.known(project).firstOrNull { it.path.toString() == binary }
        assertNotNull("the configured dovy is listed", entry)
        assertNotNull("its version is asked", entry!!.version)
        assertTrue(entry.kind == ToolchainKind.CUSTOM || entry.kind == ToolchainKind.CHECKOUT || entry.kind == ToolchainKind.PATH)
    }

    fun testTheSettingsPageAppliesBothChoices() {
        val page = DovySettingsConfigurable(project)
        val component = page.createComponent()
        assertNotNull(component)
        page.reset()
        // The list is filled in the background, then on the UI thread.
        val end = System.currentTimeMillis() + 20_000
        while (System.currentTimeMillis() < end && !page.isModified && UIUtil.findComponentsOfType(component, javax.swing.JList::class.java).none { it.model.size > 0 }) {
            UIUtil.dispatchAllInvocationEvents()
            Thread.sleep(20)
        }
        assertFalse("nothing changed yet", page.isModified)
        page.apply()
        assertEquals("", DovySettings.getInstance().dovyPath)
        assertEquals("", DovyProjectSettings.getInstance(project).dovyPath)
        page.disposeUIResources()
    }

    fun testTheActionsAreRegistered() {
        val download = ActionManager.getInstance().getAction("Dovy.DownloadToolchain")
        assertNotNull(download)
        assertEquals("Download Dovy Toolchain…", download.templatePresentation.text)
    }
}

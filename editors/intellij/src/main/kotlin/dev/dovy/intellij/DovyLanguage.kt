// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.lang.Language
import com.intellij.openapi.fileTypes.LanguageFileType
import com.intellij.openapi.util.IconLoader
import com.intellij.openapi.vfs.VirtualFile
import javax.swing.Icon

object DovyLanguage : Language("Dovy") {
    private fun readResolve(): Any = DovyLanguage
    override fun getDisplayName(): String = "Dovy"
}

object DovyIcons {
    @JvmField
    val FILE: Icon = IconLoader.getIcon("/icons/dovy.svg", DovyIcons::class.java)
}

object DovyFileType : LanguageFileType(DovyLanguage) {
    private fun readResolve(): Any = DovyFileType
    override fun getName(): String = "Dovy"
    override fun getDescription(): String = "Dovy source"
    override fun getDefaultExtension(): String = "dovy"
    override fun getIcon(): Icon = DovyIcons.FILE
}

fun VirtualFile.isDovy(): Boolean = extension == "dovy"

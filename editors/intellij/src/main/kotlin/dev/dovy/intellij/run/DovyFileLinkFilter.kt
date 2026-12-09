// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.run

import com.intellij.execution.filters.Filter
import com.intellij.execution.filters.OpenFileHyperlinkInfo
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.LocalFileSystem
import java.nio.file.Path

/**
 * Links `path/file.dovy:line:column` in the output of dovy (errors after
 * `-->`, stack traces, test failures) to the source line.
 */
class DovyFileLinkFilter(private val project: Project, private val base: Path) : Filter {
    override fun applyFilter(line: String, entireLength: Int): Filter.Result? {
        val items = mutableListOf<Filter.ResultItem>()
        val lineStart = entireLength - line.length
        for (m in PATTERN.findAll(line)) {
            val path = m.groupValues[1]
            val lineNo = m.groupValues[2].toInt() - 1
            val column = m.groupValues[3].toIntOrNull()?.minus(1) ?: 0
            val resolved = Path.of(path).let { if (it.isAbsolute) it else base.resolve(it) }.normalize()
            val file = LocalFileSystem.getInstance().findFileByNioFile(resolved) ?: continue
            val range = m.groups[0]!!.range
            items += Filter.ResultItem(
                lineStart + range.first,
                lineStart + range.last + 1,
                OpenFileHyperlinkInfo(project, file, lineNo.coerceAtLeast(0), column.coerceAtLeast(0)),
            )
        }
        return if (items.isEmpty()) null else Filter.Result(items)
    }

    companion object {
        val PATTERN = Regex("""((?:[A-Za-z]:)?[^\s:"'()<>]+\.dovy):(\d+)(?::(\d+))?""")
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

/** The widths of the columns of a recording's tables. */
object Columns {
    private const val NUMBER = 84
    private const val WHERE = 260

    /** Where is narrowed, down to [WHERE_LEAST], while the names have less than this. */
    private const val NAME = 300
    private const val WHERE_LEAST = 110

    /** The other columns are hidden while the names have less than this. */
    private const val NAME_LEAST = 220

    /**
     * The width of each of [columns] in [width], 0 for those to hide. A
     * narrow view, as beside a source, keeps the names: Where gives its room
     * first, then the shares and the own time, then all but the first number.
     */
    fun fit(width: Int, columns: List<String>): List<Int> {
        val widths = columns.associateWithTo(LinkedHashMap()) { if (it == "Where") WHERE else NUMBER }
        val name = columns.first { it in NAMES }
        widths[name] = 0
        fun left() = width - widths.values.sum()
        if ("Where" in widths && left() < NAME) {
            val narrow = WHERE - (NAME - left())
            widths["Where"] = if (narrow < WHERE_LEAST) 0 else narrow
        }
        // In the tree the own time goes before the share, which says what the total says.
        val spare = if (name == "Call") listOf("Own", "Total %") else listOf("Total %", "Own %", "Before", "Total", "Change")
        for (column in spare) if (column in widths && left() < NAME_LEAST) widths[column] = 0
        widths[name] = maxOf(left(), 0)
        return columns.map { widths.getValue(it) }
    }

    private val NAMES = setOf("Call", "Function", "Line")
}

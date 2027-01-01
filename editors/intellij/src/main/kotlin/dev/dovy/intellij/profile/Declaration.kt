// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

/**
 * Where a function of a recording is declared. A recording knows the line
 * that ran, which is in the function's body, and the function's name as the
 * compiler writes it: `Totals.add`, `List.sort<Int>`, `main.<lambda:12>`,
 * `test "adds"`. `editors/vscode/src/recording.ts` has the same rules.
 */
object Declaration {
    private val LAMBDA = Regex("<lambda:(\\d+)>$")
    private val TEST = Regex("^test \"(.*)\"$")

    /** The line (from 0) of the declaration of [name], whose line [ran] of [lines] ran; [ran] when there is none. */
    fun find(lines: List<String>, name: String, ran: Int): Int {
        LAMBDA.find(name)?.let { return (it.groupValues[1].toInt() - 1).takeIf { l -> l in lines.indices } ?: ran }
        TEST.find(name)?.let { t -> return lines.indexOfFirst { it.trimStart().startsWith("test \"${t.groupValues[1]}\"") }.takeIf { it >= 0 } ?: ran }
        val parts = withoutTypes(name).split('.')
        // What computes a `lazy let` is named as its own `init`.
        if (parts.last() == "init" && parts.size > 1) near(lines, ran, "let|const", parts[parts.size - 2])?.let { return it }
        for (kind in listOf("fun|get|set", "class|value|enum|trait", "let|const")) near(lines, ran, kind, parts.last())?.let { return it }
        return ran
    }

    /** The nearest line above [ran], or else below it, where a word of [kind] declares [name]. */
    private fun near(lines: List<String>, ran: Int, kind: String, name: String): Int? {
        // An extension names its type first: `fun List<Int>.total()`.
        val declares = Regex("(?:^|\\s)(?:$kind)\\s+(?:[\\w.]+(?:<.*>)?\\??\\.)?${Regex.escape(name)}(?!\\w)")
        val is_ = { i: Int -> !lines[i].trimStart().startsWith("//") && declares.containsMatchIn(lines[i]) }
        return (ran.coerceAtMost(lines.lastIndex) downTo 0).firstOrNull(is_) ?: (ran + 1..lines.lastIndex).firstOrNull(is_)
    }

    /** `Map.get<Int, List<Int>>` as `Map.get`. */
    private fun withoutTypes(name: String): String {
        val out = StringBuilder()
        var depth = 0
        for ((i, c) in name.withIndex()) when {
            c == '<' -> depth++
            // Not the arrow of a function's type.
            c == '>' && name.getOrNull(i - 1) != '-' -> depth--
            depth == 0 -> out.append(c)
        }
        return out.toString()
    }
}

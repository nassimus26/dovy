// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

import com.google.gson.JsonObject
import com.google.gson.JsonParser
import java.util.Locale
import kotlin.math.abs

/** Whose code a frame is: the project's or a package's, the library's, or not Dovy's. */
enum class Origin(val title: String) {
    PROJECT("Your code and packages"),
    LIBRARY("Dovy's library"),
    NATIVE("Runtime, C and the system"),
}

/** One function on a stack, and the line it was at: `src/main.dovy:12`, or empty. */
data class Frame(val name: String, val place: String) {
    val origin: Origin
        get() = when {
            place.isEmpty() -> Origin.NATIVE
            place.startsWith("<") -> Origin.LIBRARY
            else -> Origin.PROJECT
        }
}

/** A stack, innermost frame first, and what it weighs in its graph's unit. */
class Stack(val amount: Long, val frames: List<Frame>)

/** One measure of a recording: processor time, bytes allocated, bytes still live… */
class Graph(val name: String, val unit: String, val total: Long, val stacks: List<Stack>, private val hz: Int) {
    /** [amount] as a person reads it: a time or a size. Samples become the time they stand for. */
    fun show(amount: Long): String = when (unit) {
        "bytes" -> size(amount)
        "nanoseconds" -> duration(amount)
        else -> if (hz > 0) duration(amount * 1_000_000_000L / hz) else "$amount"
    }

    fun share(amount: Long): Double = if (total > 0) 100.0 * amount / total else 0.0

    /** The same stacks with the project's frames alone: a caller takes over what the library did for it. */
    fun projectOnly(): Graph = Graph(
        name, unit, total,
        stacks.map { s ->
            val own = s.frames.filter { it.origin == Origin.PROJECT }
            Stack(s.amount, own.ifEmpty { listOf(Frame("(outside your code)", "")) })
        },
        hz,
    )

    /** The call tree, from the outermost function in. */
    fun tree(): CallNode {
        val root = CallNode("all", null)
        for (s in stacks) {
            root.total += s.amount
            var at = root
            for (f in s.frames.asReversed()) {
                at = at.child(f.name)
                at.visit(f.place, s.amount)
            }
            at.own += s.amount
        }
        root.sort()
        return root
    }

    /** What each [key] of a frame took itself and with what it called; an empty key counts for nothing. */
    fun shares(key: (Frame) -> String): List<Share> {
        val rows = LinkedHashMap<String, Share>()
        for (s in stacks) {
            val seen = HashSet<String>()
            s.frames.forEachIndexed { i, f ->
                val k = key(f)
                if (k.isEmpty()) return@forEachIndexed
                val row = rows.getOrPut(k) { Share(k) }
                if (i == 0) row.own += s.amount
                // A recursive function counts once in a stack.
                if (seen.add(k)) {
                    row.total += s.amount
                    row.add(f.place, s.amount)
                }
            }
        }
        return rows.values.sortedWith(compareByDescending<Share> { it.own }.thenByDescending { it.total }.thenBy { it.name })
    }

    companion object {
        fun duration(nanos: Long): String = when {
            nanos < 1_000 -> "$nanos ns"
            nanos < 1_000_000 -> String.format(Locale.ROOT, "%.1f µs", nanos / 1e3)
            nanos < 1_000_000_000 -> String.format(Locale.ROOT, "%.1f ms", nanos / 1e6)
            else -> String.format(Locale.ROOT, "%.2f s", nanos / 1e9)
        }

        fun size(bytes: Long): String {
            if (bytes < 1024) return "$bytes B"
            var v = bytes / 1024.0
            var unit = "KiB"
            for (next in listOf("MiB", "GiB", "TiB")) {
                if (v < 1024) break
                v /= 1024
                unit = next
            }
            return String.format(Locale.ROOT, "%.1f %s", v, unit)
        }
    }
}

/** Something seen at several lines: the one that weighs most stands for it. */
abstract class Placed(val name: String) {
    private val places = HashMap<String, Long>()
    var total: Long = 0
    var own: Long = 0

    val place: String get() = places.entries.maxWithOrNull(compareBy({ it.value }, { it.key }))?.key ?: ""
    val origin: Origin get() = Frame(name, place).origin

    fun add(place: String, amount: Long) {
        if (place.isNotEmpty()) places.merge(place, amount, Long::plus)
    }
}

/** A row of the functions or of the lines. */
class Share(name: String) : Placed(name) {
    /** The share in the recording compared with, in percent of its total; null when there is none. */
    var before: Double? = null
}

/** A function called from its parent's, with all the calls made there together. */
class CallNode(name: String, val parent: CallNode?) : Placed(name) {
    private val byName = LinkedHashMap<String, CallNode>()
    var children: List<CallNode> = emptyList()
        private set

    fun child(name: String): CallNode = byName.getOrPut(name) { CallNode(name, this) }

    fun visit(place: String, amount: Long) {
        total += amount
        add(place, amount)
    }

    fun sort() {
        children = byName.values.sortedWith(compareByDescending<CallNode> { it.total }.thenBy { it.name })
        children.forEach { it.sort() }
    }
}

/** What a `.dovyrec` file holds, as `dovy profile export --format json` gives it. */
class Recording(
    val kind: String,
    /** `release/llvm/0.6.0`, empty in a file that does not say. */
    val build: String,
    val nanos: Long,
    val samples: Long,
    val lost: Long,
    val hz: Int,
    val graphs: List<Graph>,
) {
    val title: String get() = ProfileKind.of(kind)?.title ?: if (kind == "flight") "Flight recorder" else kind

    /** The line above the graph: what was measured, for how long, and of which build. */
    fun summary(): String {
        val parts = mutableListOf(title)
        parts += when (kind) {
            "memory" -> "$samples allocations recorded in ${Graph.duration(nanos)}"
            "locks" -> "$samples waits in ${Graph.duration(nanos)}"
            else -> "$samples samples in ${Graph.duration(nanos)}" + if (hz > 0) ", $hz a second" else ""
        }
        if (lost > 0) parts += "$lost of them without room for their stacks"
        buildTitle()?.let { parts += it }
        return parts.joinToString(" · ")
    }

    /** Which build was measured. */
    fun buildTitle(): String? {
        val words = build.split("/")
        if (words.size != 3) return null
        val what = if (words[0] == "release") "release build" else "dev build, not optimized"
        return "$what (${words[1]}, Dovy ${words[2]})"
    }

    /** Nothing was seen: the program ended before the first sample, or never waited or allocated. */
    val isEmpty: Boolean get() = graphs.all { it.stacks.isEmpty() }

    companion object {
        /** Reads [json]; an [IllegalArgumentException] when it is not a recording. */
        fun parse(json: String): Recording {
            try {
                val o = JsonParser.parseString(json).asJsonObject
                require(o.int("version") == 1) { "a newer Dovy wrote it: update the plugin" }
                val frames = o.getAsJsonArray("frames").map { Frame(it.asJsonArray[0].asString, it.asJsonArray[1].asString) }
                val hz = o.int("hz")
                val graphs = o.getAsJsonArray("graphs").map { it.asJsonObject }.map { g ->
                    val stacks = g.getAsJsonArray("stacks").map { it.asJsonArray }.map { s ->
                        Stack(s[0].asLong, (1 until s.size()).map { i -> frames[s[i].asInt] })
                    }
                    Graph(g["name"].asString, g["unit"].asString, g["total"].asLong, stacks, hz)
                }
                return Recording(
                    o["kind"].asString, o["build"].asString, o["nanos"].asLong, o["samples"].asLong, o["lost"].asLong, hz, graphs,
                )
            } catch (e: IllegalArgumentException) {
                throw e
            } catch (e: RuntimeException) {
                throw IllegalArgumentException("`dovy profile export` gave an answer this plugin does not read: ${e.message}", e)
            }
        }

        private fun JsonObject.int(name: String): Int = get(name)?.asInt ?: 0

        /**
         * The rows of [now] with each one's share in [before], those that are gone included, the
         * largest change first. Shares, not times: the two programs may have run for different times.
         */
        fun compare(now: Graph, before: Graph, key: (Frame) -> String): List<Share> {
            val old = before.shares(key).associateBy { it.name }
            val rows = now.shares(key)
            rows.forEach { it.before = before.share(old[it.name]?.own ?: 0) }
            val names = rows.mapTo(HashSet()) { it.name }
            val gone = old.values.filter { it.name !in names }.map { o ->
                Share(o.name).apply {
                    add(o.place, 1)
                    this.before = before.share(o.own)
                }
            }
            return (rows + gone).sortedByDescending { abs(now.share(it.own) - (it.before ?: 0.0)) }
        }
    }
}

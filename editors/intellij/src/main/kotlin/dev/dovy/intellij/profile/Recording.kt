// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

import com.google.gson.JsonObject
import com.google.gson.JsonParser
import java.util.Locale

/** Whose code a frame is: the project's or a package's, the library's, or not Dovy's. */
enum class Origin(val title: String) {
    PROJECT("Your code and packages"),
    LIBRARY("Dovy's library"),
    NATIVE("Runtime, C and the system"),
}

/** A function or a line, where it is (`src/main.dovy:12`, or empty), and what it took itself and with what it called. */
open class Placed(val name: String, val place: String, val origin: Origin, val own: Long, val total: Long)

/** A row of the functions or of the lines. */
class Share(
    name: String, place: String, origin: Origin, own: Long, total: Long,
    /** The share in the recording compared with, in percent of its total; null when there is none. */
    val before: Double?,
) : Placed(name, place, origin, own, total)

/** A function called from its parent's, with all the calls made there together, the longest first. */
class CallNode(name: String, place: String, origin: Origin, own: Long, total: Long, val parent: CallNode?) :
    Placed(name, place, origin, own, total) {
    val children: List<CallNode> get() = calls
    private val calls = mutableListOf<CallNode>()

    init {
        parent?.calls?.add(this)
    }
}

/** What is shown of a graph: with all its frames, or with the project's alone. */
class Side(val root: CallNode, val functions: List<Share>, val lines: List<Share>)

/** One measure of a recording: processor time, bytes allocated, bytes still live… */
class Graph(val name: String, private val unit: String, val total: Long, val all: Side, val own: Side) {
    /** [amount] as a person reads it: a time or a size. */
    fun show(amount: Long): String = when (unit) {
        "bytes" -> size(amount)
        "nanoseconds" -> duration(amount)
        else -> "$amount"
    }

    fun share(amount: Long): Double = if (total > 0) 100.0 * amount / total else 0.0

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

/** What a `.dovyrec` file holds, worked out by `dovy profile export --format json`: this only reads it. */
class Recording(
    val kind: String,
    /** The line above the graph: what was measured, for how long, and of which build. */
    val summary: String,
    val nanos: Long,
    /** Whether the rows have their share in another recording. */
    val compared: Boolean,
    /** Nothing was seen: the program ended before the first sample, or never waited or allocated. */
    val isEmpty: Boolean,
    val graphs: List<Graph>,
) {
    companion object {
        /** Reads [json]; an [IllegalArgumentException] when it is not a recording. */
        fun parse(json: String): Recording {
            try {
                val o = JsonParser.parseString(json).asJsonObject
                require(o["version"].asInt == 1) { "a newer Dovy wrote it: update the plugin" }
                val graphs = o.objects("graphs").map { g ->
                    Graph(
                        g["name"].asString, g["unit"].asString, g["total"].asLong,
                        side(g.getAsJsonObject("all")), side(g.getAsJsonObject("own")),
                    )
                }
                return Recording(
                    o["kind"].asString, o["summary"].asString, o["nanos"].asLong, o["compared"].asBoolean, o["empty"].asBoolean, graphs,
                )
            } catch (e: IllegalArgumentException) {
                throw e
            } catch (e: RuntimeException) {
                throw IllegalArgumentException("`dovy profile export` gave an answer this plugin does not read: ${e.message}", e)
            }
        }

        private fun JsonObject.objects(name: String): List<JsonObject> = getAsJsonArray(name).map { it.asJsonObject }

        private fun JsonObject.origin(): Origin = Origin.valueOf(this["origin"].asString.uppercase(Locale.ROOT))

        /** The calls come each after the one that made it, whose number is its `parent`. */
        private fun side(o: JsonObject): Side {
            val calls = mutableListOf<CallNode>()
            for (c in o.objects("calls")) {
                calls += CallNode(
                    c["name"].asString, c["place"].asString, c.origin(), c["own"].asLong, c["total"].asLong, calls.getOrNull(c["parent"].asInt),
                )
            }
            fun rows(name: String) = o.objects(name).map { r ->
                Share(r["name"].asString, r["place"].asString, r.origin(), r["own"].asLong, r["total"].asLong, r["before"]?.asDouble)
            }
            return Side(calls.first(), rows("functions"), rows("lines"))
        }
    }
}

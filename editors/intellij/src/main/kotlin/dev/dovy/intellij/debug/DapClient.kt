// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.debug

import com.google.gson.JsonArray
import com.google.gson.JsonElement
import com.google.gson.JsonObject
import com.google.gson.JsonParser
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.nio.charset.StandardCharsets
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

class DapException(message: String) : Exception(message)

/**
 * A client of the Debug Adapter Protocol over a pair of streams: requests
 * answered by futures, events given to [onEvent], and requests from the
 * adapter refused (none of the reverse requests is announced as
 * supported). It depends on nothing of the IDE, so it is tested against
 * `dovy dap` directly.
 */
class DapClient(
    input: InputStream,
    private val output: OutputStream,
    private val onEvent: (event: String, body: JsonObject) -> Unit,
    private val onClosed: () -> Unit = {},
) : AutoCloseable {
    private val seq = AtomicInteger(1)
    private val pending = ConcurrentHashMap<Int, Pair<String, CompletableFuture<JsonObject>>>()
    private val input = BufferedInputStream(input)
    private val reader = Thread(::readLoop, "Dovy DAP reader").apply { isDaemon = true }

    @Volatile
    private var closed = false

    fun start(): DapClient {
        reader.start()
        return this
    }

    /** Sends a request; the future completes with the response's body, or fails with its message. */
    fun request(command: String, arguments: JsonObject? = null): CompletableFuture<JsonObject> {
        val id = seq.getAndIncrement()
        val future = CompletableFuture<JsonObject>()
        if (closed) {
            future.completeExceptionally(DapException("the debug adapter has stopped"))
            return future
        }
        pending[id] = command to future
        val message = JsonObject().apply {
            addProperty("seq", id)
            addProperty("type", "request")
            addProperty("command", command)
            if (arguments != null) add("arguments", arguments)
        }
        try {
            send(message)
        } catch (e: IOException) {
            pending.remove(id)
            future.completeExceptionally(DapException("the debug adapter has stopped: ${e.message}"))
        }
        return future
    }

    @Synchronized
    private fun send(message: JsonObject) {
        val body = message.toString().toByteArray(StandardCharsets.UTF_8)
        output.write("Content-Length: ${body.size}\r\n\r\n".toByteArray(StandardCharsets.US_ASCII))
        output.write(body)
        output.flush()
    }

    private fun readLoop() {
        try {
            while (true) {
                val message = readMessage() ?: break
                dispatch(message)
            }
        } catch (_: IOException) {
        } finally {
            closed = true
            for ((_, p) in pending) p.second.completeExceptionally(DapException("the debug adapter has stopped"))
            pending.clear()
            onClosed()
        }
    }

    private fun dispatch(message: JsonObject) {
        when (message.str("type")) {
            "response" -> {
                val id = message.get("request_seq")?.asInt ?: return
                val (_, future) = pending.remove(id) ?: return
                if (message.get("success")?.asBoolean == true) {
                    future.complete(message.obj("body") ?: JsonObject())
                } else {
                    val detail = message.obj("body")?.obj("error")?.str("format")
                    future.completeExceptionally(DapException(message.str("message") ?: detail ?: "request failed"))
                }
            }
            "event" -> onEvent(message.str("event") ?: "", message.obj("body") ?: JsonObject())
            "request" -> {
                val reply = JsonObject().apply {
                    addProperty("seq", seq.getAndIncrement())
                    addProperty("type", "response")
                    addProperty("request_seq", message.get("seq")?.asInt ?: 0)
                    addProperty("command", message.str("command"))
                    addProperty("success", false)
                    addProperty("message", "not supported by this client")
                }
                try {
                    send(reply)
                } catch (_: IOException) {
                }
            }
        }
    }

    private fun readMessage(): JsonObject? {
        var length = -1
        while (true) {
            val line = readLine() ?: return null
            if (line.isEmpty()) {
                if (length >= 0) break
                continue
            }
            val colon = line.indexOf(':')
            if (colon > 0 && line.substring(0, colon).trim().equals("Content-Length", ignoreCase = true)) {
                length = line.substring(colon + 1).trim().toInt()
            }
        }
        val body = ByteArray(length)
        var read = 0
        while (read < length) {
            val n = input.read(body, read, length - read)
            if (n < 0) return null
            read += n
        }
        return JsonParser.parseString(String(body, StandardCharsets.UTF_8)).asJsonObject
    }

    private fun readLine(): String? {
        val bytes = ByteArrayOutputStream()
        while (true) {
            val b = input.read()
            if (b < 0) return if (bytes.size() == 0) null else bytes.toString(StandardCharsets.US_ASCII)
            if (b == '\n'.code) return bytes.toString(StandardCharsets.US_ASCII).trimEnd('\r')
            bytes.write(b)
        }
    }

    override fun close() {
        closed = true
        try {
            output.close()
        } catch (_: IOException) {
        }
    }
}

fun JsonObject.str(key: String): String? = get(key)?.takeIf { it.isJsonPrimitive }?.asString
fun JsonObject.int(key: String): Int? = get(key)?.takeIf { it.isJsonPrimitive }?.asInt
fun JsonObject.obj(key: String): JsonObject? = get(key)?.takeIf { it.isJsonObject }?.asJsonObject
fun JsonObject.arr(key: String): List<JsonObject> =
    get(key)?.takeIf { it.isJsonArray }?.asJsonArray?.filter(JsonElement::isJsonObject)?.map { it.asJsonObject } ?: emptyList()

fun jsonOf(vararg pairs: Pair<String, Any?>): JsonObject = JsonObject().apply {
    for ((k, v) in pairs) {
        when (v) {
            null -> {}
            is String -> addProperty(k, v)
            is Number -> addProperty(k, v)
            is Boolean -> addProperty(k, v)
            is JsonElement -> add(k, v)
            is Map<*, *> -> add(k, JsonObject().apply { v.forEach { (mk, mv) -> addProperty(mk.toString(), mv.toString()) } })
            is Iterable<*> -> add(k, JsonArray().apply {
                v.forEach {
                    when (it) {
                        is JsonElement -> add(it)
                        is Number -> add(it)
                        else -> add(it.toString())
                    }
                }
            })
            else -> addProperty(k, v.toString())
        }
    }
}

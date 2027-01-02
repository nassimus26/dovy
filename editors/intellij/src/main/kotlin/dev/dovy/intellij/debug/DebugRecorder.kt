// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.debug

import com.google.gson.JsonObject
import java.nio.file.Path
import java.util.concurrent.CompletableFuture

/** A recording of the debugged program: its file, and when the program was built, in milliseconds since 1970. */
class DebugRecording(val file: Path, val built: Long?)

/**
 * The profilers of `dovy dap` (chapter 20.9): what an adapter says it can
 * record, and the requests that start and stop it. Only an adapter that
 * says so is asked: another gives the requests to lldb-dap, which ends at
 * one it does not know. Like [DapClient] it needs nothing of the IDE.
 */
class DebugRecorder(
    private val client: DapClient,
    /** A recording to show; not on any particular thread. */
    private val onRecording: (DebugRecording) -> Unit,
    /** What went wrong, for the user. */
    private val onProblem: (String) -> Unit,
) {
    enum class State { UNABLE, IDLE, STARTING, RECORDING, STOPPING }

    @Volatile
    var state: State = State.UNABLE
        private set

    /** What can be recorded, as `dovy profile` names it. */
    @Volatile
    var kinds: List<String> = emptyList()
        private set

    /** Reads what the adapter can, from its answer to `initialize`. */
    fun initialized(capabilities: JsonObject) {
        kinds = capabilities.get("dovyProfileKinds")?.takeIf { it.isJsonArray }?.asJsonArray?.map { it.asString }.orEmpty()
        state = if (kinds.isEmpty()) State.UNABLE else State.IDLE
    }

    fun start(kind: String): CompletableFuture<*> {
        synchronized(this) {
            if (state != State.IDLE) return CompletableFuture.completedFuture(null)
            state = State.STARTING
        }
        return client.request("dovy/startProfile", jsonOf("kind" to kind)).handle { _, e ->
            state = if (e == null) State.RECORDING else State.IDLE
            if (e != null) onProblem(said(e))
        }
    }

    fun stop(): CompletableFuture<*> {
        synchronized(this) {
            if (state != State.RECORDING) return CompletableFuture.completedFuture(null)
            state = State.STOPPING
        }
        return client.request("dovy/stopProfile").handle { body, e ->
            if (e == null) {
                state = State.IDLE
                body.str("path")?.let { onRecording(DebugRecording(Path.of(it), body.get("built")?.asLong)) }
            } else {
                // Refused while the program is stopped: the recording goes
                // on. One that is lost is told by an event.
                synchronized(this) { if (state == State.STOPPING) state = State.RECORDING }
                onProblem(said(e))
            }
        }
    }

    /** The adapter's event `dovy/profile`. */
    fun told(body: JsonObject) {
        when (body.str("state")) {
            "lost" -> {
                state = State.IDLE
                onProblem("Nothing was kept of the recording: ${body.str("message") ?: "it was lost"}.")
            }
            // Asked to stop while the program was stopped: it was read once the program went on.
            "ended" -> stop()
        }
    }

    private fun said(e: Throwable): String = (e.cause ?: e).message ?: e.toString()
}

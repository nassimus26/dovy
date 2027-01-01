# Transactions and scripts

Dovy-Cache runs several commands as one step in three ways: Redis's transactions, `MULTI` and `EXEC` with optimistic `WATCH`; Lua scripts, as Redis runs them; and scripts written as Dovy functions.

> **Works today**, on one node and in a cluster: `MULTI`, `EXEC`, `DISCARD`, `WATCH`; Lua with `EVAL`, `EVALSHA`, `EVAL_RO`, `SCRIPT` and libraries loaded with `FUNCTION LOAD` and called with `FCALL`; Dovy functions called with `FCALL`.

## MULTI, EXEC and WATCH

As in Redis:

- `MULTI` starts queuing commands; `EXEC` runs them one after the other with no other client's command in between, and `DISCARD` drops them.
- `WATCH key ...` before `MULTI` makes `EXEC` fail (it returns a null reply) when another client changed a watched key in the meantime, so a read, compute and write cycle can be retried.
- A command that fails at run time inside `EXEC` does not undo the others. This is Redis's rule, kept so that clients behave the same; a cache needing all-or-nothing writes across data types should use a script.

In a cluster, every key of a transaction must hash to the same slot, as in Redis Cluster; hash tags (`{user42}:cart`, `{user42}:profile`) put related keys in one slot.

## Lua scripts

Dovy-Cache runs Redis's Lua scripts unchanged, on a Lua 5.1 interpreter written in Dovy (`products/cache/lua`, package `dovylua`), so a client's existing scripts, and libraries such as redis-py's `Lock`, work as they do on Redis:

- `EVAL script numkeys key... arg...`, `EVALSHA sha1 ...` and their read-only forms `EVAL_RO` and `EVALSHA_RO`; `SCRIPT LOAD`, `EXISTS` and `FLUSH`. A script sees `KEYS` and `ARGV`, and the server through `redis.call` and `redis.pcall`, with Redis's conversions of replies both ways (`redis.setresp(3)` included), `redis.error_reply`, `redis.status_reply`, `redis.sha1hex` and `redis.log`.
- The libraries Redis gives scripts: Lua's base library, `string` (with Lua's patterns), `table` and `math`, and `cjson`, `cmsgpack` and `bit`. Globals and the libraries' tables are read-only, as in Redis 7, so a script leaves nothing behind for the next one, and `math.random` gives the same numbers on every run.
- Libraries of functions: `FUNCTION LOAD "#!lua name=mylib ..."` with `redis.register_function` (flags such as `no-writes`), called with `FCALL` and `FCALL_RO`; `FUNCTION LIST`, `DELETE`, `FLUSH`, `STATS`, `DUMP` and `RESTORE`.
- A script runs alone, under the store's lock, as in Redis; a script that fails keeps the writes it made before failing, as in Redis. Errors read as Redis's do, with the script and the line.
- In a cluster, a script that may write goes through its group's Raft log and runs on every replica, the same way, with the same time; `EVALSHA` goes into the log as `EVAL` with its body, so a replica needs no script cache. Its keys must share a slot.

Not yet: `SCRIPT KILL` and `FUNCTION KILL` (a script runs until it ends), `SCRIPT DEBUG`, and Lua's `os` and `struct` libraries.

## Scripts as Dovy functions

Dovy-Cache also runs Dovy functions as scripts: compiled, type-checked, and loaded into the server as a library.

Today a script is a Dovy function given to the server when a program starts it. It runs the server's own commands through `call` and returns a reply; an `Err` undoes every write it made:

```kotlin dovy preview
import dovycache.*

// Moves `amount` between two counters, refusing to go below zero.
fun transfer(call: ScriptCall): Result<Reply, ScriptError> {
    let amount = parseInt(call.arg(0)) ?? return Err(ScriptError("amount is not an integer"))
    _ = call.call(["DECRBY".bytes(), call.key(0), call.arg(0)])
    let left = match call.call(["GET".bytes(), call.key(0)]) {
        Bulk(b) -> parseInt(b) ?? 0
        else -> 0
    }
    if left < 0 {
        return Err(ScriptError("insufficient"))
    }
    _ = call.call(["INCRBY".bytes(), call.key(1), "$amount".bytes()])
    return Ok(Reply.Integer(left))
}

fun main() {
    let server = CacheServer.start(CacheOptions(port = 6379, scripts = [CacheScript("transfer", "bank", false, transfer)])).ok() ?? fail("cannot start")
    print("listening on ${server.port}")
    sleep(1h)
}
```

`FUNCTION LIST` shows the scripts; `redis-cli fcall transfer 2 a b 30` runs one. The typed form below, loaded from a file with `FUNCTION LOAD`, comes next:

```kotlin dovy preview
import cachescript.*

// Moves `amount` from one counter to another, never below zero.
@Script
fun transfer(keys: Keys<2>, amount: Int): Result<Int, ScriptError> {
    let from = keys[0].getInt() ?? 0
    if from < amount {
        return Err(ScriptError("insufficient"))
    }
    keys[0].set(from - amount)
    keys[1].incrBy(amount)
    return Ok(from - amount)
}
```

```sh
dovy-cache-cli function load transfer.dovy
redis-cli fcall transfer 2 {acct}:a {acct}:b 30
```

- A script runs alone on its keys' slot, as Lua scripts do: nothing else touches those keys until it returns. A script that returns `Err` has its writes undone, which Lua scripts do not offer.
- The keys a script touches are declared by its parameters, so the server checks in a cluster that they share a slot before running it.
- A script has a time budget; past it, the script is stopped and its writes undone.
- A Dovy function and a Lua function cannot share a name; `FUNCTION LIST` shows both, with engines `DOVY` and `LUA`.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.

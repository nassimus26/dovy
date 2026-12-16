# Transactions and scripts

Dovy-Cache runs several commands as one step in two ways: Redis's transactions, `MULTI` and `EXEC` with optimistic `WATCH`, and scripts, which are Dovy functions instead of Lua.

> **Works on one node today** (`cache/core`): `MULTI`, `EXEC`, `DISCARD`, `WATCH` and scripts called with `FCALL`. Slots and the cluster rules below come with the cluster.

## MULTI, EXEC and WATCH

As in Redis:

- `MULTI` starts queuing commands; `EXEC` runs them one after the other with no other client's command in between, and `DISCARD` drops them.
- `WATCH key ...` before `MULTI` makes `EXEC` fail (it returns a null reply) when another client changed a watched key in the meantime, so a read, compute and write cycle can be retried.
- A command that fails at run time inside `EXEC` does not undo the others. This is Redis's rule, kept so that clients behave the same; a cache needing all-or-nothing writes across data types should use a script.

In a cluster, every key of a transaction must hash to the same slot, as in Redis Cluster; hash tags (`{user42}:cart`, `{user42}:profile`) put related keys in one slot.

## Scripts as Dovy functions

Redis runs Lua scripts with `EVAL` and functions with `FCALL`. Dovy-Cache runs Dovy functions: compiled, type-checked, and loaded into the server as a library.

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
- `EVAL` with Lua source is refused with an error that names `FUNCTION LOAD`: Dovy-Cache does not embed a Lua interpreter.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.

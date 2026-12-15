# Transactions and scripts

Dovy-Cache runs several commands as one step in two ways: Redis's transactions, `MULTI` and `EXEC` with optimistic `WATCH`, and scripts, which are Dovy functions instead of Lua.

> **Planned.** Both are specified for the server and not built yet.

## MULTI, EXEC and WATCH

As in Redis:

- `MULTI` starts queuing commands; `EXEC` runs them one after the other with no other client's command in between, and `DISCARD` drops them.
- `WATCH key ...` before `MULTI` makes `EXEC` fail (it returns a null reply) when another client changed a watched key in the meantime, so a read, compute and write cycle can be retried.
- A command that fails at run time inside `EXEC` does not undo the others. This is Redis's rule, kept so that clients behave the same; a cache needing all-or-nothing writes across data types should use a script.

In a cluster, every key of a transaction must hash to the same slot, as in Redis Cluster; hash tags (`{user42}:cart`, `{user42}:profile`) put related keys in one slot.

## Scripts as Dovy functions

Redis runs Lua scripts with `EVAL` and functions with `FCALL`. Dovy-Cache runs Dovy functions: compiled, type-checked, and loaded into the server as a library.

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

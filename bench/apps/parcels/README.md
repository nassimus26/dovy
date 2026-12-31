# parcels

One day of a delivery company, written to use nearly every part of a language
in one program. The same nine steps run in all twelve languages, print the
same results, and give their own time on the error output.

| Step | What it does | What it shows |
|---|---|---|
| `write` | Orders as lines of text, one in ten damaged | Text, numbers |
| `parse` | Lines back into values, the damaged ones counted by cause | Parsing, errors |
| `group` | Totals per customer, zone, lane and word | Maps, sets, generics |
| `price` | Eight tariffs of rules and chained promotions | Objects, closures |
| `sort` | Parcels, names, and the heaviest with a heap written by hand | Sorting, generics |
| `index` | A search tree of linked nodes, filled, searched, half removed | Memory |
| `route` | A tour for every hundred parcels, on four threads | Threads, floats |
| `track` | One light task per parcel, a lock per depot, a channel | Tasks, locks, channels |
| `report` | A tree of values to a JSON file, read back and checked | Variants, files |

## What every language keeps

- The same algorithms: the nearest stop then 2-opt in `route`, an unbalanced
  tree in `index`, a binary heap written in the program in `sort`.
- One allocation per tree node, freed on its own when it is removed. Where a
  collector frees memory, it does.
- Rules and promotions chosen while the program runs, never known to the
  compiler. Languages without closures use a structure or a variant.
- JSON written and read by the program, not by a library.
- Errors as the language usually gives them: values, or exceptions.

The rest is free, and each version uses the best its language has.

## Where the languages differ

| Language | Threads in `route` | Tasks in `track` |
|---|---|---|
| Dovy | Fibers on every core | Fibers |
| C | Threads | None: one thread per core |
| Rust | Threads | [tokio](https://tokio.rs) tasks |
| Go | Goroutines | Goroutines |
| Zig | Threads | None: concurrent jobs of `std.Io`, which run on threads |
| Mk | Tasks on every core | Tasks |
| Blood | Tasks on every core | Tasks |
| Java | Threads | Virtual threads |
| C# | Threads | `Task` |
| JavaScript | Workers on shared memory | Async functions, one core |
| PHP | Processes | Fibers, one core |
| Python | Processes | asyncio, one core |

Rust takes two crates that most programs use, `tokio` and `rustc-hash`. No
other version needs anything outside its language's own library.

## Run it

```
python3 bench/compare.py --only parcels
```

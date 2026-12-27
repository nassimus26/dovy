# 28. Short versions

## Intro

Which collection to choose, what each operation costs, and how to process data as it arrives.

## 28.1

- A collection is a value: a copy never changes when the original does.
- You can change a list while you loop over it: the loop goes through the list as it was at the start.
- The cost of each operation is a guarantee.

## 28.2

Write a function for a trait, and it accepts every collection that has it:

| Trait | What you can do |
|---|---|
| `Iterable<T>` | Go through the elements, `map`, `filter` |
| `Collection<T>` | Ask for `count` and `isEmpty` |
| `Indexed<T>` | Read by position |
| `Growable<T>` | Add and remove |

## 28.3

| You want | Use |
|---|---|
| A list | `List` |
| Adding and removing at both ends | `Deque` |
| No duplicates | `Set` |
| Finding a value by its key | `Map` |
| Keys kept in order | `SortedMap` |
| Always the smallest or the largest | `PriorityQueue` |

`List` and `Map` answer most needs. Access by position or by key takes the same time whatever the size.

## 28.4

An ordinary collection belongs to one fiber at a time. When several fibers must change the same one, use a thread-safe collection:

{example}

## Guarantees

Reading takes no lock. Some writes take a very short lock on a small part of the collection.

## The types

| Type | For |
|---|---|
| `ConcurrentMap`, `ConcurrentSet` | Finding by key |
| `ConcurrentSortedMap`, `ConcurrentSortedSet` | Keys kept in order |
| `ConcurrentQueue` | Passing elements from one fiber to another |

## Atomics

`Atomic<T>` holds one value that several fibers can read and change safely, such as a counter.

## 28.5

Chain the operations. The compiler turns the chain into a single loop, with no list in between:

```kotlin dovy
value Order(pub customer: String, pub total: Int, pub paid: Bool)

fun main() {
    let orders = [
        Order("Ada", 30, true),
        Order("Alan", 20, false),
        Order("Ada", 12, true),
    ]
    let revenue = orders
        .filter { it.paid }
        .map { it.total }
        .sum()
    print(revenue)
}
```

```text
42
```

## 28.6

A `Seq<T>` gives its elements one by one, when they are asked for. It can read a huge file without loading it all.

- Nothing runs until something asks for the elements.
- The same `map` and `filter` work on a list, a file or the network.
- When reading can fail, the error is part of the type.

## 28.7

Run several steps of a pipeline at the same time:

{example}

| Operation | Effect |
|---|---|
| `buffer(n)` | Prepares up to `n` elements ahead |
| `mapConcurrent(n)` | Up to `n` calls at the same time |
| `merge(other)` | Mixes several sources as they arrive |
| `batch(size, maxWait)` | Groups the elements |

## 28.8

Send values to all those who listen:

{example}

- `Broadcast` delivers every value.
- `Signal` holds the current value, and tells when it changes.

## 28.9

`parallel()` shares the work between all the cores. The order of the results is kept:

{example}

## 28.10

Files, network, HTTP and databases are all read as a `Seq`, with the same operations:

{example}

## 28.11

The goals: collections within 10% of the fastest ones in C++ and Rust, and a chain of operations within 5% of the loop you would write by hand.

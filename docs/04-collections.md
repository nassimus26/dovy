# Collections

This guide is for choosing and using Dovy's collections. [Chapter 28](../spec/28-collections-and-streams.md) of the specification is the normative text: it states each cost as a guarantee. This page explains how the pieces fit, which collection to pick, and what changes when several fibers share one.

## 1. Two ideas first

**A collection is a value.** `List`, `Map`, `Set` and every other plain collection are copied when assigned or passed, and the copy is free: the storage is shared until one side changes, and only then copied (copy-on-write). So `let` is a read-only collection and `var` is a mutable one, with no separate "immutable list" type:

```kotlin dovy
var todo = ["write", "test"]
let saved = todo          // O(1): shares the storage
todo.add("ship")          // copies once, because `saved` still shares it
print(saved)              // [write, test]
```

**One trait tree describes what a collection can do.** Functions say what they need with a trait, and accept every collection that has it, plain or thread-safe.

## 2. The trait tree

```text
Iterable<T>                       for x in c
└─ Collection<T>                  count, isEmpty
   │  └─ MutableCollection<T>     clear()
   ├─ Indexed<T>                  c[i], first, last                           lists
   │  └─ MutableIndexed<T>        c[i] = x, add, removeLast
   ├─ Distinct<T>                 contains                                    sets
   │  ├─ MutableDistinct<T>       add, remove
   │  └─ SortedDistinct<T>        first, last, floor, ceiling, lower, higher
   │     └─ MutableSortedDistinct<T>   pollFirst, pollLast
   ├─ Keyed<K, V>                 m[k], containsKey, keys, values             maps
   │  ├─ MutableKeyed<K, V>       m[k] = v, remove
   │  │  └─ ConcurrentKeyed<K, V> putIfAbsent, getOrPut (atomic)
   │  └─ SortedKeyed<K, V>        first, last, firstKey, lastKey, floor, ceiling, lower, higher
   │     └─ MutableSortedKeyed<K, V>   pollFirst, pollLast
   └─ Queue<T>                    peek, offer, pop                            queues
      └─ DoubleEnded<T>           first, last, addFirst, addLast, removeFirst, removeLast
```

Each mutable trait extends its read-only one and `MutableCollection`, so a `MutableIndexed<T>` is also an `Indexed<T>`, a `Collection<T>` and an `Iterable<T>`. A queue is always mutable, since taking elements out is what it is for.

Who implements what:

| Trait | Plain collections | Thread-safe collections (`sync`) |
|---|---|---|
| `MutableIndexed` | `List`, `Deque`, `SmallList`, `PersistentList` | `CopyOnWriteList` |
| `Indexed` only | `Array` (fixed size) | |
| `MutableDistinct` | `Set`, `BitSet`, `EnumSet`, `IdentitySet`, `PersistentSet` | `ConcurrentSet`, `CopyOnWriteSet` |
| `MutableSortedDistinct` | `SortedSet` | `ConcurrentSortedSet` |
| `MutableKeyed` | `Map`, `EnumMap`, `IdentityMap`, `WeakMap`, `BiMap`, `Trie`, `PersistentMap` | |
| `MutableSortedKeyed` | `SortedMap` | `ConcurrentSortedMap` (also `ConcurrentKeyed`) |
| `ConcurrentKeyed` | | `ConcurrentMap`, `ConcurrentSortedMap` |
| `Queue` | `PriorityQueue` | `ConcurrentQueue`, `SpscQueue`, `ConcurrentPriorityQueue` |
| `DoubleEnded` | `Deque` | `ConcurrentDeque` |
| `MutableCollection` of entries | `MultiMap`, `Table`, `RangeSet`, `RangeMap`, `SortedMultiMap`, `RecencyMap` | |

### No optional operations

Every member of a trait works on every type that implements it. Nothing throws "unsupported operation" at run time: a type that cannot do something does not implement the trait that has it, and the compiler says so.

- `Array<T, N>` has a fixed size, so it is `Indexed` but not `MutableIndexed`: there is no `add` to call.
- `RecencyMap.get` moves the entry it reads to the newest end, so `get` changes the map. It is therefore not `Keyed`, whose `get` is a read; it has `peek` for that.
- A `Set` has no index, so passing one where an `Indexed` is expected is a compile error, not a crash.

### Writing functions over collections

Take the weakest trait that does the job, as a type parameter:

```kotlin dovy
// Reads only: accepts a list, a set, a deque, a range, a ConcurrentSet...
fun total<C: Iterable<Int>>(xs: C): Int {
    var sum = 0
    for x in xs { sum += x }
    return sum
}

// Changes the caller's collection: a mutable trait and `inout`.
fun normalize<L: MutableIndexed<f64>>(xs: inout L) {
    let top = xs.maxBy { it } ?? return
    for i in 0..<xs.count { xs[i] = xs[i] / top }
}

var scores = [2.0, 4.0]
normalize(&scores)        // the `&` shows the call changes `scores`
```

A type parameter costs nothing: the function is compiled for each collection type it is used with, and calls go straight to that type's methods.

`any Collection<T>` and the other trait types are for storing different collection types together. A trait object is boxed and dispatches through a table, and it is **read-only**: its copies share one box, so changing a value through one would change the others. The compiler rejects a `mut` call through an `any` and suggests a type parameter instead.

```kotlin dovy
fun summary(c: any Collection<Int>): String = "${c.count} elements"   // fine: reads
```

## 3. Choosing a collection

Start from what you need to do most often:

| You need | Use | Why |
|---|---|---|
| A sequence you append to and read by index | `List<T>` | Contiguous, cache-friendly, O(1) index and append |
| A fixed, small number of elements inline | `Array<T, N>` | No heap allocation at all |
| A list that is usually small | `SmallList<T, N>` | Inline up to `N`, then a heap list |
| A queue, a stack, or both ends | `Deque<T>` | O(1) at both ends |
| The smallest (or largest) element next | `PriorityQueue<T>` | Binary heap: O(log n) push and pop |
| Membership tests | `Set<T>` | O(1) average, keeps insertion order |
| Small integers or enum values as a set | `BitSet`, `EnumSet<E>` | One bit per element, set operations with SIMD |
| Lookup by key | `Map<K, V>` | O(1) average, keeps insertion order |
| Keys in order, ranges, nearest key | `SortedMap<K, V>`, `SortedSet<T>` | B-tree: O(log n), range views in O(1) |
| Lookup by object identity | `IdentityMap`, `IdentitySet` | Compares by `===`, not `==` |
| An LRU cache | `RecencyMap(capacity = n)` or `Cache(maxBytes = ...)` | Evicts the least recently used |
| Many versions that each change a little | `PersistentList`, `PersistentMap`, `PersistentSet` | Each version shares almost all of its structure |
| Several values per key | `MultiMap<K, V>` | Empty lists removed for you |
| Strings by prefix | `Trie<V>` | `withPrefix(p)` in O(p + k) |
| Many fibers changing one collection | See section 5 | |

When unsure, use `List`, `Map` or `Set`. They are the fastest general-purpose choices, and their insertion order makes output and tests reproducible.

## 4. Costs

The main costs, on a collection with one holder (*n* elements). The full table, with every type, is in [28.3](../spec/28-collections-and-streams.md#283-the-collections).

| Type | Read | Add or remove | Order |
|---|---|---|---|
| `List<T>` | O(1) by index | End: O(1) amortized; elsewhere O(n) | Index |
| `Deque<T>` | O(1) by index | Both ends: O(1) amortized | Index |
| `Map<K, V>`, `Set<T>` | O(1) average | O(1) average | Insertion |
| `SortedMap<K, V>`, `SortedSet<T>` | O(log n) | O(log n) | Key order |
| `PriorityQueue<T>` | Top: O(1) | O(log n) | Priority |
| `PersistentList<T>` | O(log₃₂ n) | O(log₃₂ n) | Index |
| `PersistentMap<K, V>` | O(log₃₂ n) | O(log₃₂ n) | Unspecified |

Two costs come from value semantics:

- **The first change after a copy** copies the storage once, O(n), while the copy is alive. Later changes cost the usual amount again. When nothing else holds the storage, no copy happens, and the compiler removes the check where it can prove that.
- **Views are snapshots.** `keys`, `values`, `entries`, `range`, `headMap` and the like share storage and cost O(1) to make; they never write through to the collection.

A `for` loop over a concrete collection uses no iterator object. Iterating through a trait (`Iterable<T>` or `any Iterable<T>`) makes one cursor per loop.

## 5. Thread safety

Plain collections are values. Several fibers may each hold one, and each sees its own snapshot: sending a list to another fiber is O(1) and safe, and a change on one side is never seen on the other. Only one fiber changes a given variable at a time, so plain collections need no locks.

When many fibers must change **the same** collection, use a thread-safe collection from `sync`. They are `shared class` objects, changed in place by any fiber or thread, with no lock around them:

| Need | Thread-safe collection | Progress guarantee |
|---|---|---|
| A map | `ConcurrentMap<K, V>` | Reads lock-free; writes lock-free into an empty bin, otherwise a short per-bin lock |
| A sorted map or set | `ConcurrentSortedMap`, `ConcurrentSortedSet` | Lock-free skip list |
| A set | `ConcurrentSet<T>` | As `ConcurrentMap` |
| A list that is read far more than written | `CopyOnWriteList<T>`, `CopyOnWriteSet<T>` | Reads wait-free over a snapshot; writes copy |
| A queue between many producers and consumers | `ConcurrentQueue<T>` (bounded with `capacity`) | Lock-free |
| A queue between one producer and one consumer | `SpscQueue<T>` | Wait-free |
| Both ends | `ConcurrentDeque<T>` | Lock-free |
| Priorities | `ConcurrentPriorityQueue<T>` | Lock-free |
| A queue whose consumer waits for elements | `Channel<T>` ([11.7](../spec/11-concurrency.md#117-channels)) | Parks the fiber, not the thread |

They implement the same traits as the plain collections, so `total(concurrentSet)` works with the `total` above. What they add:

- **Atomic read-and-change steps.** `ConcurrentKeyed` has `putIfAbsent` and `getOrPut`, and `ConcurrentMap` also has `compute`, `merge` and `replace`. Use them instead of a `get` followed by a `set`, which another fiber can interleave.
- **Weakly consistent iteration.** A loop sees every element present for the whole loop exactly once, and may or may not see changes made during it. Call `snapshot()` for an exact copy as a plain collection.
- **Shareable elements.** Elements must be safe to share between fibers: values, immutable data or `shared class` instances. The compiler rejects the rest.
- **No `var` needed.** Their mutating methods are plain methods, so `let sessions = ConcurrentMap<Token, Session>()` can be changed by every fiber that holds it.

Rule of thumb: keep data in plain collections owned by one fiber, and pass snapshots around. Reach for `sync` only where many fibers really change one collection at once, such as a shared cache, a registry or a work queue.

## 6. Coming from Java

| Java | Dovy |
|---|---|
| `Iterable`, `Collection` | `Iterable`, `Collection` |
| `List` | `Indexed` (read) and `MutableIndexed` (write) |
| `Set`, `SortedSet`, `NavigableSet` | `Distinct`, `SortedDistinct` (sorted and navigable are one trait) |
| `Map`, `SortedMap`, `NavigableMap` | `Keyed`, `SortedKeyed` |
| `ConcurrentMap` | `ConcurrentKeyed` |
| `Queue`, `Deque` | `Queue`, `DoubleEnded` |
| `ArrayList`, `HashMap`, `HashSet`, `LinkedHashMap` | `List`, `Map`, `Set` |
| `TreeMap`, `TreeSet` | `SortedMap`, `SortedSet` |
| `ArrayDeque`, `Stack` | `Deque` |
| `Collections.unmodifiableList(xs)` | `let`, or a function taking `Indexed<T>` |
| `UnsupportedOperationException` | A compile error: the type lacks the trait |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.

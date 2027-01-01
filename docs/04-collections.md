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

## 2. Where the collections live

Every collection is in one of three places. The names are the same in all of them; only the `import` differs.

| Place | What is there | How to use it |
|---|---|---|
| The prelude | `List`, `Map`, `Set`, `Array`, and the collection traits of section 3 | Nothing to import |
| The `collections` package (`src/std/collections/`) | Every other plain collection: `Deque`, `LinkedList`, `Pool`, `PriorityQueue`, `SortedMap`, `SortedSet`, `BitSet`, `EnumMap`, `EnumSet`, `IdentityMap`, `IdentitySet`, `WeakMap`, `BiMap`, `MultiMap`, `MultiSet`, `Table`, `RangeMap`, `RangeSet`, `RecencyMap`, `Cache`, `Trie`, `SmallList`, the persistent collections and the sketches | `import dovy.collections.{Deque, SortedMap}` |
| The `sync` package (`src/std/sync/`) | The thread-safe collections: `ConcurrentMap`, `ConcurrentSet`, `ConcurrentSortedMap`, `ConcurrentSortedSet`, `CopyOnWriteList`, `CopyOnWriteSet`, `ConcurrentQueue`, `SpscQueue`, `ConcurrentDeque`, `WorkStealingDeque`, `ConcurrentPriorityQueue`, and the atomics | `import dovy.sync.{ConcurrentMap}` |

```kotlin dovy
import dovy.collections.{Deque, SortedMap}
import dovy.sync.{ConcurrentMap}

var jobs = Deque<String>()            // plain: a value, changed through `var`
var prices = SortedMap<String, Int>()
let sessions = ConcurrentMap<String, Int>()   // thread-safe: shared, changed through `let`
```

In the source, each thread-safe collection has its own file (`src/std/sync/concurrent_map.dovy`, `src/std/sync/spsc_queue.dovy`, ...), and the plain ones are grouped by family (`src/std/collections/sorted.dovy` holds `SortedMap`, `SortedSet`, `SortedMultiMap` and `SortedMultiSet`). Only the package name appears in an `import`, so the files can move without changing a program.

## 3. The trait tree

Each kind of collection (lists, sets, maps, queues) has a **read-only** trait and a **mutable** trait under it. The thread-safe collections implement the same traits, and thread-safe maps add one more:

```text
Iterable<T>                          for x in c
└── Collection<T>                    count, isEmpty
    │
    │   READ-ONLY                    MUTABLE (adds)                          THREAD-SAFE (adds)
    │   ─────────                    ──────────────                          ──────────────────
    ├── Indexed<T>              ──▶  MutableIndexed<T>  ──▶  Growable<T>                       lists, arrays
    │   c[i], first, last            c[i] = x, add, removeLast
    │
    ├── Distinct<T>             ──▶  MutableDistinct<T>                                        sets
    │   contains                     add, remove
    │   └── SortedDistinct<T>   ──▶  MutableSortedDistinct<T>
    │       first, last, floor,      pollFirst, pollLast
    │       ceiling, lower, higher
    │
    ├── Keyed<K, V>             ──▶  MutableKeyed<K, V>                ──▶  ConcurrentKeyed<K, V>   maps
    │   m[k], containsKey,           m[k] = v, remove                       putIfAbsent, getOrPut
    │   keys, values                                                         (each one atomic step)
    │   └── SortedKeyed<K, V>   ──▶  MutableSortedKeyed<K, V>
    │       first, last, firstKey,   pollFirst, pollLast
    │       lastKey, floor, ceiling,
    │       lower, higher
    │
    └── (no read-only queue)         Queue<T>                                                  queues
                                     peek, offer, pop
                                     └── DoubleEnded<T>
                                         first, last, addFirst, addLast,
                                         removeFirst, removeLast

    Every MUTABLE trait also extends MutableCollection<T> (clear).

Buildable<T>                         include(x)        beside the tree: what collect(into = ...) fills
```

How to read it:

- **An arrow `──▶` means "extends".** `MutableIndexed<T>` has every member of `Indexed<T>` plus its own, so a function that asks for `Indexed<T>` accepts a mutable list too. Going down the tree also extends: a `SortedKeyed` is a `Keyed`, a `Collection` and an `Iterable`.
- **Read-only, mutable and thread-safe are traits, not separate types.** There is one `List`; a `let` list is used through `Indexed`, a `var` list through `MutableIndexed` and `Growable`. There is no `ImmutableList` or `MutableList` type to convert between.
- **Thread-safe collections are not a separate tree.** `ConcurrentMap` is a `MutableKeyed` like `Map`, so code written for maps takes it: code that reads takes it as is, and code that changes its argument takes it `inout`, which asks for a `var` (`var m = sessions` is a second name for the same shared map, then `&m`). Two things do not carry over. A read followed by a write, as in `m[k] = (m[k] ?? 0) + 1`, is two steps that another fiber can come between, and a loop over `0 ..< xs.count` can meet a list that shrank. Code meant for shared collections asks for `ConcurrentKeyed`, which has the atomic steps that just a thread-safe map can promise, or iterates with `for`, which never fails while others write.
- **A queue is always mutable**, since taking elements out is what it is for.

Who implements what:

| Trait | Plain collections | Thread-safe collections (`sync`) |
|---|---|---|
| `Growable` (and so `MutableIndexed`) | `List`, `Deque`, `SmallList`, `PersistentList` | `CopyOnWriteList` |
| `MutableIndexed` only | `Array` (fixed size: `a[i] = x`, no `add`) | |
| `MutableDistinct` | `Set`, `BitSet`, `EnumSet`, `IdentitySet`, `PersistentSet` | `ConcurrentSet`, `CopyOnWriteSet` |
| `MutableSortedDistinct` | `SortedSet` | `ConcurrentSortedSet` |
| `MutableKeyed` | `Map`, `EnumMap`, `IdentityMap`, `WeakMap`, `BiMap`, `Trie`, `PersistentMap` | |
| `MutableSortedKeyed` | `SortedMap` | `ConcurrentSortedMap` (also `ConcurrentKeyed`) |
| `ConcurrentKeyed` | | `ConcurrentMap`, `ConcurrentSortedMap` |
| `Queue` | `PriorityQueue` | `ConcurrentQueue`, `SpscQueue`, `ConcurrentPriorityQueue` |
| `DoubleEnded` | `Deque`, `LinkedList` | `ConcurrentDeque` |
| `MutableCollection` of entries | `MultiMap`, `Table`, `RangeSet`, `RangeMap`, `SortedMultiMap`, `RecencyMap` | |
| `MutableCollection` of elements, repeats included | `MultiSet`, `SortedMultiSet` | |
| `Buildable` | Every collection above, and `Cache` | Every collection above, and `WorkStealingDeque` |

### No optional operations

Every member of a trait works on every type that implements it. Nothing throws "unsupported operation" at run time: a type that cannot do something does not implement the trait that has it, and the compiler says so.

- `Growable` also has `insert(index, x)` and `removeAt(index)`, so generic code can insert and remove anywhere. `List`, `SmallList` and `CopyOnWriteList` do it their own way; the others move the later elements one place, which is O(n) either way.
- `Array<T, N>` has a fixed size, so it is `MutableIndexed`, whose one member is `xs[i] = x`, but not `Growable`: there is no `add` to call. Code that changes elements in place asks for `MutableIndexed` and takes arrays and lists alike; code that appends asks for `Growable`.
- `RecencyMap.get` moves the entry it reads to the newest end, so `get` changes the map. It is therefore not `Keyed`, whose `get` is a read; it has `peek` for that.
- A `Set` has no index, so passing one where an `Indexed` is expected is a compile error, not a crash.

### Building a collection: `Buildable` and `collect`

`Buildable<T>` has one member, `include(x)`, which adds the way the collection adds: at the end of a list, once to a set, as an entry of a map (a later value for a key wins), by priority to a queue. `collect(into = ...)` fills any `Buildable` from a list, a set, a map or a sequence:

```kotlin dovy
import dovy.collections.{MultiSet, SortedMap, SortedSet}

let words = ["pear", "fig", "apple", "fig"]
let sorted = words.collect(into = SortedSet<String>())     // [apple, fig, pear]
let counts = words.collect(into = MultiSet<String>())      // counts.countOf("fig") == 2
let byName = [("b", 2), ("a", 1)].collect(into = SortedMap<String, Int>())
```

The target may already hold elements; they stay. A thread-safe target is a shared object, so the one passed in is the one filled. On a sequence that can fail, `collect` returns a `Result`. Each collection is built from its own element shape: pairs for maps, `(start, end)` for a `RangeSet`, `(row, column, value)` for a `Table`.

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

A type parameter costs nothing: the function is compiled for each collection type it is used with, and calls go straight to that type's methods. A `for` over a type parameter that turns out to be a list is the list's own loop.

`any Collection<T>` and the other trait types are for storing different collection types together. A trait object is boxed and dispatches through a table, and it is **read-only**: its copies share one box, so changing a value through one would change the others. The compiler rejects a `mut` call through an `any` and suggests a type parameter instead.

```kotlin dovy
fun summary(c: any Collection<Int>): String = "${c.count} elements"   // fine: reads
```

## 4. Choosing a collection

Start from what you need to do most often:

| You need | Use | Why |
|---|---|---|
| A sequence you append to and read by index | `List<T>` | Contiguous, cache-friendly, O(1) index and append |
| A fixed, small number of elements inline | `Array<T, N>` | No heap allocation at all |
| A list that is usually small | `SmallList<T, N>` | Inline up to `N`, then a heap list |
| A queue, a stack, or both ends | `Deque<T>` | O(1) at both ends |
| Removing or moving elements in the middle, by handle (LRU order, schedulers) | `LinkedList<T>` | O(1) through the `Link` each addition returns |
| Objects that name each other (graph nodes, game entities, cache entries) without references | `Pool<T>` | O(1) through the `Handle<T>` each `insert` returns; a handle to a removed element fails instead of reaching the one that reused its slot, and handles make no cycles |
| The smallest (or largest) element next | `PriorityQueue<T>` | Binary heap: O(log n) push and pop |
| Membership tests | `Set<T>` | O(1) average, keeps insertion order |
| Small integers or enum values as a set | `BitSet`, `EnumSet<E>` | One bit per element, set operations with SIMD |
| Lookup by key | `Map<K, V>` | O(1) average, keeps insertion order |
| Keys in order, ranges, nearest key | `SortedMap<K, V>`, `SortedSet<T>` | Balanced tree: O(log n), range views in O(1) |
| Lookup by object identity | `IdentityMap`, `IdentitySet` | Compares by `===`, not `==` |
| An LRU cache | `RecencyMap(capacity = n)` or `Cache(maxBytes = ...)` | Evicts the least recently used; with a `memory.Budget`, gives memory back when the budget refuses a reservation elsewhere |
| Many versions that each change a little | `PersistentList`, `PersistentMap`, `PersistentSet` | Each version shares almost all of its structure |
| Several values per key | `MultiMap<K, V>` | Empty lists removed for you |
| Counting occurrences | `MultiSet<T>` | `countOf(x)`, `mostCommon(n)` |
| Strings by prefix | `Trie<V>` | `withPrefix(p)` in O(p + k) |
| Many fibers changing one collection | See section 6 | |

When unsure, use `List`, `Map` or `Set`. They are the fastest general-purpose choices, and their insertion order makes output and tests reproducible.

## 5. Costs

A `for` over a list, a map or a set allocates nothing. `map.keys`, `map.values` and `map.entries` each make a new list, so write `for (key, _) in map` to go over the keys alone.

The main costs, on a collection with one holder (*n* elements). The full table, with every type, is in [28.3](../spec/28-collections-and-streams.md#283-the-collections).

| Type | Read | Add or remove | Order |
|---|---|---|---|
| `List<T>` | O(1) by index | End: O(1) amortized; elsewhere O(n) | Index |
| `Deque<T>` | O(1) by index | Both ends: O(1) amortized | Index |
| `Map<K, V>`, `Set<T>` | O(1) average | O(1) average | Insertion |
| `SortedMap<K, V>`, `SortedSet<T>` | O(log n) | O(log n) | Key order |
| `PriorityQueue<T>` | Top: O(1) | O(log n) | Priority |
| `PersistentList<T>` | O(log₃₂ n) | O(log₃₂ n); `concat`, `take`, `drop`, `slice` too | Index |
| `PersistentMap<K, V>` | O(log₃₂ n) | O(log₃₂ n) | Unspecified |

Two costs come from value semantics:

- **The first change after a copy** copies the storage once, O(n), while the copy is alive. Later changes cost the usual amount again. When nothing else holds the storage, no copy happens, and the compiler removes the check where it can prove that.
- **Views are snapshots.** `keys`, `values`, `entries`, `range`, `headMap` and the like share storage and cost O(1) to make; they never write through to the collection.

A `Pool<T>` hands out a `Handle<T>` for each element, a slot and that slot's generation:

```dovy
import dovy.collections.{Pool, Handle}

var nodes = Pool<String>()
let a = nodes.insert("a")
let b = nodes.insert("b")
_ = nodes.remove(a)
let c = nodes.insert("c")     // reuses a's slot, under the next generation
print(nodes.contains(a))      // false: a is stale
print(nodes.find(a))          // null
print(nodes[c])               // c; nodes[a] would fail
```

A handle is two integers. It keeps nothing alive, so nodes that point at each other through handles form no cycle, and comparing or hashing it is cheap.

A `for` loop over a concrete collection uses no iterator object. Iterating through a trait (`Iterable<T>` or `any Iterable<T>`) makes one cursor per loop.

## 6. Thread safety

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

They implement the same traits as the plain collections, so `total(concurrentSet)` works with the `total` of section 3. What they add:

- **Atomic read-and-change steps.** `ConcurrentKeyed` has `putIfAbsent` and `getOrPut`, and `ConcurrentMap` also has `compute`, `merge` and `replace`. Use them instead of a `get` followed by a `set`, which another fiber can interleave.
- **Weakly consistent iteration.** A loop sees every element present for the whole loop exactly once, and may or may not see changes made during it. Call `snapshot()` for an exact copy as a plain collection.
- **Shareable elements.** Elements must be safe to share between fibers: values, immutable data or `shared class` instances. The compiler rejects the rest.
- **No `var` needed.** Their mutating methods are plain methods, so `let sessions = ConcurrentMap<Token, Session>()` can be changed by every fiber that holds it.

Rule of thumb: keep data in plain collections owned by one fiber, and pass snapshots around. Reach for `sync` only where many fibers really change one collection at once, such as a shared cache, a registry or a work queue.

## 7. What changed in the reorganization

The collections were reorganized in December 2026 around the trait tree above. What it means for existing code:

- **`Buildable`, `collect(into = ...)` and `LinkedList` are new.** See above.
- **`MultiSet` and `SortedMultiSet` count repeats as elements.** `count` is now the total (it was `size`), `for x in bag` gives each element as many times as it is there, and counting one element is `countOf(x)` (it was `count(x)`). Loops over `(element, count)` pairs use `bag.entries`.
- **No collection type was renamed or moved between packages.** `List`, `Map` and `Set` are still in the prelude, the others still come from `collections` and `sync`, and every `import` keeps working.
- **The traits are new.** Before, a function that wanted "any list" had to take a `List<T>`. It still can, but it can now take `Indexed<T>` (or `Iterable<T>`) and accept every list-like collection, plain or thread-safe. Change parameters to the weakest trait as you touch the code; nothing forces it.
- **`src/std/sync/collections.dovy` was split** into one file per thread-safe collection. Programs import `sync.{...}` and are not affected; only links into the source change.
- **The documents annotation `@Collection` is now `@Document`**, since `Collection` is the trait. Rename it on document types used with Dovy-DB or the MongoDB driver.
- **Operations a type could not really do are gone, not hidden.** A call that compiled through an `any` and could only fail is now a compile error that names the trait the type lacks.

## 8. Coming from Java

Java uses the same names for some interfaces and classes as Dovy, but not always for the same thing. In particular, Java's `SortedMap` is an **interface**, while Dovy's `SortedMap` is a **concrete type**, the one that plays the role of Java's `TreeMap`. In Dovy, the interfaces are traits and all trait names differ from type names (`SortedKeyed`, not `SortedMap`), so the two tables below never mix them.

**Java interfaces become Dovy traits** (what a function asks for):

| Java interface | Dovy trait |
|---|---|
| `Iterable<T>`, `Collection<T>` | `Iterable<T>`, `Collection<T>` |
| `List<T>` (read, or unmodifiable) | `Indexed<T>` |
| `List<T>` (changed) | `Growable<T>`; `MutableIndexed<T>` when only elements are assigned |
| `Set<T>` | `Distinct<T>`, `MutableDistinct<T>` |
| `SortedSet<T>`, `NavigableSet<T>` | `SortedDistinct<T>`, `MutableSortedDistinct<T>` (sorted and navigable are one trait) |
| `Map<K, V>` | `Keyed<K, V>`, `MutableKeyed<K, V>` |
| `SortedMap<K, V>`, `NavigableMap<K, V>` | `SortedKeyed<K, V>`, `MutableSortedKeyed<K, V>` |
| `ConcurrentMap<K, V>` | `ConcurrentKeyed<K, V>` |
| `Queue<T>`, `Deque<T>` | `Queue<T>`, `DoubleEnded<T>` |

**Java classes become Dovy types** (what you create):

| Java class | Dovy type |
|---|---|
| `ArrayList` | `List` (prelude) |
| `HashMap`, `LinkedHashMap` | `Map` (prelude; keeps insertion order) |
| `HashSet`, `LinkedHashSet` | `Set` (prelude; keeps insertion order) |
| `TreeMap` | `SortedMap` (`collections`) |
| `TreeSet` | `SortedSet` (`collections`) |
| `ArrayDeque`, `Stack`, `LinkedList` used as a queue | `Deque` (`collections`) |
| `LinkedList` with `ListIterator.remove`/`add` in the middle | `LinkedList` (`collections`), with `Link`s |
| `PriorityQueue` | `PriorityQueue` (`collections`) |
| `EnumMap`, `EnumSet`, `BitSet`, `IdentityHashMap`, `WeakHashMap` | `EnumMap`, `EnumSet`, `BitSet`, `IdentityMap`, `WeakMap` (`collections`) |
| `ConcurrentHashMap` | `ConcurrentMap` (`sync`) |
| `ConcurrentSkipListMap`, `ConcurrentSkipListSet` | `ConcurrentSortedMap`, `ConcurrentSortedSet` (`sync`) |
| `CopyOnWriteArrayList`, `CopyOnWriteArraySet` | `CopyOnWriteList`, `CopyOnWriteSet` (`sync`) |
| `ConcurrentLinkedQueue`, `ConcurrentLinkedDeque` | `ConcurrentQueue`, `ConcurrentDeque` (`sync`) |
| `PriorityBlockingQueue`, `BlockingQueue` | `ConcurrentPriorityQueue` (`sync`), `Channel` (prelude) |

And the habits:

| Java | Dovy |
|---|---|
| `Collections.unmodifiableList(xs)` | `let`, or a function taking `Indexed<T>` |
| `UnsupportedOperationException` | A compile error: the type lacks the trait |
| `list.stream().collect(...)` | `list.map { ... }.filter { ... }`, fused into one loop |
| `stream.collect(Collectors.toCollection(TreeSet::new))` | `xs.collect(into = SortedSet())` |
| Guava `Multiset.count(e)` | `MultiSet.countOf(e)` |

## 9. Coming from Python, Kotlin or Rust

| Python | Kotlin | Rust | Dovy |
|---|---|---|---|
| `list` | `MutableList` / `ArrayList` | `Vec` | `List` |
| `tuple` (read-only list) | `List` | `&[T]` | a `let` `List`, or `Indexed<T>` |
| `dict` | `MutableMap` / `LinkedHashMap` | `HashMap` / `IndexMap` | `Map` |
| `set` | `MutableSet` / `LinkedHashSet` | `HashSet` / `IndexSet` | `Set` |
| `collections.deque` | `ArrayDeque` | `VecDeque` | `Deque` |
| `heapq` | `PriorityQueue` (Java) | `BinaryHeap` | `PriorityQueue` |
| `sortedcontainers.SortedDict` | `TreeMap` (Java) | `BTreeMap` | `SortedMap` |
| `collections.Counter` | | | `MultiSet` (`countOf`, `mostCommon`) |
| `functools.lru_cache` storage | `LinkedHashMap` with eviction | `lru::LruCache` | `RecencyMap`, `Cache` |
| `typing.Iterable[T]` | `Iterable<T>` | `impl IntoIterator<Item = T>` | `Iterable<T>` |

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.

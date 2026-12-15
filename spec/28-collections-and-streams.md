# 28. Collections and streams

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**. It defines how the standard collections are built, what each operation costs, and how data flows through pipelines: eager, lazy, concurrent, parallel, push-based and from I/O. [Chapter 17](17-standard-library.md#173-collections) lists the methods; this chapter is normative for their behaviour and cost. Every rule here serves the performance rule of [chapter 27](27-performance.md): pipelines are fused, and no pipeline allocates per element.

## 28.1 Principles

- **Value semantics everywhere.** Every plain collection is a value with copy-on-write storage; the thread-safe collections of [28.4](#284-thread-safe-collections) are shared objects instead. `let` makes it immutable and `var` makes it mutable, so there is no separate read-only or mutable family of types; the read-only and mutable traits of [28.2](#282-traits) say which operations a function needs. Passing a collection to a function or storing it is O(1); a copy happens only when a shared buffer is about to change, and the compiler skips the check when it can prove the buffer is unique. Two types are exceptions, because their elements are stored inline rather than in a shared buffer: copying an `Array<T, N>` copies its `N` elements, and copying a `SmallList<T, N>` copies its inline elements while it has not spilled to the heap. Both are O(N) for a fixed, small `N`, which is the point of them; a function that should not copy one takes it as `inout` or receives a `List`.
- **Flat storage.** Elements of value types are stored inline. A `List<Point>` is one contiguous buffer of points, with no per-element object and no boxing. Nullable value elements use spare bit patterns where the type has them.
- **Safe iteration.** A `for` loop iterates the collection as it was when the loop started. Changing the collection inside the loop is allowed and never invalidates the iteration.
- **Complexity is part of the contract.** The costs in 28.3 are guarantees. An implementation that is slower is a defect, and every method's documentation states its cost.
- **One type per need.** The table below is the whole set. A type is added only when no existing type meets a need with the stated cost.

## 28.2 Traits

Every collection implements one tree of traits, declared in the prelude. At each level a read-only trait has the operations that do not change the collection, and its mutable sub-trait adds those that do:

```text
Iterable<T>
└─ Collection<T> ──────────────── MutableCollection<T>
   ├─ Indexed<T> ──────────────── MutableIndexed<T>              lists, arrays
   │                              └─ Growable<T>                 lists
   ├─ Distinct<T> ─────────────── MutableDistinct<T>             sets
   │  └─ SortedDistinct<T> ────── MutableSortedDistinct<T>
   ├─ Keyed<K, V> ─────────────── MutableKeyed<K, V>             maps
   │  └─ SortedKeyed<K, V> ────── MutableSortedKeyed<K, V>
   │                              └─ ConcurrentKeyed<K, V>       thread-safe maps
   └─ Queue<T> ────────────────── DoubleEnded<T>                 queues, deques
```

| Trait | Members | Implemented by |
|---|---|---|
| `Iterator<T>` | `mut fun next(): T?` | The cursors of every collection |
| `Iterable<T>` | `iterator(): any Iterator<T>`; every operation of [17.3](17-standard-library.md#173-collections) | Every collection, `Seq`, ranges, strings (by character) |
| `Collection<T>` | `count`, `isEmpty`, in O(1) | Every finite collection |
| `MutableCollection<T>` | `clear()` | Every collection that changes |
| `Indexed<T>`, `MutableIndexed<T>` | `[i]` (`get`), `first`, `last`; `[i] = x` (`set`) | `List`, `Deque`, `SmallList`, `PersistentList`, `CopyOnWriteList`, `Array` |
| `Growable<T>` | `add`, `removeLast`, `insert(index, x)`, `removeAt(index)`, with `MutableIndexed` and `MutableCollection` | `List`, `Deque`, `SmallList`, `PersistentList`, `CopyOnWriteList`; not `Array`, whose size is fixed, so that code which only assigns elements takes arrays and code which appends does not (`run/array_traits.dovy`) |
| `Distinct<T>`, `MutableDistinct<T>` | `contains`; `add` and `remove`, each returning whether it changed the set | `Set`, `SortedSet`, `BitSet`, `EnumSet`, `IdentitySet`, `PersistentSet`, `ConcurrentSet`, `ConcurrentSortedSet`, `CopyOnWriteSet` |
| `SortedDistinct<T>`, `MutableSortedDistinct<T>` | `first`, `last`, `floor`, `ceiling`, `lower`, `higher`; `pollFirst`, `pollLast` | `SortedSet`, `ConcurrentSortedSet` |
| `Keyed<K, V>`, `MutableKeyed<K, V>` | `[k]` returning `V?` (`get`), `containsKey`, `keys`, `values`, elements `(K, V)`; `[k] = v` (`set`), `remove` | `Map`, `SortedMap`, `EnumMap`, `IdentityMap`, `WeakMap`, `BiMap`, `Trie`, `PersistentMap`, `ConcurrentMap`, `ConcurrentSortedMap` |
| `SortedKeyed<K, V>`, `MutableSortedKeyed<K, V>` | `first`, `last`, `firstKey`, `lastKey`, `floor`, `ceiling`, `lower`, `higher`; `pollFirst`, `pollLast` | `SortedMap`, `ConcurrentSortedMap` |
| `ConcurrentKeyed<K, V>` | `putIfAbsent`, `getOrPut`, each one atomic step | `ConcurrentMap`, `ConcurrentSortedMap` |
| `Queue<T>` | `peek`, `offer` (`false` when a bounded or closed queue refuses), `pop`, in the queue's order | `Deque`, `PriorityQueue`, `ConcurrentQueue`, `SpscQueue`, `ConcurrentDeque`, `ConcurrentPriorityQueue` |
| `DoubleEnded<T>` | `first`, `last`, `addFirst`, `addLast`, `removeFirst`, `removeLast` | `Deque`, `ConcurrentDeque` |
| `Buildable<T>` | `include(x)`, adding as the collection's own adding operation does; used by `collect(into = ...)` | Every collection, with its own element shape: pairs for maps, `(start, end)` for `RangeSet`, `(row, column, value)` for `Table` |

Rules:

- **No optional members.** Every member of a trait works on every type that implements it; nothing fails with "unsupported operation". A type that cannot do an operation does not implement the trait that has it: `Array<T, N>` cannot grow, so it is `Indexed` but not `MutableIndexed`, and a `RecencyMap` moves an entry when it is read, so it is a `MutableCollection` of entries but not `Keyed`.
- **Read-only and mutable are traits, not types.** A plain collection is a value: `let` makes it read-only and `var` mutable ([28.1](#281-principles)), so one `List` implements both `Indexed` and `MutableIndexed`. A function that only reads takes the read-only trait; one that changes the caller's collection takes the mutable trait and an `inout` parameter, `fun fill<L: MutableIndexed<Int>>(xs: inout L)`, and the caller writes `fill(&list)`. The thread-safe collections are shared objects and implement the mutable members with plain methods, so they need no `var`.
- **Sorted and navigable are one trait.** `SortedDistinct` and `SortedKeyed` have both the order and the navigation, since every sorted collection navigates in O(log n); there is no separate `NavigableSet`. Positions (`rank`, `[i]`) are on `SortedMap` and `SortedSet` themselves: a B-tree counts them in O(log n), a skip list cannot.
- **Thread-safe collections implement the same traits.** Code that only reads takes either family. `ConcurrentKeyed` adds the atomic read-and-change steps that only a thread-safe map can promise; `ConcurrentMap` also has `compute`, `merge` and `replace`.
- **Weakest trait first.** Functions take the weakest trait they need: `fun total<C: Iterable<Money>>(xs: C)` accepts a list, a set, a range or a sequence, with static dispatch and no box ([2.14](02-types.md#214-traits)). An `any Collection<T>` is for heterogeneous storage; it is read-only ([5.9](05-traits-and-inheritance.md#59-using-a-trait-as-a-type-any)).
- **Cursors.** `iterator()` returns the collection's own cursor type (`ListIterator<T>`, `MapIterator<K, V>`, ...), which implements `Iterator<T>`; through a trait it is boxed once per loop. A `for` loop over a concrete collection uses no cursor object at all.

**Status:** the tree is in the prelude, with trait inheritance, `mut fun` members and inherited members through bounds and `any` (`run/collection_traits.dovy`, `errors/collection_traits.dovy`). `Table`, `MultiMap`, `RangeSet`, `RangeMap`, `SortedMultiMap` and `RecencyMap` are `MutableCollection`s of their entries. `MultiSet` and `SortedMultiSet` are `MutableCollection`s of their elements, repeats included: `count` is the total, `for` gives each element as many times as it is there, and `countOf(x)` counts one element (`entries` gives each distinct element with its count). `WorkStealingDeque`, whose ends belong to different fibers, is in no trait of the tree. `Buildable` is implemented by every collection of 28.3 and 28.4 and by `Cache`; `collect(into = ...)` is on `List`, `Set`, `Map` and `Seq` (a `Seq<T, E>` gives a `Result`), adds to what the target already holds, and, for a thread-safe target, fills the object given (`run/collection_build.dovy`). A bounded `ConcurrentQueue` or `SpscQueue` that refuses an element fails `include`, since dropping it silently would lose data. An extension on every `Iterable` at once waits for extensions on a bounded type parameter.

## 28.3 The collections

Costs are worst case unless marked amortized (am.) or average (avg.). *n* is the number of elements. They are the costs on a buffer with one holder. The first mutation after a copy or a snapshot was taken, while that copy is still alive, copies the buffer first and costs O(n) once; the following mutations are at the listed cost again.

| Type | Built as | Index or lookup | Insert and remove | Iteration order |
|---|---|---|---|---|
| `List<T>` | Contiguous growable array; grows by 1.5x | O(1) | Push and pop at the end O(1) am.; elsewhere O(n) | Index |
| `Array<T, N>` | Fixed-size inline array | O(1) | Not resizable | Index |
| `SmallList<T, N>` | Up to `N` elements inline, then a heap array | O(1) | As `List` | Index |
| `Deque<T>` | Ring buffer | O(1) | Both ends O(1) am.; elsewhere O(n) | Index |
| `Map<K, V>` | Dense entry array plus an open-addressing index probed with SIMD | O(1) avg. | O(1) avg.; removal leaves a hole that compaction reclaims, O(1) am. | Insertion |
| `Set<T>` | As `Map` without values | O(1) avg. | O(1) avg. | Insertion |
| `SortedMap<K, V>`, `SortedSet<T>` | B-tree | O(log n) | O(log n) | Key order; range queries in O(log n + k) |
| `PriorityQueue<T>` | Binary heap, ordered by `Ord` or by a key | Top O(1) | Push and pop O(log n) | Unspecified |
| `MultiMap<K, V>` | `Map<K, List<V>>` with the empty lists removed automatically | O(1) avg. | O(1) avg. | Insertion |
| `BitSet` | Packed 64-bit words; set operations with SIMD | O(1) | O(1) | Ascending |
| `LinkedList<T>` | Doubly linked, nodes in slots of the value | O(1) through a `Link`; no index | O(1) at either end and through a `Link`, moves to either end included | Link order |
| `Pool<T>` | Slots of the value, each with a generation; a free list reuses removed slots | O(1) through a `Handle<T>`, which fails once its element is removed | O(1) | Slot order |
| `Bytes` | Reference-counted immutable byte slice; slicing shares the buffer | O(1) | Immutable; `ByteBuffer` builds one | Index |
| `PersistentList<T>` | Relaxed radix-balanced tree, branching 32 | O(log₃₂ n) | Push, update, concatenate and split O(log₃₂ n) | Index |
| `PersistentMap<K, V>`, `PersistentSet<T>` | Compressed hash array mapped trie | O(log₃₂ n) | O(log₃₂ n) | Unspecified |
| `RecencyMap<K, V>` | As `Map`, with each entry also on an intrusive doubly linked recency list | `get` O(1) avg., and moves the entry to the newest end, so it is a `mut` method; `peek` O(1) avg., without moving it | O(1) avg.; with `capacity = n`, inserting past `n` evicts the least recently used entry and calls `onEvict` | Least to most recently used |
| `EnumMap<E, V>`, `EnumSet<E>` | An array indexed by the variant's tag; a set is one or a few 64-bit words | O(1), no hashing | O(1) | Variant order |
| `IdentityMap<K, V>`, `IdentitySet<T>` | As `Map`, hashing and comparing class instances by identity (`===`), not `Eq` | O(1) avg. | O(1) avg. | Insertion |
| `WeakMap<K, V>` | As `IdentityMap`, holding its keys weakly ([10.5](10-memory.md#105-cycles)); an entry goes when its key is freed | O(1) avg. | O(1) avg.; dead entries are removed when the key's count reaches zero | Insertion |
| `BiMap<K, V>` | Two `Map`s kept in step; `inverse` is a `BiMap<V, K>` snapshot made in O(1) | O(1) avg. both ways | O(1) avg.; putting a value already present is an error unless `forcePut` | Insertion |
| `MultiSet<T>` | `Map<T, Int>` of counts, with the zero counts removed | `countOf(x)` O(1) avg. | `add(x, n)`, `remove(x, n)` O(1) avg. | Insertion of each distinct element |
| `SortedMultiSet<T>`, `SortedMultiMap<K, V>` | B-tree of counts or of lists | O(log n) | O(log n) | Key order |
| `Table<R, C, V>` | `Map<R, Map<C, V>>` with a column index kept in step | `[r, c]` O(1) avg.; `row(r)`, `column(c)` snapshots O(1) | O(1) avg. | Insertion of rows, then of columns |
| `RangeMap<K, V>`, `RangeSet<K>` | B-tree of disjoint ranges, merged on insertion | `get(k)`, `contains(k)` O(log n) | O(log n + k) for the k ranges merged or split | Ascending |
| `Trie<V>` | Compressed radix tree over the bytes of `String` keys | O(key length) | O(key length) | Key order; `withPrefix(p)` O(p + k) |
| `BloomFilter<T>`, `CountMinSketch<T>`, `HyperLogLog<T>` | Bit arrays and counters sized from the wanted error rate | O(k hashes) | O(k hashes) | None: they answer questions, not iteration |

- **Why `Map` keeps insertion order.** Iteration over a dense entry array is as fast as over a list, and insertion order makes output, tests and serialized documents reproducible whatever the hash seed. One map type serves every use, so there is no separate ordered and unordered map: `Map` and `Set` are what Java calls `LinkedHashMap` and `LinkedHashSet`, at the cost of a plain hash map. `RecencyMap` is the access-ordered `LinkedHashMap`, and with `capacity` it is an LRU cache with no subclass to write.
- **Equality ignores order.** Two maps are equal when they hold the same keys with equal values, and two sets when they hold the same elements, whatever order they were filled in: `["x": 1, "y": 2] == ["y": 2, "x": 1]`. Order is what iteration gives, not part of the value compared (`run/map_equality.dovy`).
- **Removal from a `Map` or `Set`.** A removed entry leaves a hole in the entry array, which iteration skips. The holes are reclaimed all at once, in O(n), when fewer than half of the entries held are live, or when the index is three quarters full at an insertion, so a map never holds more than twice its live entries plus eight, and removal and insertion stay O(1) amortized. A map used as a queue of pending work, filled and emptied without end, therefore stays the size of what it holds. Reclaiming moves entries and keeps their order; a cursor or a `for` loop in progress goes on over the entries as they were when it started, as for every collection ([28.1](#281-principles)).
- **Navigating sorted collections.** `SortedMap` and `SortedSet` have Java's `NavigableMap` operations: `first`, `last`, `floor`, `ceiling`, `lower`, `higher`, `pollFirst`, `pollLast`, the views `range(a..<b)`, `headMap(k)`, `tailMap(k)` and `descending()`, which share the tree and cost O(1) to make, and `rank(k)` and `[i]` by position in O(log n), since each B-tree node counts its elements. The order is `Ord` by default, or given: `SortedMap<String, V>(order = { a, b -> a.lowercase().compareTo(b.lowercase()) })`, or `SortedSet(by = { it.priority })`.
- **Views are snapshots, never write-through.** Every operation this chapter calls a view, `inverse` of a `BiMap`, `row` and `column` of a `Table`, `range`, `headMap`, `tailMap` and `descending` of the sorted collections, `withPrefix` of a `Trie`, and `keys`, `values` and `entries` of a map, returns a value that shares the collection's storage, costs O(1) to make, and follows the rules of every other copy: changing the view changes only the view, and changing the collection afterwards does not change the view. While a view is alive, the first change to the collection pays for the sharing, O(n) for the hash-based types and O(log n) per change for the B-tree types, which copy only the path they change. To change a collection through the other side of a view, the collection has the method: `bimap.putInverse(v, k)`, `table.setColumn(c, values)`, `sorted.removeRange(a..<b)`.
- **Reads that change.** A read that changes a collection's state is a `mut` method, so it is a compile error through `let` and through a parameter that is not `inout`: `RecencyMap.get`, which moves the entry, and `PriorityQueue.pop`. Each such type has a read that does not change it (`RecencyMap.peek`, `PriorityQueue.top`). A `RecencyMap` used as a cache shared by several parts of a program is kept as a field of one object, so that every `get` changes the one map in place and never copies a shared buffer.
- **Read-only views are not needed.** A collection is a value: returning a field's list gives the caller a snapshot that copy-on-write makes free, and the caller's changes never reach the object. So there is no `Collections.unmodifiableList`, and no exception for writing to one. `pub(read)` on a field (chapter 6) lets others read it while only the type changes it.
- **Caches bounded by memory.** `Cache<K, V>(maxBytes = 64.mb)` evicts the least recently used entries when its entries' sizes pass the bound, and gives memory back to a `memory.Budget` (17.10) under pressure; it is the use Java makes of `SoftReference`, with a size that can be planned.
- **Hashing.** `Hash` is derived by `@Derive` or `@Data`. The default hasher is fast and keyed with a random seed per process, so maps resist hash-flooding attacks from untrusted keys. `Map(hasher = h)` accepts another `Hasher`.
- **Capacity.** `List(capacity = n)`, `Map(capacity = n)`, `reserve(n)` and `shrinkToFit()` control allocation where the size is known.
- **Persistent collections.** `let` already makes a collection immutable, and copy-on-write makes copies free until a change. The persistent types are for the remaining case: many versions of a large collection that each change a little, such as undo history, snapshots shared between fibers or the state of an event-sourced aggregate. Each change shares almost all of its structure with the previous version.
- **Plain and thread-safe collections.** Every type in this table is a plain collection: a value, changed by one fiber at a time and shared between fibers as a snapshot, which copy-on-write makes free. A collection that several fibers or threads change at once, without a lock around it, is one of the thread-safe collections of [28.4](#284-thread-safe-collections).
- **From Java.** `ArrayList` is `List`; `LinkedHashMap` and `LinkedHashSet` are `Map` and `Set`; `HashMap` and `HashSet` are also `Map` and `Set`, whose order is a bonus; `LinkedHashMap(accessOrder = true)` is `RecencyMap`; `TreeMap` and `TreeSet` are `SortedMap` and `SortedSet`; `ArrayDeque` and `Stack` are `Deque`; `PriorityQueue` is `PriorityQueue`; `EnumMap`, `EnumSet`, `IdentityHashMap` and `WeakHashMap` are `EnumMap`, `EnumSet`, `IdentityMap` and `WeakMap`; `BitSet` is `BitSet`; `ConcurrentHashMap`, `ConcurrentSkipListMap`, `CopyOnWriteArrayList`, `ConcurrentLinkedQueue` and `ArrayBlockingQueue` are in 28.4; Guava's `Multimap`, `Multiset`, `BiMap`, `Table`, `RangeMap`, `RangeSet`, `BloomFilter` and `ImmutableList` are `MultiMap`, `MultiSet`, `BiMap`, `Table`, `RangeMap`, `RangeSet`, `BloomFilter` and a `let` list. `dovy migrate` maps each one ([16](16-migration.md)).
- **Literals.** `[1, 2, 3]` and `["a": 1]` build the type the context asks for ([chapter 1](01-lexical.md#15-literals)), including `Deque`, `SortedSet`, `PersistentList` and the other `Buildable` types.

**Status:** `List`, `Map` and `Set` are in the prelude. The `collections` package, written in Dovy under `std/collections/`, has `Deque`, `PriorityQueue` (by the element's `Ord`, an `order` or a key), `BitSet`, `MultiMap`, `MultiSet`, `BiMap`, `Table`, `SortedMap`, `SortedSet`, `SortedMultiSet` and `SortedMultiMap` with the navigation above, `RecencyMap` with `capacity` and `onEvict`, `EnumMap`, `EnumSet`, `IdentityMap`, `IdentitySet`, `RangeSet`, `RangeMap`, `Trie`, `BloomFilter`, `CountMinSketch`, `HyperLogLog`, `PersistentList`, `PersistentMap` and `PersistentSet` (`run/collections_queues.dovy`, `run/collections_keyed.dovy`, `run/collections_sorted.dovy`, `run/collections_special.dovy`, `run/collections_persistent.dovy`). The views `range`, `headMap`, `tailMap` and `descending` of the sorted collections share the tree and keep their bounds and direction, so they cost O(1) to make, count in O(log n) by rank, and narrow when taken of one another; a key put outside a view's bounds fails (`run/collections_sorted_views.dovy`). `inverse` of a `BiMap` and `row` and `column` of a `Table` share the maps the collection keeps for each direction, so they cost O(1). `withPrefix` of a `Trie` is a view on the same storage with the prefix as its bound, made in O(1): each node counts the values under it, so the view counts in O(p) for a prefix of p bytes, and a key put into it outside its prefix fails (`run/collections_trie_views.dovy`). `PersistentList` is a relaxed radix-balanced tree: a node whose children are not all full keeps the running sizes of its children, so `concat`, `take`, `drop` and `slice` cost O(log₃₂ n) and share the rest of both trees; a concatenation merges the leaves along the seam so the tree stays shallow, and nodes that become full again drop their sizes (`run/collections_persistent_split.dovy`). `SmallList<T, N>` has the operations of `List` and its value semantics and keeps up to `N` elements inside the value, in an `Array<T?, N>`, moving them all to a list on the heap past `N` and back inside when removals bring it to `N`, so equal lists have one representation (`run/systems_core.dovy`). `WeakMap` holds its keys weakly, so an entry goes once its key is freed, and copies keep value semantics; dead entries are swept by `put` in O(1) amortized and skipped by `count` and the views, which check each entry. `Cache(maxBytes, sizeOf, budget)` evicts its least recently used entries past `maxBytes`, counting what `sizeOf` says (64 bytes an entry without it), and charges a `memory.Budget` for its bytes, evicting while the budget refuses more (`run/collections_weak_cache.dovy`). Literals build these types: where the context expects a type with a static `of` whose first parameter is a `List` (or, for `[k: v]`, a `List` of pairs or a `Map`) and whose others have defaults, the literal is passed to it; `Set`, the collections above and those of 28.4 have one (`run/collection_literals.dovy`). `LinkedList<T>` is a doubly linked list whose nodes are slots of three lists inside the value, so it keeps value semantics: `linkFirst`, `linkLast`, `insertBefore` and `insertAfter` return a `Link`, through which the element is read, replaced, removed, or moved to either end in O(1); a removed slot is reused, and its generation changes so that old links fail instead of reaching another element (`run/collections_linked.dovy`). It is a `DoubleEnded` queue and has no index, which would be O(n). `Pool<T>` keeps its elements in slots of the value and gives a `Handle<T>` for each, a slot and its generation, through which `get`, `set`, `remove` and `contains` work in O(1); removing an element moves its slot to the next generation and onto a free list that the next `insert` takes from, so a handle kept past the removal fails where it is used instead of reaching the element that took its place, and `find` gives `null` for it. Handles are two integers: they hold no reference, so elements that name each other by handle (graphs, entity systems, caches) form no cycle and need no count, and they compare and hash as values (`run/collections_pool.dovy`). A reservation a budget refuses is kept as its `pressure`, the bytes past its limit; a `Cache` charged to that budget, or to one under it, reads the pressure at its next operation, evicts its least recently used entries until that much is freed, and `relieve`s it, so the reservation succeeds when it is tried again (a `BudgetError` is transient). A cache's own refusals, which it handles by evicting, put no pressure on others (`run/collections_cache_pressure.dovy`). The cache gives memory back when it is next used rather than at the moment of the refusal, so that no budget calls into a cache while another holds its lock. A `Map`'s index holds, per entry, 31 bits of the key's hash above the entry's position: the bits tell most other keys apart without reading them, and, turned so that the best mixed bits of the hash come lowest, they are also where the key's probing starts. So the index grows from its own slots, reading no key and computing no hash, unless entries were removed since it was built; and keys that share a stride (multiples of 4096, say) start at places as far apart as any others, where the lower bits of the hash had them pile up (`run/map_slots.dovy`).

## 28.4 Thread-safe collections

The standard library has two families of collections. The plain collections of 28.3 are values: one fiber changes a collection at a time, and other fibers receive snapshots. The thread-safe collections, in `sync`, are shared objects that any number of fibers and platform threads change at the same time with no lock around them. Both families implement the same traits ([28.2](#282-traits)), so code that only reads takes either. Code that changes its argument through a mutable trait takes it `inout`, so a thread-safe collection held in a `let` is given to it through a `var` naming the same object; such code makes each change as one operation, and a read followed by a write in it is not atomic on a thread-safe collection, which is what the compound operations below are for.

```kotlin dovy
import sync.{ConcurrentMap, CopyOnWriteList}

shared class Sessions {
    let byToken = ConcurrentMap<Token, Session>()
    let listeners = CopyOnWriteList<any Listener>()

    pub fun open(user: User): Session {
        let session = byToken.getOrPut(Token.random()) { Session(user) }      // atomic per key
        for l in listeners { l.opened(session) }                              // reads a snapshot, never locks
        return session
    }

    pub fun close(token: Token) {
        let session = byToken.remove(token) ?? return     // atomic: one caller gets it
        for l in listeners { l.closed(session) }
    }
}
```

### Guarantees

Each operation states its progress guarantee in these exact terms:

| Term | Meaning |
|---|---|
| Wait-free | Every call finishes in a bounded number of its own steps, whatever other fibers do |
| Lock-free | Some call always finishes; a call can retry only because another one succeeded. No lock is taken, so a fiber that is suspended or descheduled never holds others up |
| Optimistic | No lock is taken and nothing is written; a read that overlaps a write retries. It finishes once no writer is active, so it depends on writers making progress: a writer suspended in the middle of a write holds readers up until it resumes (writers are short, never park and are preempted only at their end, which keeps this rare) |
| Fine-grained locking | A short internal lock on a small part of the structure (one bin, one end). Its own algorithm holds it for a constant number of steps, never by readers, and never across a call to user code except the function given to `getOrPut`, `compute` or `merge`, and then only for that one bin (below) |

**What the guarantees count.** The steps above are the algorithm's own steps. Three kinds of work are outside them and are bounded only by what they do: user code the collection calls (`hash`, `==`, `compare` of a key, and the lambdas of `getOrPut`, `compute` and `merge`), which may be slow or park; allocation, which may take a page from the system; and destruction, since removing the last reference to an element runs its drop and `close()` ([10.12](10-memory.md#1012-owners-the-cycle-collector-and-destruction)). The collections never call these while holding a lock other than the one bin's, and run destruction after the operation, outside any lock, on the calling fiber. A key type whose `hash` or `==` can park is a compile error for every concurrent collection (the parking proof of [11.6](11-concurrency.md#what-the-compiler-proves-about-object-locks) applied to them), so in practice only the `getOrPut` family's lambdas park.

Rules that hold for the whole family:

- **Linearizable.** Every single-element operation (`get`, `put`, `remove`, `push`, `pop`, `compareAndSet`) takes effect at one instant between its call and its return. Compound operations on one key (`getOrPut`, `putIfAbsent`, `replace(k, old, new)`, `compute`, `merge`) are atomic. Bulk operations (`putAll`, `clear`, `removeIf`) are not atomic as a whole; each element they touch is.
- **Readers never wait.** Reading operations take no lock and are lock-free or wait-free, as the table says.
- **`count` is a reading, not a total.** On a thread-safe collection `count` and `isEmpty` are exact when no write overlaps the call; otherwise they give a number the collection had, or passed through, while it was read, and a later call can give less. `Collection`'s O(1) holds for the collections that keep one counter or one state (`ConcurrentQueue`, `ConcurrentDeque`, the copy-on-write and skip-list collections); `ConcurrentMap` and `ConcurrentSet` add up the counts of their bins, a fixed number of steps that does not grow with the elements, so that writers to different bins share no counter. Code that decides on a count (`if queue.count < limit { queue.push(x) }`) is a check followed by an act, which another fiber can come between: use the bounded form of the collection or the atomic operation instead.
- **Weakly consistent iteration.** Iterating never fails and never blocks writers. It sees every element present for the whole iteration exactly once and may or may not see changes made during it. For an exact picture, copy-on-write collections iterate a snapshot, and `snapshot()` on the others returns a plain collection.
- **Safe memory reclamation.** Removed nodes are freed through epoch-based reclamation in the runtime, so a lock-free reader never touches freed memory and never pays for a reference count per step. Elements themselves are reference counted as everywhere else ([chapter 10](10-memory.md)). An epoch belongs to an operation, not to a fiber: it is entered when the operation starts and left before it returns, and never held across a park, so a fiber that parks or moves to another carrier holds back no reclamation; iteration re-enters an epoch for each element it reads. A reader preempted inside an operation holds back reclamation only until its next slice.
- **Sharing.** Elements must be shareable between fibers ([chapter 11](11-concurrency.md)): values, immutable data or `shared class` instances. The compiler rejects anything else.
- **Lambdas run once.** The function given to `getOrPut`, `compute` or `merge` runs at most once per call, while that key's bin is held. The bin lock is a fiber lock, not a spin lock: if the function parks, for I/O or a channel, only writers to that one bin park behind it; readers and every other bin go on. Using the same collection from inside the function fails, like a deadlock, rather than hanging. If the function fails or its fiber is cancelled, nothing is stored and the bin is released. Keep the function short: a slow one only delays writers of its bin, but `getOrPut` on a hot key serializes them.
- **`count`** is exact when no change is in progress and otherwise a value the collection had at some instant during the call. It costs O(number of cores) on the striped counter.
- **Every target.** On single-threaded WebAssembly the same types compile to their plain counterparts plus the same API; with WebAssembly threads they use its atomic instructions. Single-threaded does not mean uninterrupted: fibers still interleave where one parks, so the plain counterpart keeps every operation free of parks between its start and its effect (the lambdas of the `getOrPut` family run before the bin is changed, and the bin is marked busy while they run), which makes each operation as atomic as on a multi-threaded target.

### The types

| Type | Built as | Read | Write | Iteration order |
|---|---|---|---|---|
| `ConcurrentMap<K, V>` | Open hash table of bins; an empty bin is filled with one compare-and-swap; a non-empty bin is changed under that bin's own lock; resizing is incremental, and fibers that meet a moved bin help move the rest | `get`, `contains`: O(1) avg., lock-free, no writes to shared memory | `put`, `remove`, `getOrPut`, `compute`: O(1) avg.; lock-free into an empty bin, otherwise fine-grained locking on one bin | Unspecified |
| `ConcurrentSet<T>` | `ConcurrentMap` without values | As `ConcurrentMap` | As `ConcurrentMap` | Unspecified |
| `ConcurrentSortedMap<K, V>`, `ConcurrentSortedSet<T>` | Lock-free skip list with marked links for deletion | `get`, `floor`, `ceiling`, `first`, `last`: O(log n) expected, lock-free | `put`, `remove`, `pollFirst`, `pollLast`: O(log n) expected, lock-free | Key order; range iteration in O(log n + k) |
| `CopyOnWriteList<T>` | An atomic reference to an immutable `List`; a write copies it and publishes the copy | `[i]`, iteration, `count`: O(1) per element, wait-free, over a snapshot | `add`, `set`, `remove`: O(n); writers take turns on one writer lock, readers never wait | Index |
| `CopyOnWriteSet<T>` | An atomic reference to an immutable `Set` | `contains`: O(1) avg., wait-free | `add`, `remove`: O(n); as `CopyOnWriteList` | Insertion |
| `ConcurrentQueue<T>` | Unbounded multi-producer, multi-consumer queue of linked array segments; each end claims a slot with fetch-and-add | | `push`, `pop`: O(1), lock-free | FIFO |
| `ConcurrentQueue<T>(capacity = n)` | Bounded multi-producer, multi-consumer ring with a sequence number per slot; `push` returns `false` when full | | `push`, `pop`: O(1), lock-free | FIFO |
| `SpscQueue<T>(capacity = n)` | Bounded ring for one producer and one consumer | | `push`, `pop`: O(1), wait-free | FIFO |
| `ConcurrentDeque<T>` | Lock-free doubly linked deque; both ends changed with compare-and-swap on node links | `first`, `last`: O(1), lock-free | Push and pop at both ends: O(1), lock-free | Front to back |
| `WorkStealingDeque<T>` | Growable ring; the owning fiber pushes and pops at the bottom, other fibers steal from the top (the scheduler's own run queue) | | Owner `push`: O(1) am., wait-free; owner `pop`: O(1), lock-free; `steal`: O(1), lock-free | Owner LIFO, thieves FIFO |
| `ConcurrentPriorityQueue<T>` | `ConcurrentSortedMap` keyed by priority and arrival | `peek`: O(1), lock-free | `push`, `pop`: O(log n) expected, lock-free | Priority |

`Channel<T>` ([11.7](11-concurrency.md#117-channels)) is the blocking queue: a consumer parks until an element arrives and a producer parks when it is full. The queues above never park; `pop` returns `null` when empty.

### Atomics

| Type | Operations | Progress |
|---|---|---|
| `Atomic<T>` for `Bool`, `Char` and every integer type | `load`, `store`, `swap`, `compareAndSet`, `add`, `sub`, `and`, `or`, `xor`, `max`, `min` | Wait-free where the processor has one instruction for it (x86-64, Armv8.1 and later); lock-free otherwise, as a load-linked/store-conditional loop |
| `Atomic<T>` for `f32` and `f64` | `load`, `store`, `swap`, `compareAndSet` on the bits; `add` | `load`, `store`, `swap`: wait-free. `compareAndSet` compares bits, so `-0.0` and `0.0` differ and a NaN equals itself; `add`: lock-free |
| `Atomic<T>` for a class reference or any immutable value | `load`, `store`, `swap`, `compareAndSet` (by identity for classes, by `Eq` for values), `update { }` | `load`: wait-free; the rest lock-free. A value wider than one machine word is published as a reference to an immutable copy |
| `AtomicArray<T>` | The operations of `Atomic<T>` on each element | As `Atomic<T>` |
| `Counter` | `add`, `increment`, `sum`, `reset` | `add`: wait-free, on a stripe per core; `sum`: O(number of cores) |
| `SeqLock<T>` for a `value` type of fixed size | `read` (a copy), `write`, `update { }` | `read`: optimistic (above), never writes to shared memory; it copies the value and retries if a writer was active, so a torn copy is never returned. Writers take turns on one lock and do not park or yield while writing. For small, read-mostly state such as index page headers and routing tables |

`update { old -> new }` retries its function until its compare-and-swap succeeds, so the function must have no effects other than its result. Every operation is sequentially consistent by default. `load(order = Acquire)`, `store(v, order = Release)`, `Relaxed` and `AcqRel` are available where profiling shows that the default costs too much; the compiler checks that the order is valid for the operation.

**Status:** the `sync` package, written in Dovy under `std/sync/`, has the API of `ConcurrentMap`, `ConcurrentSet`, `ConcurrentSortedMap`, `ConcurrentSortedSet`, `CopyOnWriteList`, `CopyOnWriteSet`, `ConcurrentQueue` (unbounded and bounded), `SpscQueue`, `ConcurrentDeque`, `WorkStealingDeque`, `ConcurrentPriorityQueue`, `Atomic<T>` (with `compareAndSet`, and `add`, `sub`, `max` and `min` on `Int`), `AtomicArray`, `Counter` and `SeqLock` (`read`, `write`, `update { }` and `version`), each operation atomic (`run/sync_collections.dovy`, `run/systems_core.dovy`). The runtime has atomic words and epoch-based reclamation: a collection keeps its words in a `List<Int>` of its own, which the prelude's `__atomic` functions load, store, swap, add to and compare-and-swap, each one sequentially consistent atomic instruction emitted in place by both backends (a runtime call in the interpreter); a word may hold a counted reference, read inside an epoch, and a word unlinked from the collection is released two epochs later, once every thread that was inside an operation has left it; operations never park inside an epoch, and the retired blocks still waiting are released at exit. On it, these are free of locks for readers: `Atomic<T>` keeps its value in an immutable object a word refers to, so `load` is wait-free and the changes are compare-and-swap loops (lock-free, one allocation per change, `Int` included); `Counter` adds to one of 16 stripes a cache line apart with one atomic add (wait-free); `SeqLock`, `CopyOnWriteList` and `CopyOnWriteSet` publish each new value through a word, so readers never wait and writers take turns on the object's lock; `ConcurrentMap` and `ConcurrentSet` spread their keys over 16 bins, each a persistent hash map a word refers to, so `get`, `contains` and `getOrPut` of a present key take no lock and a write holds only its bin's lock while it builds and publishes the bin's next map, O(log₃₂ n); `ConcurrentQueue` is Michael and Scott's linked queue unbounded and Vyukov's ring of sequenced slots bounded, both lock-free; `SpscQueue` is a ring whose two positions each side writes alone, wait-free; `ConcurrentSortedMap`, `ConcurrentSortedSet` and `ConcurrentPriorityQueue` (keyed by element and arrival) are a lock-free skip list whose removals mark each level's link, the level-0 mark being the removal, and whose traversals unlink marked nodes, readers writing nothing; `WorkStealingDeque` is Chase and Lev's growable ring, the owner's `push` and `pop` touching the shared top only for the last element and `steal` one compare-and-swap; `ConcurrentDeque` is a word referring to a persistent deque (two persistent lists, the front one reversed), each change publishing the next with one compare-and-swap, lock-free and O(1) amortized at both ends, rather than a doubly linked list (`run/sync_lockfree.dovy`, which also runs under the leak check and in the interpreter, which holds retired words until no operation is under way). A reader still retains what it loads, which writes the object's count, rather than borrowing it for the epoch. `AtomicArray` keeps a word per element, as `Atomic` does. `range(start, end)` of `ConcurrentSortedMap` and `ConcurrentSortedSet` finds `start` from the top level of the skip list and walks only the k entries it returns, O(log n + k). The sorted ones take an `order` (`ConcurrentPriorityQueue` a `priority`), a shared function called from many threads at once, or `by(key)`; `snapshot` and `range` keep the order (`run/sync_sorted_order.dovy`). Still to come: `Atomic` on integers as single atomic instructions, and memory orders.

## 28.5 Pipelines on collections

Operations on a collection are eager: `orders.filter { it.paid }.map { it.total }` returns a `List`. They are also fused. In a release build, a chain of operations on a collection compiles to one loop with no intermediate collection, when its lambdas have no side effect that another stage could observe, which is the case for nearly every pipeline. A chain whose lambdas do perform such effects runs stage by stage, in the order written, and `--explain` ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)) lists it. A failure is such an effect: a chain fails as its stages fail one after the other, so the first stage that fails on any element ends the chain, even when a later stage would fail on an earlier element. A fused chain keeps this without giving up its loop: when at most one of its parts can fail, the loop meets the same failure; when several can, a failure in the loop is dropped and the chain runs again stage by stage from the source it already computed, which fails as written. No action of `forEach` runs before a stage that fails.

**Status:** chains of `map` and `filter` ending in `fold`, `sum`, `sumOf`, `countWhere` or `forEach`, or in a `map` or `filter` that builds the result, are fused in every build mode, when each lambda is written in place, computes with names, literals, operators, `if` and `let` only, and every element and the accumulator hold no reference. The action of `forEach` is called, not written in, so it may do anything; it may change a variable, so a chain ending in `forEach` is one loop only when no stage reads a `var`, an `inout` parameter or `self`: stage by stage, every stage has read the variable before the first action runs. The lambdas' bodies are written into one loop over the source list, with no list in between; a chain that builds a list reserves it once (`run/fuse.dovy`). Integer arithmetic that can overflow or divide by zero makes a part one that can fail (a constant divisor other than 0 and -1 does not); with two such parts the loop's failures lead to the chain run stage by stage, and stages that can fail are not fused with a `forEach` after them, whose action must not run before they are done (`run/fuse_failures.dovy`). The pipeline benchmark's loop keeps its instructions but for one. The stream pipeline benchmark went from 3.6x to about 1.4x its C reference. Still to come: `any` and `all`, elements that hold references, lambdas that call functions without effects, and the `--explain` entry for a chain that was not fused.

A chain that ends in `.count` or `countWhere` is one loop for elements of any type, strings and other references included: `words.map { it.upper() }.filter { it.startsWith("KA") }.count` builds no list and keeps each upper-cased word only for its own turn. Its lambdas may also call the `String` methods that only read their text and cannot fail (`upper`, `lower`, `trim`, `startsWith`, `endsWith`, `contains`, `isEmpty`, `isBlank`), and at most one of its parts can fail. Under the same conditions a chain over strings that ends in `map` or `filter` builds its one list in one loop: what the last `map` gave moves into the list, and an element that only passed filters is shared with the source list. A chain over strings or other references that ends in `sum`, `sumOf`, `fold` with a number as its result, or `forEach` is one loop as well (`words.map { it.upper() }.filter { it.startsWith("K") }.sumOf { it.byteCount }`), and the lambdas may read `byteCount`; with `forEach` no part may fail (`run/fuse_fold_strings.dovy`).

```kotlin dovy
let revenue = orders
    .filter { it.paid }
    .groupBy { it.customer }
    .mapValues { os -> os.sumOf { it.total } }        // one pass over orders, one Map built
```

Lambdas passed to collection operations are inlined, so there are no closure objects and no indirect calls. `sum`, `min`, `max` and other reductions over numbers are vectorized.

Results are collected with `toList`, `toSet`, `toMap`, `groupBy`, `partition`, `associate`, `join`, or `collect(into = T())` for any `Buildable` type.

## 28.6 Sequences: lazy, pull-based streams

`Seq<T>` is the single stream type for data produced on demand, whether it comes from memory, a computation, a file, a socket or a database. It is described in [chapter 8](08-control-flow.md#86-sequences-and-yield).

- **Errors in the type.** `Seq<T, E = Never>`. A sequence that cannot fail is a `Seq<T>`, unchanged. A `seq` block or a stage lambda that uses `?` on a `Result<_, E>` makes the sequence a `Seq<T, E>`; errors of several stages convert into one type with `From`, as `?` does. Its iterator's `next()` returns `Result<T?, E>`. A failure ends the sequence after closing its sources.
- **Consuming a fallible sequence.** Terminal operations return `Result<_, E>` when `E` is not `Never`: `s.toList()?`, `s.fold(0) { ... }?`, `s.writeTo(out)?`. A `for` loop consumes one directly: `for row in rows? { ... }` leaves the function with the first `Err` ([9.4](09-errors.md#94-postfix-)). That is the only place `?` applies to a sequence: a `Seq<T, E>` is never turned into a `Seq<T>` that could fail later, somewhere else. Cancellation is not an error of the sequence: it unwinds the consumer's fiber ([chapter 11](11-concurrency.md)).
- **Lazy.** `list.lazy()`, `seq { ... }`, ranges and I/O sources produce a `Seq`. Nothing runs until a terminal operation (`for`, `toList`, `fold`, `first`, `countAll`, `forEach`) pulls elements.
- **Asynchronous with no second type.** A `Seq` may park on I/O. Because fibers have no function colouring ([chapter 11](11-concurrency.md)), the same `Seq`, `map` and `filter` serve in-memory data and network streams.
- **Backpressure by construction.** A producer runs only when its consumer asks for the next element, so a slow consumer can never be flooded and no buffer grows without bound.
- **Single pass and cleanup.** A `Seq` is consumed once. A source that holds a resource closes it when the consumer finishes, stops early with `break` or `take`, or fails.
- **No allocation per element.** A `seq` block is a state machine and `Seq` operators are specialized for their lambdas, so a pipeline costs one allocation at most when it is built, and none per element. A `Seq` is boxed only when it is stored or returned through `dyn`.

| Group | Operations |
|---|---|
| Everything in [17.3](17-standard-library.md#173-collections) | `map`, `filter`, `flatMap`, `zip`, `chunked`, `windowed`, `takeWhile`, `fold`, and the rest |
| Building | `seq { }`, `Seq.generate`, `Seq.iterate(seed) { }`, `Seq.of(...)`, `Seq.empty`, `repeat` |
| Combining | `concat`, `interleave`, `zip`, `scan`, `distinctUntilChanged` |
| Effects | `onEach`, `onEnd`, `onError` |

**Signatures.** The error type is part of every operation, and stage errors join the upstream's with `From` into one type, `E2 = Join<E, F>`: `E` when `F` is `Never` or converts into `E`, `F` when `E` converts into `F`, otherwise a compile error that asks for a `mapError` or an `any Error` sequence. `?` inside an ordinary lambda keeps its meaning (it leaves the lambda, whose result is then a `Result`); the operations whose name starts with `try` are the ones that lift a `Result` into the sequence's error.

| Operation | Signature on `Seq<T, E>` |
|---|---|
| iterator | `next(): Result<T?, E>`; `Seq<T>` (`E = Never`) offers `next(): T?` |
| `map`, `filter`, `flatMap` | `map<U>(f: (T) -> U): Seq<U, E>`, `filter(p: (T) -> Bool): Seq<T, E>`, `flatMap<U, F>(f: (T) -> Seq<U, F>): Seq<U, Join<E, F>>` |
| `tryMap`, `tryFilter` | `tryMap<U, F>(f: (T) -> Result<U, F>): Seq<U, Join<E, F>>`: an `Err` ends the sequence. A `map` whose lambda returns a `Result` keeps it as data: `Seq<Result<U, F>, E>` |
| `zip` | `zip<U, F>(other: Seq<U, F>): Seq<(T, U), Join<E, F>>`, ending with the shorter |
| `mapError` | `mapError<F>(f: (E) -> F): Seq<T, F>` |
| terminals | `toList(): Result<List<T>, E>`, `fold<A>(a: A, f: (A, T) -> A): Result<A, E>`, `first(): Result<T?, E>`, `forEach(f): Result<Unit, E>`, `writeTo(w): Result<Unit, Join<E, IoError>>`; on a `Seq<T>` they return the value itself |

A `seq` block's error type is the join of the errors its `?` meets. When a failure ends a sequence, the elements already delivered stay delivered: a consumer that read three items before a read error has those three and then the `Err`.

**Status:** `Seq<T, E = Never>` is in the prelude, written in Dovy (`seq.dovy`): `next()`, `close()`, `map`, `filter`, `flatMap`, `tryMap` (on a `Seq<T>` it gives the lambda's error type), `mapError`, `take`, `takeWhile`, `drop`, `dropWhile`, `zip`, `concat`, `chunked`, `scan`, `onEach`, `onEnd`, `pipe`; the terminals `toList`, `fold`, `first`, `forEach` and `countAll` give the value on a `Seq<T>` and a `Result` on a `Seq<T, E>`; `for` reads a sequence, and an error of it fails the loop. Sources: `list.lazy()`, `channel.seq()`, `Seq.of`, `Seq.empty`, `Seq.generate`, `Seq.iterate`, `Seq.pulling(source, finish)`, and `Seq.produce { out -> }` and `Seq.tryProduce` for producers written as loops, run in a task that parks until the consumer pulls and is cancelled when the sequence is closed early. A source is let go of once when the sequence ends, fails or is closed, which `take` does (`run/seq.dovy`). `seq { ... }` blocks with `yield` produce sequences ([8.6](08-control-flow.md#86-sequences-and-yield)). Not yet: `Join` of different error types (stages keep the upstream's error type, or lift a `Seq<T>`), `for x in s?`, and fusion without allocation. I/O sources are in [28.10](#2810-io-streams).

## 28.7 Concurrent stages

Some pipelines need several fibers: calling a service for each element, reading while writing, or combining sources that produce at their own pace. These operators start their fibers inside the consumer's scope ([structured concurrency](11-concurrency.md)), connect them with bounded buffers so backpressure still holds, and cancel them when the consumer stops.

```kotlin dovy
fun enrich(ids: Seq<Int>, api: CrmApi): Seq<Customer, CrmError> =
    ids.buffer(256)
       .tryMapConcurrent(16) { api.customer(it) }  // 16 requests in flight, results in input order
       .filter { it.active }
```

| Operation | Meaning |
|---|---|
| `buffer(n)` | Run the upstream in its own fiber, up to `n` elements ahead |
| `mapConcurrent(n) { }`, `mapUnordered(n) { }`, and `try` forms | Apply a function with up to `n` calls in flight, keeping or relaxing order; `tryMapConcurrent` lifts the lambda's `Result` as `tryMap` does |
| `merge(other, ...)` | Elements of several sequences as they arrive |
| `combineLatest(other) { a, b -> }` | A new element whenever either source produces one |
| `batch(size, maxWait)` | Lists of up to `size` elements, emitted early after `maxWait` |
| `windowed(duration)` | Elements grouped by time |
| `throttle(d)`, `debounce(d)`, `sample(d)` | Rate control over time |
| `timeout(d)` | `Seq<T, Join<E, Timeout>>`: fail with `Timeout` if no element arrives in time |
| `Seq.retrying(policy) { makeSource() }` | Retry a source made by a factory, with the policies of [chapter 24](24-conveniences.md#247-caching-scheduling-and-resilience) |

A failure in any stage cancels the other stages and reaches the consumer as an `Err` of the sequence's error type (28.6).

**Errors in a stream loop.** An `Err` of a `Seq<T, E>` ends it: `for x in seq? { }` leaves at the first one, like `?` in a sequential loop ([8.3](08-control-flow.md#83-loops)), and the stages are cancelled. When an element's error must not end the stream (Dart's `cancelOnError: false`), the error is part of the element instead: a `Seq<Result<T, F>>` (from `mapConcurrent(n) { tryIt(it) }`) carries every element's outcome, and the loop matches each one. So the type says which errors end the loop and which are data ([11.3](11-concurrency.md#errors-from-work-run-at-once)). `tryMapConcurrent(n) { f }` on a `Seq<T, E>` with `f` returning `Result<U, F>` gives a `Seq<U, Join<E, F>>`.

**Status:** `buffer(n)`, `mapConcurrent(n) { }`, `mapUnordered(n) { }` (the lambda written as for `async`, safe to share), `merge(other)`, `batch(size, maxWait)` and `timeout(d)` on a `Seq<T>` (ending with a `Timeout` error) are in the prelude: their tasks pull the upstream, are connected to the consumer by bounded channels, and are cancelled when the sequence is closed; a failure in a stage fails the consumer (`run/seq_concurrent.dovy`). So are `windowed(period)` (windows from the first element of each), `throttle(d)` (the first element of each `d`), `debounce(d)` (an element once `d` passed without a newer one, the last at the end), `sample(d)` (the latest of each period), `combineLatest(other) { a, b -> }`, and `tryMapConcurrent`, `tryMapUnordered` and `tryFilter`, which lift the lambda's error as `tryMap` does: the sequence's own error type, or the lambda's on a `Seq<T>` (`run/seq_time.dovy`). Not yet: `timeout` on a `Seq<T, E>` and stages joining two different error types, both waiting on `Join`, and `Seq.retrying`.

**Retrying.** A `Seq` is single pass, so a retry needs a way to make the source again: `Seq.retrying(policy, resume = Restart) { makeSource() }` calls the factory for each attempt and gives up with the last error, with the same error type. `resume` says what happens to elements already delivered before a failure: `Restart` delivers the new attempt from its beginning, so they may come twice, and says so in its name; `SkipDelivered` drops as many elements as were delivered, for a source that replays in the same order; `Resume(token)` asks the factory to continue from a position the source supplies (a Kafka offset, a cursor). A source that cannot be made again (a socket accepted once) has no factory, so it cannot be retried, which the type shows.

## 28.8 Push-based streams: events, state and subscriptions

When producers push values to subscribers who did not ask for them, such as events, price ticks or UI state, two types cover the need. Both are read as a `Seq`, so every operator above applies.

```kotlin dovy
let prices = Broadcast<Tick>(buffer = 1024, overflow = DropOldest)
scope.spawn { for t in feed.ticks() { prices.send(t) } }    // `scope` owns the task (11.3)

let acme = prices.subscribe().filter { it.symbol == "ACME" }.throttle(100ms)
for t in acme {
    chart.update(t)
}

let user = Signal<User?>(null)                       // the latest value, and its changes
for u in user.changes() { render(u) }
```

- **`Broadcast<T>`** delivers every value to every current subscriber. Each subscriber has its own buffer and an overflow policy: `Wait` (the sender parks, which is backpressure), `DropOldest`, `DropNewest` or `Fail`.
- **`Signal<T>`** holds a current value. `changes()` yields the current value and then every change, skipping intermediate values a slow reader missed. Signals derived with `map` and `combine` update when their inputs change.
- **`@On` events** of [chapter 24](24-conveniences.md#249-events) are built on `Broadcast`.

**Status:** `Broadcast<T>(buffer, overflow)` with `send`, `subscribe()`, `subscribers` and `close`, the four `Overflow` policies (`Wait` parks the sender, `Fail` fails the subscriber at its next read), and `Signal<T>` with `value`, `set`, `update`, `changes()` and `close` are in the prelude (`run/seq_push.dovy`). Signals derived with `signal.map { }` and `Signal.combine(a, b) { x, y -> }` compute their value from their inputs when read, and their `changes()` follow the inputs' changes; setting one fails. Not yet: `@On` events built on `Broadcast`.

## 28.9 Parallel pipelines

`collection.parallel()` returns a `ParSeq<T>` that splits the work across all cores with the work-stealing scheduler.

```kotlin dovy
let brightness = pixels.parallel()
    .map { luminance(it) }
    .average()
```

- Each chunk runs as one fused, vectorized loop. The work is split by a tree that depends only on the element count and `minChunk` (default 1024 elements, `parallel(minChunk = n)` to override): a range is halved until a half is at most `minChunk`. The cost observed and the number of cores decide which worker runs each leaf and whether neighbouring leaves run as one loop, never where the leaves are cut or how their results combine.
- Order is kept by default for `map`, `filter` and `toList`; `.unordered()` drops it where it is not needed.
- `reduce` and `fold` require an associative combining function, and results are combined in the order of that tree. A floating-point `sum`, `average` or `reduce` therefore gives the same bits on every run, on any number of cores and on every machine, for the same input and `minChunk`. It may differ from the sequential sum, which adds left to right; within a leaf the vectorized loop uses a fixed lane count of 8 accumulators so the target's vector width does not change the result either. `.unordered()` gives up this guarantee.
- Lambdas must satisfy the sharing rules of [chapter 11](11-concurrency.md); a lambda that captures a mutable variable is a compile error.
- Parallel pipelines over tensors and on GPUs belong to [chapter 27](27-performance.md#276-tensors).

## 28.10 I/O streams

Every I/O source is a `Seq`, so files, sockets, HTTP bodies and query results use the same operators, with zero-copy `Bytes` chunks underneath.

```kotlin dovy
use input = fs.open("events.json.gz")?
use output = fs.create("errors.csv")?

input.chunks()                                    // Seq<Bytes, IoError>, no copies
    .gunzip()
    .pipe(json.decodeEach<Event>)                 // elements of a top-level array, one at a time
    .filter { it.level == Error }
    .pipe(csv.encode<Event>)
    .writeTo(output)?
```

| Source or sink | Stream form |
|---|---|
| `Reader`, `Writer` | `chunks(): Seq<Bytes, IoError>`, `lines(): Seq<String, IoError>`, `writeTo(writer): Result<Unit, Join<E, IoError>>` |
| Codecs | `gunzip`, `gzip`, `zstd`, `decodeUtf8`, `encodeUtf8`; `Codec<A, B>` for your own, applied with `pipe` |
| Formats | `json.decodeEach<T>`, `json.encodeEach<T>` (JSON lines or arrays), `csv.decode<T>`, `csv.encode<T>` |
| HTTP | Request and response bodies as `Seq<Bytes>`; server-sent events from a `Seq<Event>`; WebSocket messages as a `Seq` plus `send` |
| SQL | `query` results as `Seq<T, DbError>` read from a server-side cursor, one batch at a time |
| Messaging | Channels ([chapter 11](11-concurrency.md#117-channels)) are `Seq`s; queue and log clients in packages expose the same form |

`pipe` applies any function from `Seq<A>` to `Seq<B>`, so codecs and user-defined stages compose like built-in operators.

**Status:** `File` has `chunks(max)`: `Seq<Bytes, IoError>` and `lines()`: `Seq<String, IoError>`, and `TcpStream` has `chunks(max)`: `Seq<Bytes, NetError>`; closing the sequence leaves the file or stream open. `decodeUtf8()` on a `Seq<Bytes, E>` puts characters cut by chunk boundaries back together and reads bytes that start no character as U+FFFD (a character cut off by the end as one); `encodeUtf8()` and `lines()` on a `Seq<String, E>` (lines across pieces, without `\n` or `\r\n`) are in the prelude. `writeTo(file)` (imported from `fs`) writes a `Seq<Bytes>` or `Seq<String>`, with no error or `IoError`, and closes the sequence when a write fails (`run/io_streams.dovy`, `run/io_streams_socket.dovy`). Not yet: `Reader` and `Writer` traits, so `writeTo` takes only a `File`, `Join` for other error types, the compression codecs and `Codec<A, B>`, the JSON and CSV stream formats, and HTTP, SQL and messaging bodies as sequences.

## 28.11 Performance requirements

These join the targets of [chapter 27](27-performance.md#272-targets) and its benchmark gates.

| Metric | Target |
|---|---|
| `List` push, index and iteration; `Map` and `Set` lookup, insertion and iteration | Within 1.1x of the fastest widely used C++ and Rust implementations |
| A fused collection pipeline or `Seq` pipeline | Within 1.05x of the hand-written loop; no allocation per element |
| `parallel()` pipelines | At least 0.8x linear speed-up up to the number of cores, on work over 1 ms |
| Concurrent stages | Under 100 ns of overhead per element through a stage |
| `ConcurrentMap` `get` with no contention | Within 1.3x of a plain `Map` lookup |
| `ConcurrentMap` reads under contention | At least 0.8x linear speed-up up to the number of cores, with up to 10% of operations writing |
| `ConcurrentQueue`, `ConcurrentSortedMap`, `Atomic` | Within 1.1x of the fastest widely used C++ and Rust implementations of the same algorithm, uncontended and with one fiber per core |
| I/O pipelines | Limited by the device or the network, not by the CPU, for compression and JSON decoding up to 1 GB/s per core |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.

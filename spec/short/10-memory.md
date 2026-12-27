# 10. Short versions

## Intro

Dovy frees memory as soon as nothing uses it, by counting references. There is no garbage collector that pauses the program, and no borrow checker to satisfy. The guide [Memory without a garbage collector](../docs/02-memory-model.md) compares it with other languages.

## 10.3

A value behaves as if it were copied each time, but the compiler avoids the real copy where it can:

- passing a value to a function usually passes its address;
- a returned value is built directly where it goes;
- lists, maps and strings share their memory until one of the copies is changed.

## 10.4

The compiler adds the counting for you, then removes most of it: a parameter that is only read is not counted, and a list that nobody else holds is changed in place.

## 10.5

Two objects that point at each other would never be freed by counting alone.

- Mark the link that goes back with `weak`: `weak var parent: Node?`. It reads as null once the parent is gone.
- Cycles you did not mark are found by a small collector, one per fiber, that never stops the others.
- Between instances of `shared class`, the compiler refuses a cycle with no `weak` link.

```kotlin dovy
class Node(pub name: String) {
    pub weak var parent: Node? = null
    pub var children: List<Node> = []
}

fun main() {
    let root = Node("root")
    let leaf = Node("leaf")
    root.children.add(leaf)
    leaf.parent = root                 // weak: it does not keep `root` alive
    print(leaf.parent?.name ?? "gone")
}
```

```text
root
```

## 10.8

An `unsafe` block can use raw pointers and call C directly. You need it only to bind a C library or to write very low-level code; a lint reports it in an application.

{example}

## 10.9

{table}

Use them to share a value with C, or to control how it sits in memory.

## 10.10

- `List.withCapacity(n)` reserves the memory in advance.
- An `Arena` holds many objects that are freed together, for a parser or a request.
- A `memory.Budget` limits what one part of the program may use: past it, an allocation returns an error.

## 10.11

Every reference that is kept is counted, so an object cannot be freed while something can still read it. The compiler skips a count only when it can check that skipping is safe.

## 10.12

An object belongs to the fiber that created it, unless it is a `shared class`. When its last reference goes, it is closed and freed at once, in a known order.

## Who owns an object

- An instance of a plain `class` belongs to one fiber, and only that fiber can reach it.
- An instance of a `shared class` belongs to nobody in particular, and any fiber can use it.

## The cycle collector

A cycle of plain objects is always inside one fiber, so that fiber can find and free it alone, without stopping the others.

## Destruction

When the last reference goes, `close()` runs if the object has one, then its fields are released, last declared first.

## 10.13

In a cluster, an object stays on its own machine. Data that travels is copied, and a `Remote<T>` is only an address: a call after the object is gone returns an error.

## 10.14

`@MustConsume` marks a type you must not forget, such as a transaction: every path must commit it or roll it back, or the program does not compile.

{example}

Passing it on or returning it hands the duty to the next owner.

## 10.15

`@NoCount` on a function asks the compiler to prove that nothing in it, or in what it calls, raises a reference count. Reading objects needs none, and an object you just made moves to where you put it. The error names the reference that needs a count.

{example}

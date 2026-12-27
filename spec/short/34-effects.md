# 34. Short versions

## Intro

Three marks forbid something to a function: `@NoSuspend` forbids waiting, `@NoAlloc` forbids allocating memory, and `@NoFail` forbids failing. This chapter shows how to ask the same of a function you receive.

Most programs never need them. Today, only `@NoSuspend` works on a function type.

## 34.1

A marked function may call only what is known to respect the mark. The compiler finds it by itself for the functions it can see. For a function stored in a variable, its type must have the mark.

## 34.2

Write the mark before the function type:

{example}

A marked function can be given where an ordinary one is expected, not the opposite.

## 34.3

`map`, `filter` and the others need no mark: the compiler looks at the function you give them.

{example}

If your own function has a mark, the functions it receives and calls must have it too.

## 34.4

A mark on a method of a trait is a duty for every type that implements it:

{example}

## 34.5

The compiler keeps what it found with each package. Adding or removing a mark in a public function is a breaking change.

## 34.6

`dovy check --effects NAME` says whether a function may wait, and why.

## 34.7

You never have to write that a function *may* wait or fail: the compiler knows it.

## 34.8

Many languages ask you to write `async` or `throws` on every function. In Dovy you write a mark only when you want to forbid something.

## 34.9

| Mark on a function type | Today |
|---|---|
| `@NoSuspend` | Works |
| `@NoAlloc`, `@NoFail` | Not yet; they work on functions |

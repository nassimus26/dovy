# 25. Short versions

## Intro

The exact rules of the language, for those who write a compiler or a tool, or who need a precise answer. To learn Dovy, read the other chapters.

## 25.1

When two texts disagree, this chapter comes first, then the grammar, then the other chapters, then the conformance tests.

## 25.2

A name means the closest thing that has this name: first in the block, then the function, the type, the file, and the package.

- A local variable may hide an outer one. Two declarations with the same name in the same place are an error.
- An import can never replace something the package declares.

## 25.3

`A <: B` means that an `A` can be used where a `B` is expected. For example, an `Int` can be used as an `Int?`, and a class as its superclass.

## 25.4

You write the types of the parameters. Inside a function, the compiler finds the other types. A whole number is an `Int`, and a number with a point is a `Float`, unless another type is expected.

## 25.5

Things happen in the order you read them: from left to right, the arguments before the call. An object is closed as soon as nobody holds it any more.

## 25.6

Safe code has no data races: the result is always the one of some order of the steps, taken one after the other.

## 25.7

Safe code can never corrupt memory. Inside `unsafe`, you promise to respect some rules, such as:

- not reading through a pointer that is null, or already freed;
- not reading memory before it is written;
- not changing the same data from two fibers at once.

## 25.8

Only simple types can go directly to C:

{table}

## 25.9

Numbers with a point follow the IEEE 754 standard, with the same result on every machine. `@FastMath` gives up this guarantee in one function, for more speed.

## 25.10

The conformance tests are programs with the result they must give. Each rule of this specification has at least one.

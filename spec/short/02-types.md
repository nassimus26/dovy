# 2. Short versions

## Intro

The types of Dovy: numbers, text, values that are copied, classes that are shared by reference, collections, and types that may be null.

## 2.3

`String` is immutable UTF-8 text. It has no `length`, because a text has three different lengths:

{table}

## 2.4

A `value` is plain data: it is copied when you assign it, and changing the copy never changes the original.

{example}

- It is stored in place, with no allocation: a `List<Point>` is one block of memory.
- `==`, `hash`, printing and `copy` are written for you: `p.copy(x = 5)`.
- Its fields can change only when the variable that holds it is a `var`.

## 2.5

A `class` is an object with an identity. Assigning it copies the reference, so everyone sees the same object.

{example}

- Fields cannot change unless they are declared `var`.
- `===` tells whether two names hold the same object. `==` needs the class to define equality.
- To use an object from several fibers, declare it `shared class` ([chapter 11](11-concurrency.md)).

## 2.7

{example}

A tuple groups two to eight values without naming a type. Read the elements with `t.0` and `t.1`, or take it apart: `let (a, b) = t`. For more than three elements, a named `value` is easier to read.

## 2.8

`Array<T, N>` has a fixed size, known when the program is compiled. Use it for numeric code and to talk to C. For everything else, use `List<T>`.

{example}

## 2.9

A `T` is never null. Write `T?` when a value may be absent.

{example}

- After `if x != null`, the compiler knows `x` is present. There is no `!!`.
- This works on a `let` and on a parameter. Copy a `var` or a field to a `let` first.
- `a ?? b` gives a default, `a?.name` reads only when `a` is present ([chapter 9](09-errors.md)).

## 2.12

{example}

An alias is another name for the same type, and may take parameters: `type Pair<T> = (T, T)`. To make a distinct type, use a `value` with one field.

## 2.13

{example}

- A bound such as `T: Ord` says what the type must be able to do. Join several with `+`.
- The type is usually found from the arguments. Write it when needed: `parse<Int>(text)`.
- Each type gets its own compiled copy, so generic code is as fast as code written by hand.

## 2.15

`dyn` holds any value, and its operations are checked while the program runs.

{example}

Use it for JSON, or for code brought from Python or PHP. To go back to a typed value, use `is` or `as`. Elsewhere, prefer a real type: the compiler then finds the mistakes.

## 2.17

The compiler finds the type of a local variable from its value. You write the types of:

- the parameters of a function, always;
- the result of a function with a block body, when it returns something;
- everything marked `pub`, so that the API of a library can be read from its signatures.

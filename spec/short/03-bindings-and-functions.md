# 3. Short versions

## Intro

Variables with `let` and `var`, constants, functions and their arguments, lambdas, and where a program starts.

## 3.2

{example}

- `const` is computed when the program is compiled.
- `lazy let` is computed once, the first time it is used, safely from any fiber.
- There is no global `var`. Put state that changes in a `shared class` or an `Atomic`.

## `inout` parameters

{example}

`inout` lets a function change the caller's variable. The call shows it with `&`, so you always see where a change can happen. While the function runs, nothing else can touch that variable: `swap(&a, &a)` is refused.

## Lazy parameters

{example}

A `lazy` argument is computed only if the function reads it, and at most once. Logging and `require` use it to avoid building a message nobody reads.

## 3.6

{example}

- `{ x -> x + 1 }` is a lambda. With one parameter, you may leave it out and use `it`.
- A parameter can be taken apart: `map.forEach { (key, value) -> ... }`.
- `{ -> ... }` is a lambda without parameters.

## 3.7

A lambda or a local function can use the variables around it.

{example}

A local function is declared with `fun` inside another one. If it must call itself, declare it at the top level of the file.

## 3.8

An extension adds a method to a type you did not write.

{example}

Inside, `self` is the value it is called on. It sees only the public members of the type, and it never replaces a method the type already has.

## 3.9

{example}

A program starts at `fun main` in `src/main.dovy`. It can take the command-line arguments as a `List<String>`, and return a `Result<Unit>` or an `Int`. An `Err` prints the error and exits with status 1.

# Design foundations. Short versions

## Intro

The main choices behind Dovy, and the reason for each one.

## 1. Execution

Dovy compiles to one executable for each system. It starts at once, uses little memory, and needs nothing else on the machine.

## 2. Memory

Memory is freed by itself, as soon as nobody uses it, with no pause. You choose between a `value`, which is copied, and a `class`, which is shared.

## 3. Type system

Types are checked when you build, and most of them are found by the compiler. A value is never null unless its type says so, with `?`.

## 4. Errors and control

An error you can expect is a `Result`, visible in the type of the function. A bug stops the task, not the whole program. Files and connections are closed at a known moment.

## 5. Concurrency

Write ordinary code that waits, with no `async` on your functions, and run millions of tasks. A task never outlives the block that started it, and the compiler refuses unsafe sharing.

## 6. Code organization and evolution

A folder is a package. Everything is private until you write `pub`. The language can change through editions, without breaking older code.

## 7. Interoperability and adoption

Use libraries from C, Python, Rust and Go, and bring an existing project to Dovy step by step.

## 8. Project

The compiler is free software. Speed is part of the goals, and it is measured.

## What follows from these

- You build one file for each system.
- A program cannot look inside its own types while it runs, unless you ask for it with `@Derive(Reflect)`.
- Packages are shared as source code.

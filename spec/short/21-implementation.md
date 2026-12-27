# 21. Short versions

## Intro

How the compiler works inside. You do not need this chapter to write Dovy: it is for the curious, and for those who want to contribute.

## 21.2

The compiler is made of parts that follow each other: reading the code, checking the types, optimizing, and producing machine code.

## 21.3

Only what changed is checked again. The editor uses the same code as the compiler, so both always agree.

## The dependency graph

The compiler records what each result depends on. Change the body of a function, and only that function is checked again; change its header, and those that call it are too.

## 21.4

In the middle of the compiler, each reference has a known owner. This is where most of the reference counting is removed ([chapter 10](10-memory.md)).

## The MIR verifier

After each optimization, an independent check makes sure that nothing is freed twice, used after it is freed, or left without its safety checks.

## A formal model

The rules of memory are also written as a mathematical model, which is checked by a tool and compared with the real runtime.

## 21.5

Generic code is compiled once for each type it is used with, so it is as fast as code written for that type.

## 21.6

{table}

## 21.7

The runtime is the small library inside each program: it runs the fibers, reads the network and files, and manages memory.

## 21.8

| Tool | Used for |
|---|---|
| Cranelift | Development builds, because it compiles fast |
| LLVM | Release builds, because the program runs fast |
| MLIR | Tensors and GPU code |

The result behaves the same with each of them.

## How the MLIR path works

Operations on tensors are grouped before they are compiled, so that several of them become a single loop, on the processor or on the GPU.

## The backend interface

Each of the three tools must keep the same order of evaluation, the same checks and the same error messages.

## Mixed builds

A development build can still use the fast version of your libraries: write `deps = "release"` under `[profile.dev]`. Mark a slow function with `@Optimize` to do the same for it.

## What is given up

MLIR is large, so it is downloaded only by projects that use tensors or a GPU.

## 21.9

The compiler is tested with programs that must compile, programs that must be refused, random programs, and comparisons between its tools.

## 21.10

macOS, Linux, Windows and WebAssembly are tested on every change. The full list is in [chapter 23](23-targets-and-execution.md).

## 21.11

The compiler exists in two versions: one written in Rust, and one written in Dovy.

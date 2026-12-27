# 27. Short versions

## Intro

How Dovy makes simple code fast, how fast it must be, and how to use vectors and the GPU.

## 27.1

- The simple way to write something must also be the fast way.
- You never need a second language for speed.
- The results are measured and published, including the ones Dovy loses.

## 27.2

The goal is to be as fast as C, C++ and Rust:

| Kind of program | Goal |
|---|---|
| Ordinary code | Within 10% on average |
| Loops over numbers | Within 5% |
| Vectors (SIMD) | Within 5% |

## 27.3

A release build looks at your whole program at once, makes a version of generic code for each type, and removes the checks it can prove useless. `--pgo` uses a recorded profile to go further.

## 27.4

Dovy checks that an index is inside the list. In most loops, the compiler proves it once and removes the check from the loop. `dovy build --explain` shows the checks that remain.

## 27.5

`Simd<T, N>` works on several numbers at once. The same code runs on every processor:

{example}

## 27.6

`Tensor<T>` is the type for large tables of numbers ([chapter 14](14-numerics-and-ai.md)). In a function marked `@Fused`, several operations become a single loop, with no copy in between.

## 27.7

A function marked `@Kernel` runs on the GPU. You write it in Dovy:

{example}

## Tensors on a device

`x.to(dev)` copies a tensor to the GPU, and `toCpu()` brings it back:

{example}

Mixing a tensor of the GPU with one of the processor is a compile error.

## Backend-specific operations

Your code runs on all the supported GPUs. When you need something that only one brand offers, use its package, such as `gpu.cuda` or `gpu.metal`.

## 27.8

Mark a function with `@Differentiable`, and `grad` gives you its derivative:

{example}

## Training on a device

`onDevice(model, dev)` puts a model on the GPU, to train it there:

{example}

## 27.9

The speed is measured with the same programs in Dovy and in other languages. The goal is that a version that became slower does not go out.

## 27.10

Dovy uses the fastest way each system offers to read the network and the files. Request bodies and files are sent without being copied, and routes and JSON readers are prepared when you build.

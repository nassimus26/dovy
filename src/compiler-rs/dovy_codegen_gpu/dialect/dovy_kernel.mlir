// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The `dovy.kernel` dialect (chapter 21.8), for `mlir-opt --irdl-file`:
// what each operation takes and gives. A kernel is a `func.func` with the
// attribute `dovy.kernel`, its blocks joined by `cf.br` and
// `cf.cond_br`. An address is a `!dovy.ref`, whatever memory it is in.
// A check that fails (an overflow, a division by zero, a conversion that
// loses the value) ends the thread as `dovy.kernel_fail` does.
//
// Written for LLVM 20 and later. For LLVM 18 and 19 the compilers leave out
// the names of the values, and for 18 the dialect's before `@ref`.
irdl.dialect @dovy {
  irdl.type @ref

  // `what` is global, local, block, blockSize or gridSize, along `axis`.
  irdl.operation @kernel_thread {
    %name = irdl.any
    %axis = irdl.any
    %int = irdl.is i64
    irdl.attributes { "what" = %name, "axis" = %axis }
    irdl.results(r: %int)
  }
  // Whether a thread is past the last one of the launch.
  irdl.operation @kernel_past {
    %int = irdl.is i64
    %bit = irdl.is i1
    irdl.operands(a: %int, b: %int)
    irdl.results(r: %bit)
  }
  irdl.operation @kernel_slot {
    %bytes = irdl.any
    %align = irdl.any
    %ref = irdl.base @dovy::@ref
    irdl.attributes { "bytes" = %bytes, "align" = %align }
    irdl.results(r: %ref)
  }
  // An array the block's threads share.
  irdl.operation @kernel_shared {
    %index = irdl.any
    %ref = irdl.base @dovy::@ref
    irdl.attributes { "index" = %index }
    irdl.results(r: %ref)
  }
  irdl.operation @kernel_constant {
    %value = irdl.any
    %i8 = irdl.is i8
    %i16 = irdl.is i16
    %i32 = irdl.is i32
    %i64 = irdl.is i64
    %f32 = irdl.is f32
    %f64 = irdl.is f64
    %number = irdl.any_of(%i8, %i16, %i32, %i64, %f32, %f64)
    irdl.attributes { "value" = %value }
    irdl.results(r: %number)
  }
  // The address `offset` bytes on, and the one `n` steps on.
  irdl.operation @kernel_field {
    %offset = irdl.any
    %ref = irdl.base @dovy::@ref
    irdl.attributes { "offset" = %offset }
    irdl.operands(a: %ref)
    irdl.results(r: %ref)
  }
  irdl.operation @kernel_offset {
    %step = irdl.any
    %ref = irdl.base @dovy::@ref
    %int = irdl.is i64
    irdl.attributes { "step" = %step }
    irdl.operands(a: %ref, b: %int)
    irdl.results(r: %ref)
  }
  irdl.operation @kernel_load {
    %ref = irdl.base @dovy::@ref
    %value = irdl.any
    irdl.operands(a: %ref)
    irdl.results(r: %value)
  }
  irdl.operation @kernel_store {
    %value = irdl.any
    %ref = irdl.base @dovy::@ref
    irdl.operands(a: %value, b: %ref)
  }
  irdl.operation @kernel_copy {
    %bytes = irdl.any
    %ref = irdl.base @dovy::@ref
    irdl.attributes { "bytes" = %bytes }
    irdl.operands(a: %ref, b: %ref)
  }
  // `type` is the numbers' type in Dovy, which says whether they have a
  // sign: i8 to i64, u8 to u64, f32, f64.
  irdl.operation @kernel_arith {
    %op = irdl.any
    %type = irdl.any
    %t = irdl.any
    irdl.attributes { "op" = %op, "type" = %type }
    irdl.operands(a: %t, b: %t)
    irdl.results(r: %t)
  }
  irdl.operation @kernel_compare {
    %op = irdl.any
    %type = irdl.any
    %t = irdl.any
    %bool = irdl.is i8
    irdl.attributes { "op" = %op, "type" = %type }
    irdl.operands(a: %t, b: %t)
    irdl.results(r: %bool)
  }
  irdl.operation @kernel_unary {
    %op = irdl.any
    %type = irdl.any
    %t = irdl.any
    irdl.attributes { "op" = %op, "type" = %type }
    irdl.operands(a: %t)
    irdl.results(r: %t)
  }
  irdl.operation @kernel_fma {
    %t = irdl.any
    irdl.operands(a: %t, b: %t, c: %t)
    irdl.results(r: %t)
  }
  irdl.operation @kernel_select {
    %bool = irdl.is i8
    %t = irdl.any
    irdl.operands(a: %bool, b: %t, c: %t)
    irdl.results(r: %t)
  }
  // A `Bool` (a byte) as the bit a branch takes.
  irdl.operation @kernel_truth {
    %bool = irdl.is i8
    %bit = irdl.is i1
    irdl.operands(a: %bool)
    irdl.results(r: %bit)
  }
  // The value as another number type, and its bits as another type.
  irdl.operation @kernel_cast {
    %from = irdl.any
    %to = irdl.any
    %a = irdl.any
    %b = irdl.any
    irdl.attributes { "from" = %from, "to" = %to }
    irdl.operands(a: %a)
    irdl.results(r: %b)
  }
  irdl.operation @kernel_bits {
    %a = irdl.any
    %b = irdl.any
    irdl.operands(a: %a)
    irdl.results(r: %b)
  }
  // A mathematical function of one, two or three numbers, by its name.
  irdl.operation @kernel_math {
    %name = irdl.any
    %f32 = irdl.is f32
    %f64 = irdl.is f64
    %t = irdl.any_of(%f32, %f64)
    irdl.attributes { "name" = %name }
    irdl.operands(a: variadic %t)
    irdl.results(r: %t)
  }
  // Every thread of the block meets here.
  irdl.operation @kernel_sync {}
  // Thread `%0` failed: the first to say so is the one reported.
  irdl.operation @kernel_fail {
    %int = irdl.is i64
    %ref = irdl.base @dovy::@ref
    irdl.operands(a: %int, b: %ref)
  }
}

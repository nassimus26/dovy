// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The `dovy.kernel` dialect (chapter 21.8), for `mlir-opt --irdl-file`:
// what each operation takes and gives. A kernel is a `func.func` with the
// attribute `dovy.kernel`, its blocks joined by `cf.br` and
// `cf.cond_br`. An address is a `!dovy.ref`, whatever memory it is in.
// A check that fails (an overflow, a division by zero, a conversion that
// loses the value) ends the thread as `dovy.kernel.fail` does.
irdl.dialect @dovy {
  irdl.type @ref

  // `what` is global, local, block, blockSize or gridSize, along `axis`.
  irdl.operation @"kernel.thread" {
    %name = irdl.any
    %axis = irdl.any
    %int = irdl.is i64
    irdl.attributes { "what" = %name, "axis" = %axis }
    irdl.results(%int)
  }
  // Whether a thread is past the last one of the launch.
  irdl.operation @"kernel.past" {
    %int = irdl.is i64
    %bit = irdl.is i1
    irdl.operands(%int, %int)
    irdl.results(%bit)
  }
  irdl.operation @"kernel.slot" {
    %bytes = irdl.any
    %align = irdl.any
    %ref = irdl.base @ref
    irdl.attributes { "bytes" = %bytes, "align" = %align }
    irdl.results(%ref)
  }
  // An array the block's threads share.
  irdl.operation @"kernel.shared" {
    %index = irdl.any
    %ref = irdl.base @ref
    irdl.attributes { "index" = %index }
    irdl.results(%ref)
  }
  irdl.operation @"kernel.constant" {
    %value = irdl.any
    %i8 = irdl.is i8
    %i16 = irdl.is i16
    %i32 = irdl.is i32
    %i64 = irdl.is i64
    %f32 = irdl.is f32
    %f64 = irdl.is f64
    %number = irdl.any_of(%i8, %i16, %i32, %i64, %f32, %f64)
    irdl.attributes { "value" = %value }
    irdl.results(%number)
  }
  // The address `offset` bytes on, and the one `n` steps on.
  irdl.operation @"kernel.field" {
    %offset = irdl.any
    %ref = irdl.base @ref
    irdl.attributes { "offset" = %offset }
    irdl.operands(%ref)
    irdl.results(%ref)
  }
  irdl.operation @"kernel.offset" {
    %step = irdl.any
    %ref = irdl.base @ref
    %int = irdl.is i64
    irdl.attributes { "step" = %step }
    irdl.operands(%ref, %int)
    irdl.results(%ref)
  }
  irdl.operation @"kernel.load" {
    %ref = irdl.base @ref
    %value = irdl.any
    irdl.operands(%ref)
    irdl.results(%value)
  }
  irdl.operation @"kernel.store" {
    %value = irdl.any
    %ref = irdl.base @ref
    irdl.operands(%value, %ref)
  }
  irdl.operation @"kernel.copy" {
    %bytes = irdl.any
    %ref = irdl.base @ref
    irdl.attributes { "bytes" = %bytes }
    irdl.operands(%ref, %ref)
  }
  // `type` is the numbers' type in Dovy, which says whether they have a
  // sign: i8 to i64, u8 to u64, f32, f64.
  irdl.operation @"kernel.arith" {
    %op = irdl.any
    %type = irdl.any
    %t = irdl.any
    irdl.attributes { "op" = %op, "type" = %type }
    irdl.operands(%t, %t)
    irdl.results(%t)
  }
  irdl.operation @"kernel.compare" {
    %op = irdl.any
    %type = irdl.any
    %t = irdl.any
    %bool = irdl.is i8
    irdl.attributes { "op" = %op, "type" = %type }
    irdl.operands(%t, %t)
    irdl.results(%bool)
  }
  irdl.operation @"kernel.unary" {
    %op = irdl.any
    %type = irdl.any
    %t = irdl.any
    irdl.attributes { "op" = %op, "type" = %type }
    irdl.operands(%t)
    irdl.results(%t)
  }
  irdl.operation @"kernel.fma" {
    %t = irdl.any
    irdl.operands(%t, %t, %t)
    irdl.results(%t)
  }
  irdl.operation @"kernel.select" {
    %bool = irdl.is i8
    %t = irdl.any
    irdl.operands(%bool, %t, %t)
    irdl.results(%t)
  }
  // A `Bool` (a byte) as the bit a branch takes.
  irdl.operation @"kernel.truth" {
    %bool = irdl.is i8
    %bit = irdl.is i1
    irdl.operands(%bool)
    irdl.results(%bit)
  }
  // The value as another number type, and its bits as another type.
  irdl.operation @"kernel.cast" {
    %from = irdl.any
    %to = irdl.any
    %a = irdl.any
    %b = irdl.any
    irdl.attributes { "from" = %from, "to" = %to }
    irdl.operands(%a)
    irdl.results(%b)
  }
  irdl.operation @"kernel.bits" {
    %a = irdl.any
    %b = irdl.any
    irdl.operands(%a)
    irdl.results(%b)
  }
  // A mathematical function of one, two or three numbers, by its name.
  irdl.operation @"kernel.math" {
    %name = irdl.any
    %f32 = irdl.is f32
    %f64 = irdl.is f64
    %t = irdl.any_of(%f32, %f64)
    irdl.attributes { "name" = %name }
    irdl.operands(variadic %t)
    irdl.results(%t)
  }
  // Every thread of the block meets here.
  irdl.operation @"kernel.sync" {}
  // Thread `%0` failed: the first to say so is the one reported.
  irdl.operation @"kernel.fail" {
    %int = irdl.is i64
    %ref = irdl.base @ref
    irdl.operands(%int, %ref)
  }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// `dovy_crypto_on(f, with, top)` calls `f(with)` with the stack that ends
// at `top`: a task's own is too small for the operations with large keys,
// and none of them waits.

    .globaltype __stack_pointer, i32
    .section .text.dovy_crypto_on,"",@
    .globl dovy_crypto_on
    .type dovy_crypto_on,@function
dovy_crypto_on:
    .functype dovy_crypto_on (i32, i32, i32) -> ()
    .local i32
    global.get __stack_pointer
    local.set 3
    local.get 2
    global.set __stack_pointer
    local.get 1
    local.get 0
    call_indirect (i32) -> ()
    local.get 3
    global.set __stack_pointer
    end_function

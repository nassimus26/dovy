// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The runtime looks at the stack of a running program from a signal
//! handler, so whatever the registers hold there, it may read that stack
//! only (chapter 20.9).

#[path = "../../dovy_runtime/src/walk.rs"]
mod walk;

/// Where the code of these stacks lies.
const CODE: (usize, usize) = (0x1000, 0x2000);

fn frames(stack: &[usize], fp: usize) -> Vec<usize> {
    let sp = stack.as_ptr() as usize;
    let mut out = [0; walk::DEPTH];
    // SAFETY: the stack is the slice.
    let n = unsafe { walk::walk(CODE, sp, fp, sp + stack.len() * 8, &mut out, 0) };
    out[..n].to_vec()
}

#[test]
fn a_register_that_is_no_frame_pointer_is_not_followed() {
    let mut stack = vec![0usize; 32];
    let at = |i: usize, s: &[usize]| s.as_ptr() as usize + i * 8;
    (stack[4], stack[5]) = (at(10, &stack), 0x1100);
    (stack[10], stack[11]) = (0, 0x1200);
    let whole = [0x1100, 0x1200];
    assert_eq!(frames(&stack, at(4, &stack)), whole);
    // Code that keeps no frame pointer computes in its register, on x86-64.
    let end = at(32, &stack);
    for fp in [0, 1, 8, 16, end - 8, end, end + 8, usize::MAX, usize::MAX - 7, usize::MAX - 15, usize::MAX - 23] {
        assert_eq!(frames(&stack, fp), whole, "from {fp:#x}");
    }
    // The same where a frame says such a word came before it.
    stack[10] = usize::MAX - 15;
    assert_eq!(frames(&stack, at(4, &stack))[0], 0x1100);
}

#[test]
fn a_record_that_an_ended_call_left_is_no_frame() {
    let mut stack = vec![0usize; 32];
    let at = |i: usize, s: &[usize]| s.as_ptr() as usize + i * 8;
    // Two frames of the runtime, then two of Dovy.
    (stack[2], stack[3]) = (at(8, &stack), 0x9100);
    (stack[8], stack[9]) = (at(12, &stack), 0x9200);
    (stack[12], stack[13]) = (at(20, &stack), 0x1100);
    (stack[20], stack[21]) = (0, 0x1200);
    // Between them, what an earlier call wrote and nothing has written over.
    (stack[4], stack[5]) = (at(20, &stack), 0x1800);
    assert_eq!(frames(&stack, at(2, &stack)), [0x1100, 0x1200]);
    // With no frame pointer, there is no telling.
    assert_eq!(frames(&stack, 0), [0x1800, 0x1200]);
}

#[test]
fn a_stack_that_is_not_known_is_not_read() {
    let mut out = [0; walk::DEPTH];
    for sp in [0, 8, 16, usize::MAX - 7] {
        for fp in [0, usize::MAX - 15] {
            // SAFETY: from `sp` to `sp` there is nothing.
            assert_eq!(unsafe { walk::walk(CODE, sp, fp, sp, &mut out, 0) }, 0);
        }
    }
}

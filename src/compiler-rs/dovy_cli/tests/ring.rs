// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The flight recorder's ring (`src/compiler-rs/dovy_runtime/src/ring.rs`,
//! chapter 20.9).

#[path = "../../dovy_runtime/src/ring.rs"]
mod ring;

use ring::Ring;
use std::collections::VecDeque;

const CODE: usize = 0x5555_5540_0000;

type Noted = (usize, u64, u64, Vec<usize>);

fn events(ring: &Ring) -> Vec<Noted> {
    let (mut out, mut at, mut rest) = (Vec::new(), ring.first, [0usize; 64]);
    while let Some(e) = ring.read(at, &mut rest, CODE) {
        out.push((e.kind, e.time, e.value, rest[..e.count].to_vec()));
        at = e.next;
    }
    assert_eq!(at, ring.end);
    out
}

/// What is read is what was noted, the newest of it: any number, frames
/// anywhere, however often the ring went round; and a copy of its end, in a
/// ring of another size, reads the same.
#[test]
fn the_ring_gives_back_what_was_noted() {
    let mut state = 7u64;
    let mut next = || {
        state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        state ^ state >> 29
    };
    let mut bytes = vec![0u8; 1 << 14];
    let mut ring = Ring { bytes: bytes.as_mut_ptr(), room: bytes.len(), first: 0, end: 0 };
    let mut noted: VecDeque<Noted> = VecDeque::new();
    for i in 0..5000u64 {
        let rest: Vec<usize> = (0..next() % 65)
            .map(|_| match next() % 8 {
                0 => next() as usize,
                1 => [0, usize::MAX, 1 << 63][next() as usize % 3],
                _ => CODE + next() as usize % 0x80_0000,
            })
            .collect();
        let e = (next() as usize % 9, i << (next() % 20), next() >> (next() % 64), rest);
        ring.add(e.0, e.1, e.2, &e.3, CODE);
        noted.push_back(e);
        if i % 97 == 0 || i < 40 {
            let kept = events(&ring);
            assert!(kept.len() >= noted.len().min(15), "{} of {}", kept.len(), noted.len());
            noted.drain(..noted.len() - kept.len());
            assert_eq!(noted, kept);
            let skipped = kept.len() / 3;
            let (mut at, mut rest) = (ring.first, [0usize; 64]);
            for _ in 0..skipped {
                at = ring.read(at, &mut rest, CODE).unwrap().next;
            }
            let mut some = vec![0u8; (ring.end - at).next_power_of_two()];
            let mut copy = Ring { bytes: some.as_mut_ptr(), room: some.len(), first: 0, end: 0 };
            ring.copy(at, &mut copy);
            assert_eq!(events(&copy), kept[skipped..]);
        }
    }
}

/// A stack of a program takes less than half of what its addresses would, so
/// the ring fills less than half as fast.
#[test]
fn a_stack_takes_few_bytes() {
    let mut bytes = vec![0u8; 1 << 14];
    let mut ring = Ring { bytes: bytes.as_mut_ptr(), room: bytes.len(), first: 0, end: 0 };
    let stack: Vec<usize> = (0..30).map(|i| CODE + (i * 0x9_1357) % 0x50_0000).collect();
    ring.add(0, 30_000_000_000, 0, &stack, CODE);
    assert!(ring.end < 30 * 8 / 2, "{} bytes", ring.end);
}

/// Bytes that are no event end the reading: a crash while one was added.
#[test]
fn a_damaged_ring_ends_the_reading() {
    for damage in [0u8, 1, 3, 0x80, 0xff] {
        for at in 0..40 {
            let mut bytes = vec![0u8; 1 << 10];
            let mut ring = Ring { bytes: bytes.as_mut_ptr(), room: bytes.len(), first: 0, end: 0 };
            for i in 0..5 {
                ring.add(1, i, i, &[CODE, CODE + 9], CODE);
            }
            // SAFETY: the ring's own byte.
            unsafe { *ring.bytes.add(at) = damage };
            let (mut from, mut rest, mut n) = (0, [0usize; 64], 0);
            while let Some(e) = ring.read(from, &mut rest, CODE) {
                from = e.next;
                n += 1;
            }
            assert!(n <= 10 && from <= ring.end);
        }
    }
}

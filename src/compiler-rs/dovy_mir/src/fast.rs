// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the passes that read every function look things up in: maps with a
//! hash of a few instructions, since their keys are numbers the compiler
//! gave, and the blocks before each block in two vectors.

use std::hash::{BuildHasherDefault, Hasher};

use crate::{Function, Terminator};

pub(crate) type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<Numbers>>;
pub(crate) type HashSet<K> = std::collections::HashSet<K, BuildHasherDefault<Numbers>>;

/// Multiplies in each number; the end mixes the high bits, which hold the
/// most, into the low ones, which choose the place in the table.
#[derive(Default)]
pub(crate) struct Numbers(u64);

impl Hasher for Numbers {
    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            self.write_u64(u64::from_le_bytes(word));
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.write_u64(n.into());
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(n.into());
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(23) ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }
}

/// The blocks that go on to each block, in their order.
pub(crate) struct Before {
    /// Where those of each block start in `all`, and where the last end.
    start: Vec<usize>,
    all: Vec<usize>,
}

impl Before {
    /// Counting only the blocks that `counts` does.
    pub(crate) fn of(f: &Function, counts: impl Fn(usize) -> bool) -> Before {
        let to = |b: usize| {
            let (one, two) = match &f.blocks[b].term {
                Terminator::Goto(to) => (Some(to), None),
                Terminator::Branch { then, els, .. } => (Some(then), Some(els)),
                _ => (None, None),
            };
            one.into_iter().chain(two).map(|t| t.0 as usize)
        };
        let from = || (0..f.blocks.len()).filter(|b| counts(*b));
        let mut start = vec![0; f.blocks.len() + 1];
        for t in from().flat_map(to) {
            start[t + 1] += 1;
        }
        for b in 0..f.blocks.len() {
            start[b + 1] += start[b];
        }
        let mut next = start.clone();
        let mut all = vec![0; start[f.blocks.len()]];
        for b in from() {
            for t in to(b) {
                all[next[t]] = b;
                next[t] += 1;
            }
        }
        Before { start, all }
    }
}

impl std::ops::Index<usize> for Before {
    type Output = [usize];

    fn index(&self, b: usize) -> &[usize] {
        &self.all[self.start[b]..self.start[b + 1]]
    }
}

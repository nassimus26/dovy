// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in Rust at its best: the two rows, each filled in two passes.
// The first takes what comes from the row above, the second what comes from
// the left, both eight cells at a time.

use std::arch::x86_64::*;

// No word is longer than 64 letters; a row has room for whole vectors.
type Row = [i32; 80];

#[inline(always)]
fn load(row: &[i32]) -> __m256i {
    let eight: &[i32; 8] = row.first_chunk().unwrap();
    unsafe { _mm256_loadu_si256(eight.as_ptr().cast()) }
}

#[inline(always)]
fn store(row: &mut [i32], x: __m256i) {
    let eight: &mut [i32; 8] = row.first_chunk_mut().unwrap();
    unsafe { _mm256_storeu_si256(eight.as_mut_ptr().cast(), x) }
}

#[target_feature(enable = "avx2")]
fn distance(a: &[u8], b: &[u8]) -> i64 {
    let (s, t) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let m = s.len();
    let (mut letters, mut above, mut below): (Row, Row, Row) = ([0; 80], [0; 80], [0; 80]);
    let (mut prev, mut curr) = (&mut above, &mut below);
    for (letter, &c) in letters.iter_mut().zip(s) {
        *letter = c as i32;
    }
    for (j, p) in prev.iter_mut().enumerate() {
        *p = j as i32;
    }
    let (one, two, four) = (_mm256_set1_epi32(1), _mm256_set1_epi32(2), _mm256_set1_epi32(4));
    let steps = _mm256_setr_epi32(1, 2, 3, 4, 5, 6, 7, 8);
    let by1 = _mm256_setr_epi32(0, 0, 1, 2, 3, 4, 5, 6);
    let by2 = _mm256_setr_epi32(0, 0, 0, 1, 2, 3, 4, 5);
    let by4 = _mm256_setr_epi32(0, 0, 0, 0, 0, 1, 2, 3);
    for (i, &c) in t.iter().enumerate() {
        let c = _mm256_set1_epi32(c as i32);
        for j in (0..m).step_by(8) {
            // -1 where the letters are the same.
            let same = _mm256_cmpeq_epi32(load(&letters[j..]), c);
            let diagonal = _mm256_add_epi32(load(&prev[j..]), same);
            store(&mut curr[j + 1..], _mm256_add_epi32(_mm256_min_epi32(load(&prev[j + 1..]), diagonal), one));
        }
        // What comes from the left: the smallest so far, plus one for each
        // step from it, by steps of one, two and four, then from the eight
        // cells before.
        curr[0] = i as i32 + 1;
        let mut left = _mm256_set1_epi32(curr[0]);
        for j in (1..m + 1).step_by(8) {
            let mut x = load(&curr[j..]);
            x = _mm256_min_epi32(x, _mm256_add_epi32(_mm256_permutevar8x32_epi32(x, by1), one));
            x = _mm256_min_epi32(x, _mm256_add_epi32(_mm256_permutevar8x32_epi32(x, by2), two));
            x = _mm256_min_epi32(x, _mm256_add_epi32(_mm256_permutevar8x32_epi32(x, by4), four));
            x = _mm256_min_epi32(x, _mm256_add_epi32(left, steps));
            store(&mut curr[j..], x);
            left = _mm256_permutevar8x32_epi32(x, _mm256_set1_epi32(7));
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[m] as i64
}

fn main() {
    let size: usize = std::env::args().nth(1).map(|s| s.parse().unwrap()).unwrap_or(60);
    let letters = [b'a', b'b', b'c', b'd'];
    let mut words: Vec<Vec<u8>> = Vec::new();
    let mut x: i64 = 1;
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        let len = 8 + x % 57;
        let mut w = Vec::new();
        for _ in 0..len {
            x = x * 48271 % 2147483647;
            w.push(letters[(x % 4) as usize]);
        }
        words.push(w);
    }
    let mut sum: i64 = 0;
    let mut pairs: i64 = 0;
    for i in 0..words.len() {
        for j in i + 1..words.len() {
            // Every x86-64-v3 machine has AVX2.
            sum += unsafe { distance(&words[i], &words[j]) };
            pairs += 1;
        }
    }
    println!("{} {}", pairs, sum);
}

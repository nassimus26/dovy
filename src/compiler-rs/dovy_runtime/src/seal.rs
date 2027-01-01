// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! ChaCha20-Poly1305 (RFC 8439), for an encrypted recording
//! (`--record-key`, chapter 33.4). The runtime links no cryptographic
//! library unless the program asks for one, and a recorded program need
//! not. Neither a branch nor an address depends on a secret.

pub(crate) const TAG: usize = 16;

fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn quarter(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

/// The key stream's block `counter`.
fn block(key: &[u8; 32], nonce: &[u8; 12], counter: u32) -> [u8; 64] {
    let mut start = [0u32; 16];
    start[..4].copy_from_slice(&[0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574]);
    for i in 0..8 {
        start[4 + i] = word(&key[4 * i..]);
    }
    start[12] = counter;
    for i in 0..3 {
        start[13 + i] = word(&nonce[4 * i..]);
    }
    let mut s = start;
    for _ in 0..10 {
        quarter(&mut s, 0, 4, 8, 12);
        quarter(&mut s, 1, 5, 9, 13);
        quarter(&mut s, 2, 6, 10, 14);
        quarter(&mut s, 3, 7, 11, 15);
        quarter(&mut s, 0, 5, 10, 15);
        quarter(&mut s, 1, 6, 11, 12);
        quarter(&mut s, 2, 7, 8, 13);
        quarter(&mut s, 3, 4, 9, 14);
    }
    let mut out = [0u8; 64];
    for i in 0..16 {
        out[4 * i..4 * i + 4].copy_from_slice(&s[i].wrapping_add(start[i]).to_le_bytes());
    }
    out
}

/// Encrypt or decrypt `data` in place: the key stream from block 1.
fn cipher(key: &[u8; 32], nonce: &[u8; 12], data: &mut [u8]) {
    for (i, part) in data.chunks_mut(64).enumerate() {
        let stream = block(key, nonce, 1 + i as u32);
        for (d, k) in part.iter_mut().zip(stream) {
            *d ^= k;
        }
    }
}

/// Poly1305, in five limbs of 26 bits.
struct Poly {
    r: [u64; 5],
    h: [u64; 5],
    pad: [u32; 4],
}

const LIMB: u64 = 0x3ff_ffff;

impl Poly {
    fn new(key: &[u8]) -> Poly {
        Poly {
            r: [
                u64::from(word(key)) & 0x3ff_ffff,
                u64::from(word(&key[3..]) >> 2) & 0x3ff_ff03,
                u64::from(word(&key[6..]) >> 4) & 0x3ff_c0ff,
                u64::from(word(&key[9..]) >> 6) & 0x3f0_3fff,
                u64::from(word(&key[12..]) >> 8) & 0x00f_ffff,
            ],
            h: [0; 5],
            pad: [word(&key[16..]), word(&key[20..]), word(&key[24..]), word(&key[28..])],
        }
    }

    /// `bytes`, then zeros up to a whole number of 16.
    fn padded(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(16) {
            let mut m = [0u8; 16];
            m[..part.len()].copy_from_slice(part);
            self.whole(&m);
        }
    }

    fn whole(&mut self, m: &[u8; 16]) {
        let (r, h) = (&self.r, &mut self.h);
        h[0] += u64::from(word(m)) & LIMB;
        h[1] += u64::from(word(&m[3..]) >> 2) & LIMB;
        h[2] += u64::from(word(&m[6..]) >> 4) & LIMB;
        h[3] += u64::from(word(&m[9..]) >> 6) & LIMB;
        h[4] += u64::from(word(&m[12..]) >> 8) | 1 << 24;
        // h * r modulo 2^130 - 5: a limb past the fifth comes back times 5.
        let mut d = [0u64; 5];
        for (i, a) in h.iter().enumerate() {
            for (j, b) in r.iter().enumerate() {
                d[(i + j) % 5] += a * b * if i + j >= 5 { 5 } else { 1 };
            }
        }
        let mut carry = 0;
        for i in 0..5 {
            d[i] += carry;
            carry = d[i] >> 26;
            h[i] = d[i] & LIMB;
        }
        h[0] += carry * 5;
        h[1] += h[0] >> 26;
        h[0] &= LIMB;
    }

    fn finish(self) -> [u8; TAG] {
        let mut h = self.h;
        // Every limb below 2^26, twice, since the last carry comes back.
        for _ in 0..2 {
            let mut carry = 0;
            for limb in &mut h {
                *limb += carry;
                carry = *limb >> 26;
                *limb &= LIMB;
            }
            h[0] += carry * 5;
        }
        // h - p, taken when h is not below p.
        let mut g = [0u64; 5];
        let mut carry = 5;
        for i in 0..5 {
            g[i] = h[i] + carry;
            carry = g[i] >> 26;
            g[i] &= LIMB;
        }
        let take = 0u64.wrapping_sub(carry);
        for i in 0..5 {
            h[i] = (h[i] & !take) | (g[i] & take);
        }
        let low = h[0] | h[1] << 26 | h[2] << 52;
        let high = h[2] >> 12 | h[3] << 14 | h[4] << 40;
        let words = [low as u32, (low >> 32) as u32, high as u32, (high >> 32) as u32];
        let mut out = [0u8; TAG];
        let mut carry = 0u64;
        for i in 0..4 {
            carry += u64::from(words[i]) + u64::from(self.pad[i]);
            out[4 * i..4 * i + 4].copy_from_slice(&(carry as u32).to_le_bytes());
            carry >>= 32;
        }
        out
    }
}

fn tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], sealed: &[u8]) -> [u8; TAG] {
    let mut poly = Poly::new(&block(key, nonce, 0)[..32]);
    poly.padded(aad);
    poly.padded(sealed);
    let mut sizes = [0u8; 16];
    sizes[..8].copy_from_slice(&(aad.len() as u64).to_le_bytes());
    sizes[8..].copy_from_slice(&(sealed.len() as u64).to_le_bytes());
    poly.whole(&sizes);
    poly.finish()
}

/// Encrypt `data` in place; the tag that goes after it.
pub(crate) fn seal(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], data: &mut [u8]) -> [u8; TAG] {
    cipher(key, nonce, data);
    tag(key, nonce, aad, data)
}

/// Decrypt `data` in place when `given` is its tag; else leave it.
pub(crate) fn open(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], data: &mut [u8], given: &[u8]) -> bool {
    let want = tag(key, nonce, aad, data);
    let same = given.len() == TAG && want.iter().zip(given).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
    if same {
        cipher(key, nonce, data);
    }
    same
}

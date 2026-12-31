// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in JavaScript at its best: a base in a byte, and 32-bit
// operators where the key fits in 32 bits.

// x * 48271 % 2147483647 without `%`, which is slow above 32 bits. The product
// stays below 2^53, so every step is exact.
function step(x) {
  const p = x * 48271;
  return p - Math.floor(p / 2147483647) * 2147483647;
}

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;

function count(seq, k) {
  const counts = new Map();
  const mod = 4 ** k;
  let key = 0;
  for (let i = 0; i < seq.length; i++) {
    if (k < 16) key = ((key << 2) | seq[i]) & (mod - 1);
    else key = (key % (mod / 4)) * 4 + seq[i];
    if (i < k - 1) continue;
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return counts;
}

const seq = new Uint8Array(size);
let x = 1;
for (let i = 0; i < size; i++) {
  x = step(x);
  seq[i] = Math.floor(x / 8) % 4;
}
const target = [2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3];
for (const k of [1, 2, 3, 4, 6, 12, 18]) {
  const counts = count(seq, k);
  let best = 0;
  for (const n of counts.values()) if (n > best) best = n;
  let key = 0;
  for (let j = 0; j < k; j++) key = key * 4 + target[j];
  console.log(`${k} ${counts.size} ${best} ${counts.get(key) ?? 0}`);
}

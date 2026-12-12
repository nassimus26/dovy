// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in JavaScript, written as main.dovy is, with a Map. The
// 36-bit keys of k = 18 pass 32 bits, so keys are numbers built with
// multiplication rather than the 32-bit shift operators.

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;

function count(seq, k) {
  const counts = new Map();
  const mod = 4 ** k;
  let key = 0;
  for (let i = 0; i < seq.length; i++) {
    key = (key * 4 + seq[i]) % mod;
    if (i >= k - 1) counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return counts;
}

const seq = [];
let x = 1;
for (let i = 0; i < size; i++) {
  x = (x * 48271) % 2147483647;
  seq.push(Math.floor(x / 8) % 4);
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

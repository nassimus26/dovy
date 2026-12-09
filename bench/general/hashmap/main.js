// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in JavaScript, written as main.dovy is, with a Map.

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
const range = Math.floor(size / 2) + 1;
const counts = new Map();
let x = 1;
for (let i = 0; i < size; i++) {
  x = (x * 48271) % 2147483647;
  const k = x % range;
  counts.set(k, (counts.get(k) ?? 0) + 1);
}
let hits = 0, total = 0;
for (let k = 0; k < range; k++) {
  const c = counts.get(k);
  if (c !== undefined) {
    hits++;
    total += (c * k) % 1000;
  }
}
console.log(`${counts.size} ${hits} ${total}`);

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in JavaScript at its best: the numbers in a Float64Array, which is
// sorted without calling a function for each pair.

// x * 48271 % 2147483647 without `%`, which is slow above 32 bits. The product
// stays below 2^53, so every step is exact.
function step(x) {
  const p = x * 48271;
  return p - Math.floor(p / 2147483647) * 2147483647;
}

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
let x = 1;
const records = [];
const numbers = new Float64Array(size);
for (let i = 0; i < size; i++) {
  x = step(x);
  records.push({ id: i, score: x % 1000 });
  numbers[i] = x;
}
const byScore = records.slice().sort((a, b) => a.score - b.score);
let check = 0;
for (const r of byScore) check = (check * 31 + r.id) % 1000000007;
const sorted = numbers.slice().sort();
console.log(`${check} ${sorted[0]} ${sorted[size >> 1]} ${sorted[size - 1]}`);

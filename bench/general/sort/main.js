// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in JavaScript, written as main.dovy is, with the standard stable
// sort.

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
let x = 1;
const records = [];
const numbers = [];
for (let i = 0; i < size; i++) {
  x = (x * 48271) % 2147483647;
  records.push({ id: i, score: x % 1000 });
  numbers.push(x);
}
const byScore = records.slice().sort((a, b) => a.score - b.score);
let check = 0;
for (const r of byScore) check = (check * 31 + r.id) % 1000000007;
const sorted = numbers.slice().sort((a, b) => a - b);
console.log(`${check} ${sorted[0]} ${sorted[size >> 1]} ${sorted[size - 1]}`);

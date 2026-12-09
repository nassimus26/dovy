// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in JavaScript, written as main.dovy is, with array methods.

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
let x = 1;
const xs = [];
for (let i = 0; i < size; i++) {
  x = (x * 48271) % 2147483647;
  xs.push(x % 100000);
}
let result = 0;
for (let round = 1; round <= 10; round++) {
  const r = xs.map((v) => v * round + 1).filter((v) => v % 2 === 0).map((v) => v / 2)
    .reduce((a, b) => (a + b) % 1000000007, 0);
  result = (result + r) % 1000000007;
}
console.log(String(result));

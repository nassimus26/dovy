// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in JavaScript at its best: the same steps in one loop, without the
// lists that map and filter make between two steps.

// x * 48271 % 2147483647 without `%`, which is slow above 32 bits. The product
// stays below 2^53, so every step is exact.
function step(x) {
  const p = x * 48271;
  return p - Math.floor(p / 2147483647) * 2147483647;
}

function pass(xs, round) {
  let r = 0;
  for (let i = 0; i < xs.length; i++) {
    const v = xs[i] * round + 1;
    if ((v & 1) === 0) r = (r + (v >> 1)) % 1000000007;
  }
  return r;
}

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
const xs = new Int32Array(size);
let x = 1;
for (let i = 0; i < size; i++) {
  x = step(x);
  xs[i] = x % 100000;
}
let result = 0;
for (let round = 1; round <= 10; round++) result = (result + pass(xs, round)) % 1000000007;
console.log(String(result));

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Clamping an array of f32 between two bounds, 200 times over, in JavaScript:
// a Float32Array and a plain loop (JavaScript has no vectors).

function clampAll(xs, lo, hi) {
  for (let i = 0; i < xs.length; i++) {
    const x = xs[i];
    if (x < lo) xs[i] = lo;
    else if (x > hi) xs[i] = hi;
  }
}

const n = Number(process.argv[2] ?? 1000);
const xs = new Float32Array(n);
for (let i = 0; i < n; i++) xs[i] = (i % 23) - 11;
let total = 0;
for (let k = 0; k < 200; k++) {
  const bound = 10 - (k % 10);
  clampAll(xs, -bound, bound);
  total += xs[k % n];
}
let sum = 0;
for (const x of xs) sum += x;
console.log(total);
console.log(sum);

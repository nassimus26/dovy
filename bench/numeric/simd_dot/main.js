// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product in JavaScript, written as main.dovy is, on typed arrays.

function dot(a, b) {
  let sum = 0;
  for (let i = 0; i < a.length; i++) sum = Math.fround(sum + a[i] * b[i]);
  return sum;
}

const n = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
const a = new Float32Array(n), b = new Float32Array(n);
for (let i = 0; i < n; i++) {
  a[i] = (i % 7) * 0.5;
  b[i] = (i % 5) * 0.25;
}
let total = 0;
for (let k = 0; k < 200; k++) total += dot(a, b);
console.log(String(total));

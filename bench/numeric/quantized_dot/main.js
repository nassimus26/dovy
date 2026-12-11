// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product of two vectors of signed bytes in JavaScript, on typed
// arrays, summed in 32 bits as main.dovy's lanes are.

function dot(a, b) {
  let sum = 0;
  for (let i = 0; i < a.length; i++) sum = (sum + a[i] * b[i]) | 0;
  return sum;
}

const n = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
const a = new Int8Array(n), b = new Int8Array(n);
for (let i = 0; i < n; i++) {
  a[i] = i % 251 - 125;
  b[i] = i % 241 - 120;
}
let total = 0;
for (let k = 0; k < 1000; k++) total += dot(a, b);
console.log(String(total));

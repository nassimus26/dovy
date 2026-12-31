// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// quantized-dot in JavaScript at its best: four sums of 32 bits at a time.

function dot(a, b) {
  let s0 = 0, s1 = 0, s2 = 0, s3 = 0;
  const n = a.length;
  for (let i = 0; i + 4 <= n; i += 4) {
    s0 = (s0 + Math.imul(a[i], b[i])) | 0;
    s1 = (s1 + Math.imul(a[i + 1], b[i + 1])) | 0;
    s2 = (s2 + Math.imul(a[i + 2], b[i + 2])) | 0;
    s3 = (s3 + Math.imul(a[i + 3], b[i + 3])) | 0;
  }
  let sum = (s0 + s1 + s2 + s3) | 0;
  for (let i = n - (n % 4); i < n; i++) sum = (sum + a[i] * b[i]) | 0;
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

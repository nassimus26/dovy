// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// simd-dot in JavaScript at its best: four sums at a time (JavaScript has no
// vectors). A sum that starts at -0 is a double from the start, which the JIT
// needs to know.

function tail(a, b, from) {
  let s = -0;
  for (let i = from; i < a.length; i++) s += a[i] * b[i];
  return s;
}

function dot(a, b) {
  let s0 = -0, s1 = -0, s2 = -0, s3 = -0;
  const n = a.length;
  for (let i = 0; i + 4 <= n; i += 4) {
    s0 = Math.fround(s0 + a[i] * b[i]);
    s1 = Math.fround(s1 + a[i + 1] * b[i + 1]);
    s2 = Math.fround(s2 + a[i + 2] * b[i + 2]);
    s3 = Math.fround(s3 + a[i + 3] * b[i + 3]);
  }
  return s0 + s1 + s2 + s3 + tail(a, b, n - (n % 4));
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

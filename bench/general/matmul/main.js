// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in JavaScript, written as main.dovy is, with three Float64Arrays.

const n = process.argv.length > 2 ? Number(process.argv[2]) : 20;
const a = new Float64Array(n * n);
const b = new Float64Array(n * n);
const c = new Float64Array(n * n);
for (let i = 0; i < n * n; i++) {
  a[i] = (i % 7) + 1;
  b[i] = (i % 5) - 1;
}
for (let i = 0; i < n; i++) {
  for (let k = 0; k < n; k++) {
    const x = a[i * n + k];
    for (let j = 0; j < n; j++) {
      c[i * n + j] = c[i * n + j] + x * b[k * n + j];
    }
  }
}
let sum = 0;
let trace = 0;
for (let i = 0; i < n * n; i++) sum += c[i];
for (let i = 0; i < n; i++) trace += c[i * n + i];
console.log(`${Math.trunc(sum)} ${Math.trunc(trace)}`);

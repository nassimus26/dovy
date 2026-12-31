// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in JavaScript at its best: four turns of the middle loop at once.

// Four rows of `b` at a time, so that a row of `c` is read and written once
// for the four.
function addRows(n, c, to, a, at, b, from) {
  const x0 = a[at], x1 = a[at + 1], x2 = a[at + 2], x3 = a[at + 3];
  const b1 = from + n, b2 = b1 + n, b3 = b2 + n;
  for (let j = 0; j < n; j++) {
    c[to + j] = c[to + j] + x0 * b[from + j] + x1 * b[b1 + j] + x2 * b[b2 + j] + x3 * b[b3 + j];
  }
}

const n = process.argv.length > 2 ? Number(process.argv[2]) : 20;
const a = new Float64Array(n * n);
const b = new Float64Array(n * n);
const c = new Float64Array(n * n);
for (let i = 0; i < n * n; i++) {
  a[i] = (i % 7) + 1;
  b[i] = (i % 5) - 1;
}
for (let i = 0; i < n; i++) {
  let k = 0;
  for (; k + 4 <= n; k += 4) addRows(n, c, i * n, a, i * n + k, b, k * n);
  for (; k < n; k++) {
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

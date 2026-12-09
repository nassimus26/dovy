// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in JavaScript, written as main.dovy is.

function a(i, j) {
  return 1.0 / (((i + j) * (i + j + 1)) / 2 + i + 1);
}

function times(v, out) {
  const n = v.length;
  for (let i = 0; i < n; i++) {
    let sum = 0;
    for (let j = 0; j < n; j++) sum += a(i, j) * v[j];
    out[i] = sum;
  }
}

function timesTransposed(v, out) {
  const n = v.length;
  for (let i = 0; i < n; i++) {
    let sum = 0;
    for (let j = 0; j < n; j++) sum += a(j, i) * v[j];
    out[i] = sum;
  }
}

function timesAtA(v, out, tmp) {
  times(v, tmp);
  timesTransposed(tmp, out);
}

const n = process.argv.length > 2 ? Number(process.argv[2]) : 100;
const u = new Float64Array(n).fill(1), v = new Float64Array(n), tmp = new Float64Array(n);
for (let k = 0; k < 10; k++) {
  timesAtA(u, v, tmp);
  timesAtA(v, u, tmp);
}
let vbv = 0, vv = 0;
for (let i = 0; i < n; i++) {
  vbv += u[i] * v[i];
  vv += v[i] * v[i];
}
console.log(String(Math.sqrt(vbv / vv)));

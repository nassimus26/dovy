// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// y = a * x + y over f32, 200 times over, in JavaScript: two Float32Arrays and
// a plain loop (JavaScript has no vectors).

function saxpy(a, x, y) {
  for (let i = 0; i < y.length; i++) y[i] = a * x[i] + y[i];
}

const n = Number(process.argv[2] ?? 1000);
const x = new Float32Array(n), y = new Float32Array(n);
for (let i = 0; i < n; i++) {
  x[i] = (i % 13) * 0.25;
  y[i] = i % 7;
}
for (let k = 0; k < 200; k++) saxpy(k % 2 === 0 ? 0.5 : -0.5, x, y);
let sum = 0;
for (const v of y) sum += v;
console.log(sum);

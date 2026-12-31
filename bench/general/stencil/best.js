// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in JavaScript at its best: a function for the inner cells of a row.

function inner(out, up, mid, down) {
  for (let j = 1; j < out.length - 1; j++) {
    out[j] = (up[j] + down[j] + mid[j - 1] + mid[j + 1] + mid[j]) * 0.2;
  }
}

const n = process.argv.length > 2 ? Number(process.argv[2]) : 20;
let grid = [];
let next = [];
for (let i = 0; i < n; i++) {
  const row = new Float64Array(n);
  for (let j = 0; j < n; j++) row[j] = (i * 31 + j * 17) % 10;
  grid.push(row);
  next.push(new Float64Array(n));
}
for (let step = 0; step < 20; step++) {
  for (let i = 1; i < n - 1; i++) inner(next[i], grid[i - 1], grid[i], grid[i + 1]);
  const t = grid;
  grid = next;
  next = t;
}
let sum = 0;
for (const row of grid) {
  for (let j = 0; j < n; j++) sum += row[j];
}
console.log(String(sum));
console.log(String(grid[n >> 1][n >> 1]));

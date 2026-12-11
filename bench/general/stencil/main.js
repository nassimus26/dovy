// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in JavaScript, written as main.dovy is, with two arrays of
// Float64Array rows.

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
  for (let i = 1; i < n - 1; i++) {
    for (let j = 1; j < n - 1; j++) {
      next[i][j] = (grid[i - 1][j] + grid[i + 1][j] + grid[i][j - 1] + grid[i][j + 1] + grid[i][j]) * 0.2;
    }
  }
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

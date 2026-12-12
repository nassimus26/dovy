// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// montecarlo in JavaScript, the loop of main.dovy.

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
let x = 1, inside = 0, under = 0, distance = 0.0;
for (let i = 0; i < size; i++) {
  x = (x * 48271) % 2147483647;
  const u = x / 2147483647.0;
  x = (x * 48271) % 2147483647;
  const v = x / 2147483647.0;
  const d2 = u * u + v * v;
  if (d2 < 1.0) {
    inside++;
    distance += Math.sqrt(d2);
  }
  if (v < u * u) under++;
}
const pi = (4.0 * inside) / size;
console.log(`${inside} ${pi} ${distance} ${under}`);

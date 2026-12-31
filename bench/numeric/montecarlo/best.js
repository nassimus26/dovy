// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// montecarlo in JavaScript at its best: the generator's remainder without `%`,
// which is slow above 32 bits.

function step(x) {
  const p = x * 48271;
  return p - Math.floor(p / 2147483647) * 2147483647;
}

function run(size) {
  let x = 1, inside = 0, under = 0, distance = -0;
  for (let i = 0; i < size; i++) {
    x = step(x);
    const u = x / 2147483647.0;
    x = step(x);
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
}

run(process.argv.length > 2 ? Number(process.argv[2]) : 1000);

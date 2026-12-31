// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in JavaScript at its best: JavaScript cannot hold objects inline in
// an array, so the shapes are three typed arrays, the kind and the two
// numbers, and a switch.

// x * 48271 % 2147483647 without `%`, which is slow above 32 bits. The product
// stays below 2^53, so every step is exact.
function step(x) {
  const p = x * 48271;
  return p - Math.floor(p / 2147483647) * 2147483647;
}

const CIRCLE = 0, SQUARE = 1;

function total(kinds, as, bs) {
  let sum = 0;
  for (let i = 0; i < kinds.length; i++) {
    const a = as[i];
    switch (kinds[i]) {
      case CIRCLE: sum += 3.141592653589793 * a * a; break;
      case SQUARE: sum += a * a; break;
      default: sum += a * bs[i];
    }
  }
  return sum;
}

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
const kinds = new Uint8Array(size), as = new Float64Array(size), bs = new Float64Array(size);
let x = 1;
for (let i = 0; i < size; i++) {
  x = step(x);
  const d = (x % 100) / 10.0;
  kinds[i] = x % 3;
  as[i] = d;
  bs[i] = d / 2.0;
}
let sum = 0;
for (let k = 0; k < 10; k++) sum += total(kinds, as, bs);
console.log(String(sum));

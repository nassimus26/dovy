// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The sum of an array of whole numbers, 500 times over, in JavaScript: a
// Float64Array, since the fast whole numbers of JavaScript have 32 bits, and
// four sums at a time. Every sum stays far below 2^53, so it is exact. A sum
// that starts at -0 is a double from the start, which the JIT needs to know.

function tail(xs, from) {
  let s = -0;
  for (let i = from; i < xs.length; i++) s += xs[i];
  return s;
}

function total(xs) {
  let a = -0, b = -0, c = -0, d = -0;
  const n = xs.length;
  for (let i = 0; i + 4 <= n; i += 4) {
    a += xs[i];
    b += xs[i + 1];
    c += xs[i + 2];
    d += xs[i + 3];
  }
  return a + b + c + d + tail(xs, n - (n % 4));
}

const n = Number(process.argv[2] ?? 1000);
const xs = new Float64Array(n);
for (let i = 0; i < n; i++) xs[i] = (i % 1000) - 500;
let all = 0;
for (let k = 0; k < 500; k++) all += total(xs) + k;
console.log(all);

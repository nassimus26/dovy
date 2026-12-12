// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in JavaScript, written as main.dovy is, over two Float64Arrays.

const ROUNDS = 5;
const n = process.argv.length > 2 ? Number(process.argv[2]) : 1024;

function fft(re, im, wr, wi, inverse) {
  let j = 0;
  for (let i = 1; i < n; i++) {
    let bit = n >> 1;
    while (j & bit) { j ^= bit; bit >>= 1; }
    j |= bit;
    if (i < j) {
      let t = re[i]; re[i] = re[j]; re[j] = t;
      t = im[i]; im[i] = im[j]; im[j] = t;
    }
  }
  const sign = inverse ? -1.0 : 1.0;
  for (let size = 2; size <= n; size *= 2) {
    const half = size / 2, step = n / size;
    for (let start = 0; start < n; start += size) {
      for (let k = 0; k < half; k++) {
        const a = start + k, b = a + half;
        const c = wr[k * step], s = sign * wi[k * step];
        const tr = re[b] * c - im[b] * s;
        const ti = re[b] * s + im[b] * c;
        re[b] = re[a] - tr;
        im[b] = im[a] - ti;
        re[a] = re[a] + tr;
        im[a] = im[a] + ti;
      }
    }
  }
}

const re = new Float64Array(n), im = new Float64Array(n);
let x = 1;
for (let k = 0; k < n; k++) {
  x = (x * 48271) % 2147483647;
  re[k] = ((x % 2001) - 1000) / 1000.0;
}
let c = -1.0, s = 0.0;
for (let m = 2; m < n; m *= 2) {
  const half = Math.sqrt((1.0 + c) / 2.0);
  s = m === 2 ? 1.0 : s / (2.0 * half);
  c = half;
}
const wr = new Float64Array(n / 2), wi = new Float64Array(n / 2);
let r = 1.0, i = 0.0;
for (let k = 0; k < n / 2; k++) {
  wr[k] = r;
  wi[k] = i;
  const next = r * c + i * s;
  i = i * c - r * s;
  r = next;
}
const scale = 1.0 / n;
for (let round = 0; round < ROUNDS; round++) {
  fft(re, im, wr, wi, false);
  fft(re, im, wr, wi, true);
  for (let k = 0; k < n; k++) { re[k] *= scale; im[k] *= scale; }
}
fft(re, im, wr, wi, false);
let energy = 0.0;
for (let k = 0; k < n; k++) energy += re[k] * re[k] + im[k] * im[k];
console.log(`${energy} ${re[1]} ${im[1]}`);

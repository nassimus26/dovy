// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fannkuch in JavaScript, written as main.dovy is.

const n = process.argv.length > 2 ? Number(process.argv[2]) : 7;
const perm = new Array(n).fill(0), perm1 = [], count = new Array(n).fill(0);
for (let i = 0; i < n; i++) perm1.push(i);
let maxFlips = 0, checksum = 0, permCount = 0, r = n;
outer: for (;;) {
  while (r !== 1) {
    count[r - 1] = r;
    r--;
  }
  for (let i = 0; i < n; i++) perm[i] = perm1[i];
  let flips = 0;
  for (let k = perm[0]; k !== 0; k = perm[0]) {
    for (let lo = 0, hi = k; lo < hi; lo++, hi--) {
      const t = perm[lo];
      perm[lo] = perm[hi];
      perm[hi] = t;
    }
    flips++;
  }
  if (flips > maxFlips) maxFlips = flips;
  checksum += permCount % 2 === 0 ? flips : -flips;
  for (;;) {
    if (r === n) break outer;
    const first = perm1[0];
    for (let i = 0; i < r; i++) perm1[i] = perm1[i + 1];
    perm1[r] = first;
    if (--count[r] > 0) break;
    r++;
  }
  permCount++;
}
console.log(`${checksum} ${maxFlips}`);

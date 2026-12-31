// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in JavaScript at its best: the words as bytes, and two rows of
// Int32Array kept from one pair to the next (JavaScript has no vectors).

// No word is longer than 64 letters.
const first = new Int32Array(65), second = new Int32Array(65);

function distance(a, b) {
  const s = a.length <= b.length ? a : b;
  const t = a.length <= b.length ? b : a;
  const m = s.length;
  let prev = first, curr = second;
  for (let j = 0; j <= m; j++) prev[j] = j;
  for (let i = 0; i < t.length; i++) {
    const c = t[i];
    let left = i + 1, diagonal = prev[0];
    curr[0] = left;
    for (let j = 0; j < m; j++) {
      const up = prev[j + 1];
      left = Math.min(Math.min(up, left) + 1, diagonal + (s[j] === c ? 0 : 1));
      diagonal = up;
      curr[j + 1] = left;
    }
    const row = prev;
    prev = curr;
    curr = row;
  }
  return prev[m];
}

const size = process.argv.length > 2 ? Number(process.argv[2]) : 60;
const words = [];
let x = 1;
for (let k = 0; k < size; k++) {
  x = (x * 48271) % 2147483647;
  const w = new Uint8Array(8 + (x % 57));
  for (let q = 0; q < w.length; q++) {
    x = (x * 48271) % 2147483647;
    w[q] = 97 + (x % 4);
  }
  words.push(w);
}
let sum = 0, pairs = 0;
for (let i = 0; i < words.length; i++) {
  for (let j = i + 1; j < words.length; j++) {
    sum += distance(words[i], words[j]);
    pairs++;
  }
}
console.log(`${pairs} ${sum}`);

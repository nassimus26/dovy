// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in JavaScript, written as main.dovy is, with an array of pieces
// joined once and a Map.

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
const syllables = ["ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu"];
const pieces = [];
let x = 1;
for (let i = 0; i < size; i++) {
  x = (x * 48271) % 2147483647;
  const parts = 1 + (x % 3);
  let y = x;
  for (let k = 0; k < parts; k++) {
    pieces.push(syllables[y % 12]);
    y = Math.floor(y / 12);
  }
  pieces.push(" ");
}
const words = pieces.join("").trim().split(" ");
const counts = new Map();
for (const w of words) {
  counts.set(w, (counts.get(w) ?? 0) + 1);
}
let best = 0, once = 0;
for (const [word, n] of counts) {
  if (n > best) best = n;
  if (n === 1) once += word.length;
}
let upper = 0;
for (const w of words) {
  if (w.toUpperCase().startsWith("KA")) upper++;
}
console.log(`${words.length} ${counts.size} ${best} ${once} ${upper}`);

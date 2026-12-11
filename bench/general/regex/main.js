// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// regex in JavaScript, written as main.dovy is, with an array of pieces
// joined once and RegExp.

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
const pieces = [];
let x = 1;
for (let i = 0; i < size; i++) {
  x = (x * 48271) % 2147483647;
  const k = x % 7;
  if (k === 0) pieces.push(`user${x % 1000}@mail${x % 50}.example.com `);
  else if (k === 1) pieces.push(`2026-12-${10 + (x % 20)} `);
  else if (k === 2) pieces.push(`call +33 6 ${1000 + (x % 9000)} now `);
  else pieces.push(`lorem ipsum dolor ${x % 100000} sit amet `);
}
const text = pieces.join("");
let mails = 0, mailBytes = 0;
for (const m of text.matchAll(/[a-z0-9]+@[a-z0-9]+\.[a-z.]+/g)) {
  mails++;
  mailBytes += m[0].length;
}
let days = 0;
for (const m of text.matchAll(/([0-9]{4})-([0-9]{2})-([0-9]{2})/g)) {
  days += parseInt(m[3], 10);
}
let words = 0, digits = 0;
for (const m of text.matchAll(/(lorem|dolor|amet) ([0-9]+)/g)) {
  words++;
  digits += m[2].length;
}
console.log(`${text.length} ${mails} ${mailBytes} ${days} ${words} ${digits}`);

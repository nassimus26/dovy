// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in JavaScript at its best: the field cut out by its place, without a
// list of fields.

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
let total = 0;
let bytes = 0;
for (let i = 0; i < size; i++) {
  const line = `item-${i}:${(i * 7) % 1000}`;
  bytes += line.length;
  total += Number(line.slice(line.indexOf(":") + 1));
}
console.log(`${total} ${bytes}`);

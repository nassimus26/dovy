// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in JavaScript, written as main.dovy is: a template literal,
// split, Number.

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
let total = 0;
let bytes = 0;
for (let i = 0; i < size; i++) {
  const line = `item-${i}:${(i * 7) % 1000}`;
  bytes += line.length;
  const fields = line.split(":");
  total += Number(fields[1]);
}
console.log(`${total} ${bytes}`);

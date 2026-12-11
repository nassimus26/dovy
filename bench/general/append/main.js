// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in JavaScript, written as main.dovy is: a string grown with +=.

const size = process.argv.length > 2 ? parseInt(process.argv[2]) : 1000;
let text = "";
for (let i = 0; i < size; i++) {
    text += `x${i},`;
}
let sevens = 0;
for (let i = 0; i < text.length; i++) {
    if (text[i] === "7") sevens++;
}
console.log(`${text.length} ${sevens}`);

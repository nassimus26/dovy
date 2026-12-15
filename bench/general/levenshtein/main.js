// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in JavaScript, written as main.dovy is.

function distance(a, b) {
    const s = a.length <= b.length ? a : b;
    const t = a.length <= b.length ? b : a;
    const m = s.length, n = t.length;
    let prev = new Array(m + 1), curr = new Array(m + 1).fill(0);
    for (let j = 0; j <= m; j++) prev[j] = j;
    for (let i = 1; i <= n; i++) {
        curr[0] = i;
        const c = t.charCodeAt(i - 1);
        for (let j = 1; j <= m; j++) {
            const cost = s.charCodeAt(j - 1) === c ? 0 : 1;
            curr[j] = Math.min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
        }
        const tmp = prev; prev = curr; curr = tmp;
    }
    return prev[m];
}

const size = process.argv.length > 2 ? parseInt(process.argv[2]) : 60;
const letters = ["a", "b", "c", "d"];
const words = [];
let x = 1;
for (let k = 0; k < size; k++) {
    x = x * 48271 % 2147483647;
    const len = 8 + x % 57;
    let w = "";
    for (let q = 0; q < len; q++) {
        x = x * 48271 % 2147483647;
        w += letters[x % 4];
    }
    words.push(w);
}
let sum = 0, pairs = 0;
for (let i = 0; i < words.length; i++)
    for (let j = i + 1; j < words.length; j++) {
        sum += distance(words[i], words[j]);
        pairs++;
    }
console.log(pairs + " " + sum);

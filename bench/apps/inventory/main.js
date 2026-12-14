// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in JavaScript, written as main.dovy is: an order book over
// the built-in collections. The shelf is a Map from product name to its
// price and stock; SIZE orders from a Lehmer generator look their product
// up by name, sell from its stock or reject the order and take the
// product off the shelf, which the next order for it puts back. Sales go
// to a Map of revenue per name, a Map from customer to the array of their
// order totals, and a Set of (customer, product) pairs.

const PRODUCTS = 1000;

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
const customers = Math.floor(size / 10) + 1;
const shelf = new Map();
for (let k = 0; k < PRODUCTS; k++) shelf.set(`sku-${k}`, { price: 1 + (k % 97), stock: 50 + (k % 50) });
const revenue = new Map();
const orders = new Map();
const pairs = new Set();
let rejected = 0, removed = 0, restocks = 0, x = 1;
for (let n = 0; n < size; n++) {
    x = (x * 48271) % 2147483647;
    const c = x % customers;
    const k = Math.floor(x / 13) % PRODUCTS;
    const qty = 1 + (Math.floor(x / 7) % 5);
    const name = `sku-${k}`;
    const p = shelf.get(name);
    if (p === undefined) {
        shelf.set(name, { price: 1 + (k % 97), stock: 100 });
        restocks++;
        continue;
    }
    if (p.stock < qty) {
        rejected++;
        shelf.delete(name);
        removed++;
        continue;
    }
    p.stock -= qty;
    const total = qty * p.price;
    revenue.set(name, (revenue.get(name) || 0) + total);
    let mine = orders.get(c);
    if (mine === undefined) orders.set(c, (mine = []));
    mine.push(total);
    pairs.add(c * PRODUCTS + k);
}
const ranked = [...revenue].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
const out = [];
for (const [name, r] of ranked.slice(0, 3)) out.push(`${name} ${r}`);
let best = -1, bestSpent = -1;
for (const [c, totals] of orders) {
    let spent = 0;
    for (const t of totals) spent += t;
    if (spent > bestSpent || (spent === bestSpent && c < best)) {
        best = c;
        bestSpent = spent;
    }
}
const mine = [...orders.get(best)].sort((a, b) => a - b);
let stockLeft = 0;
for (const p of shelf.values()) stockLeft += p.stock;
out.push(`${orders.size} ${best} ${bestSpent} ${mine[mine.length >> 1]}`);
out.push(`${pairs.size} ${rejected} ${removed} ${restocks} ${stockLeft}`);
console.log(out.join("\n"));

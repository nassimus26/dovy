// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// parcels in JavaScript: the nine steps of main.dovy. The tours are planned
// by worker threads over shared memory; the light tasks are async functions
// on the one thread of the event loop, so the depots need no lock. The tree
// of the report is made of JavaScript's own objects and arrays.

"use strict";

const fs = require("node:fs");
const { Worker, isMainThread, workerData } = require("node:worker_threads");

const ZONES = 64, TARIFFS = 8, TOUR = 100, THREADS = 4, DEPOTS = 16, LISTED = 1000;
const MOD = 1000000007;
const REPORT = "parcels.json";

const WORDS = [
    "amber", "birch", "cedar", "delta", "ember", "fjord", "grove", "haven",
    "inlet", "jetty", "knoll", "larch", "maple", "north", "ocean", "prism",
    "quartz", "ridge", "stone", "thorn", "umber", "vista", "water", "xenon",
    "yield", "zephyr", "bridge", "castle", "garden", "harbor", "island", "meadow",
];
const SERVICES = ["standard", "express", "night", "bulk"];
const NEWLINE = 10, SPACE = 32, QUOTE = 34, HYPHEN = 45, DOT = 46, SEMICOLON = 59, BACKSLASH = 92;

// Numbers from a Lehmer generator, the same in every language. The product
// fits a double exactly; its remainder by 2^31 - 1 is the sum of its two
// halves, which avoids the slow `%` of doubles.
class Dice {
    constructor(state) {
        this.state = state;
    }

    next(n) {
        const product = this.state * 48271;
        const high = Math.floor(product / 2147483648);
        let state = product - high * 2147483648 + high;
        if (state >= 2147483647) state -= 2147483647;
        this.state = state;
        return (state | 0) % n;
    }
}

function mix(check, n) {
    const sum = check * 31 + n;
    return sum - Math.floor(sum / MOD) * MOD;
}

// ---------------------------------------------------------------- write

// Builds a text in a buffer of bytes, faster than adding up strings.
class Writer {
    constructor(capacity) {
        this.bytes = Buffer.allocUnsafe(capacity);
        this.count = 0;
    }

    text(s) {
        const { bytes } = this;
        let n = this.count;
        for (let i = 0; i < s.length; i++) bytes[n++] = s.charCodeAt(i);
        this.count = n;
    }

    byte(c) {
        this.bytes[this.count++] = c;
    }

    // Writes a number with at least `digits` digits.
    int(v, digits = 1) {
        const { bytes } = this;
        for (let p = 10 ** digits; v >= p; p *= 10) digits++;
        this.count += digits;
        for (let i = this.count; digits > 0; digits--) {
            const rest = (v / 10) | 0;
            bytes[--i] = 48 + v - rest * 10;
            v = rest;
        }
    }

    toString() {
        return this.bytes.latin1Slice(0, this.count);
    }
}

function writeOrders(size) {
    const customers = Math.floor(size / 256) + 1;
    const out = new Writer(size * 90 + 64);
    const dice = new Dice(1);
    for (let id = 0; id < size; id++) {
        const family = WORDS[dice.next(32)];
        const number = dice.next(customers);
        const zone = dice.next(ZONES);
        const grams = 100 + dice.next(29900);
        const service = SERVICES[dice.next(4)];
        const x = dice.next(10000);
        const y = dice.next(10000);
        const first = WORDS[dice.next(32)];
        const second = WORDS[dice.next(32)];
        const box = dice.next(1000);
        const quoted = dice.next(8) === 0;
        const damage = dice.next(40);
        out.int(id);
        out.byte(SEMICOLON);
        out.text(family);
        out.byte(HYPHEN);
        out.int(number);
        out.byte(SEMICOLON);
        out.int(damage === 3 ? zone + ZONES : zone);
        out.byte(SEMICOLON);
        out.int((grams / 1000) | 0);
        out.text(damage === 1 ? "x" : ".");
        out.int(grams % 1000, 3);
        out.byte(SEMICOLON);
        out.text(damage === 2 ? "rocket" : service);
        if (damage !== 0) {
            out.byte(SEMICOLON);
            out.int(x);
            out.byte(SEMICOLON);
            out.int(y);
            out.byte(SEMICOLON);
            if (quoted) {
                out.byte(QUOTE);
                out.text(first);
                out.text(' ""');
                out.text(second);
                out.text('""; box');
                out.int(box);
                out.byte(QUOTE);
            } else {
                out.text(first);
                out.byte(SPACE);
                out.text(second);
                out.text(" box");
                out.int(box);
            }
        }
        out.byte(NEWLINE);
    }
    return out.toString();
}

// ---------------------------------------------------------------- parse

const MISSING = 0, BAD_NUMBER = 1, BAD_SERVICE = 2, BAD_ZONE = 3;

class Order {
    constructor(id, customer, zone, grams, service, x, y, note) {
        this.id = id;
        this.customer = customer;
        this.zone = zone;
        this.grams = grams;
        this.service = service;
        this.x = x;
        this.y = y;
        this.note = note;
        this.account = 0;
    }
}

// Reads the orders of a text. A step that fails sets `error` and gives -1.
class Reader {
    constructor(text) {
        this.text = text;
        this.at = 0;
        this.error = MISSING;
    }

    number(end) {
        const text = this.text;
        let i = this.at, n = 0, c;
        while ((c = text.charCodeAt(i)) >= 48 && c <= 57) {
            n = n * 10 + (c - 48);
            i++;
        }
        if (i === this.at) {
            this.error = c === NEWLINE ? MISSING : BAD_NUMBER;
            return -1;
        }
        this.at = i;
        if (c !== end) {
            this.error = BAD_NUMBER;
            return -1;
        }
        this.at = i + 1;
        return n;
    }

    field() {
        const text = this.text, start = this.at;
        let i = start, c;
        while ((c = text.charCodeAt(i)) !== SEMICOLON && c !== NEWLINE) i++;
        this.at = i;
        if (i === start) {
            this.error = MISSING;
            return "";
        }
        if (c === SEMICOLON) this.at = i + 1;
        return text.slice(start, i);
    }

    // The last field: the rest of the line, or a quoted text.
    note() {
        const text = this.text;
        let start = this.at;
        if (text.charCodeAt(start) !== QUOTE) {
            this.at = text.indexOf("\n", start);
            return text.slice(start, this.at);
        }
        let out = "";
        start++;
        while (true) {
            const end = text.indexOf('"', start);
            out += text.slice(start, end);
            start = end + 2;
            if (text.charCodeAt(end + 1) !== QUOTE) {
                this.at = end + 1;
                return out;
            }
            out += '"';
        }
    }

    order() {
        const id = this.number(SEMICOLON);
        if (id < 0) return null;
        const customer = this.field();
        if (customer === "") return null;
        const zone = this.number(SEMICOLON);
        if (zone < 0) return null;
        if (zone >= ZONES) {
            this.error = BAD_ZONE;
            return null;
        }
        const kilos = this.number(DOT);
        if (kilos < 0) return null;
        const rest = this.number(SEMICOLON);
        if (rest < 0) return null;
        const name = this.field();
        if (name === "") return null;
        const service = SERVICES.indexOf(name);
        if (service < 0) {
            this.error = BAD_SERVICE;
            return null;
        }
        const x = this.number(SEMICOLON);
        if (x < 0) return null;
        const y = this.number(SEMICOLON);
        if (y < 0) return null;
        return new Order(id, customer, zone, kilos * 1000 + rest, service, x, y, this.note());
    }
}

function parseOrders(text) {
    const orders = [], bad = [0, 0, 0, 0];
    let grams = 0, noted = 0;
    const reader = new Reader(text);
    while (reader.at < text.length) {
        const o = reader.order();
        if (o === null) {
            bad[reader.error]++;
        } else {
            grams += o.grams;
            noted += o.note.length;
            orders.push(o);
        }
        reader.at = text.indexOf("\n", reader.at) + 1;
    }
    console.log(`parse ${orders.length} ${bad.join(" ")} ${grams} ${noted}`);
    return orders;
}

// ---------------------------------------------------------------- group

class Account {
    constructor(name, index) {
        this.name = name;
        this.index = index;
        this.orders = 0;
        this.grams = 0;
        // The zones visited, one bit for each: numbers have 32 of them.
        this.low = 0;
        this.high = 0;
    }
}

function bitCount(n) {
    n -= (n >>> 1) & 0x55555555;
    n = (n & 0x33333333) + ((n >>> 2) & 0x33333333);
    return Math.imul((n + (n >>> 4)) & 0x0f0f0f0f, 0x01010101) >>> 24;
}

// Sums the amount of every element under its key.
function tally(items, key, amount) {
    const sums = new Map();
    for (const item of items) {
        const k = key(item);
        sums.set(k, (sums.get(k) ?? 0) + amount(item));
    }
    return sums;
}

function groupOrders(orders) {
    const accounts = [], byName = new Map();
    for (const o of orders) {
        let a = byName.get(o.customer);
        if (a === undefined) {
            a = new Account(o.customer, accounts.length);
            accounts.push(a);
            byName.set(o.customer, a);
        }
        a.orders++;
        a.grams += o.grams;
        if (o.zone < 32) a.low |= 1 << o.zone;
        else a.high |= 1 << (o.zone - 32);
        o.account = a.index;
    }
    let visited = 0;
    for (const a of accounts) visited += bitCount(a.low) + bitCount(a.high);

    const zones = tally(orders, (o) => o.zone, (o) => o.grams);
    let top = 0;
    for (let z = 0; z < ZONES; z++) if ((zones.get(z) ?? 0) > (zones.get(top) ?? 0)) top = z;
    // A Map compares objects by identity, so the pair of zone and service
    // is one number.
    const lanes = tally(orders, (o) => o.zone * 4 + o.service, () => 1);
    let busiest = 0;
    for (const n of lanes.values()) busiest = Math.max(busiest, n);

    const words = new Map(), cells = new Set();
    for (const o of orders) {
        for (const w of o.note.split(" ")) words.set(w, (words.get(w) ?? 0) + 1);
        cells.add(((o.x / 50) | 0) * 200 + ((o.y / 50) | 0));
    }
    let word = "", uses = 0;
    for (const [w, n] of words) {
        if (n > uses || (n === uses && w < word)) {
            word = w;
            uses = n;
        }
    }
    console.log(`group ${accounts.length} ${visited} ${top} ${zones.get(top) ?? 0} ${lanes.size} ${busiest} ${words.size} ${word} ${uses} ${cells.size}`);
    return accounts;
}

// ---------------------------------------------------------------- price

// What a rule makes of a price in cents.
class Base {
    constructor(prices) {
        this.prices = prices;
    }

    apply(o, cents) {
        return cents + this.prices[o.service];
    }
}

class Weight {
    constructor(free, perKilo) {
        this.free = free;
        this.perKilo = perKilo;
    }

    apply(o, cents) {
        return o.grams > this.free ? cents + ((((o.grams - this.free) * this.perKilo) / 1000) | 0) : cents;
    }
}

class Distance {
    constructor(x, y, per100) {
        this.x = x;
        this.y = y;
        this.per100 = per100;
    }

    apply(o, cents) {
        return cents + ((((Math.abs(o.x - this.x) + Math.abs(o.y - this.y)) * this.per100) / 100) | 0);
    }
}

class Surcharge {
    constructor(zones) {
        this.zones = zones;
    }

    apply(o, cents) {
        return cents + this.zones[o.zone];
    }
}

class Loyalty {
    constructor(accounts, from, percent) {
        this.accounts = accounts;
        this.from = from;
        this.percent = percent;
    }

    apply(o, cents) {
        return this.accounts[o.account].orders >= this.from ? less(cents, this.percent) : cents;
    }
}

const less = (cents, percent) => cents - (((cents * percent) / 100) | 0);

const everyNth = (n, percent) => (o, cents) => (o.id % n === 0 ? less(cents, percent) : cents);
const heavy = (from, percent) => (o, cents) => (o.grams > from ? less(cents, percent) : cents);
const roundUp = (step) => (o, cents) => (((cents + step - 1) / step) | 0) * step;

// One promotion that does what `first` does, then `second`.
const chain = (first, second) => (o, cents) => second(o, first(o, cents));

function priceAll(orders, rules, promotion, best) {
    let sum = 0;
    for (let i = 0; i < orders.length; i++) {
        const o = orders[i];
        let cents = 0;
        for (const rule of rules) cents = rule.apply(o, cents);
        cents = promotion(o, cents);
        sum += cents;
        if (cents < best[i]) best[i] = cents;
    }
    return sum;
}

function priceOrders(orders, accounts) {
    const best = new Int32Array(orders.length).fill(0x7fffffff);
    let check = 0;
    for (let t = 0; t < TARIFFS; t++) {
        const surcharges = Array.from({ length: ZONES }, (_, z) => (z * 37 + t * 11) % 90);
        const rules = [
            new Base([400 + 10 * t, 900 - 20 * t, 1200 - 30 * t, 300 + 15 * t]),
            new Weight(1000 + 500 * t, 80 + 5 * t),
            new Distance(1400 * t, 10000 - 1400 * t, 12 + t),
            new Surcharge(surcharges),
        ];
        if (t % 2 === 1) rules.push(new Loyalty(accounts, 4 + t, 3 + t));
        const promotion = chain(chain(everyNth(7 + t, 10), heavy(20000 - 500 * t, 5)), roundUp(5));
        check = mix(check, priceAll(orders, rules, promotion, best));
    }
    console.log(`price ${best.reduce((a, b) => a + b, 0)} ${check}`);
    return best;
}

// ---------------------------------------------------------------- sort

class Ranked {
    constructor(zone, cents, id, at) {
        this.zone = zone;
        this.cents = cents;
        this.id = id;
        this.at = at;
    }
}

// A binary heap whose first element is the one `before` puts first.
class Heap {
    constructor(before) {
        this.before = before;
        this.items = [];
    }

    push(item) {
        const { items, before } = this;
        let i = items.length;
        items.push(item);
        while (i > 0) {
            const up = (i - 1) >> 1;
            if (!before(item, items[up])) break;
            items[i] = items[up];
            i = up;
        }
        items[i] = item;
    }

    pop() {
        const { items, before } = this;
        const first = items[0], last = items.pop(), n = items.length;
        if (n === 0) return first;
        let i = 0;
        for (let child; (child = 2 * i + 1) < n; i = child) {
            if (child + 1 < n && before(items[child + 1], items[child])) child++;
            if (!before(items[child], last)) break;
            items[i] = items[child];
        }
        items[i] = last;
        return first;
    }
}

// The k elements that `before` puts last, the first of them first.
function largest(items, k, before) {
    const heap = new Heap(before), out = [];
    for (const item of items) {
        if (heap.items.length < k) {
            heap.push(item);
        } else if (before(heap.items[0], item)) {
            heap.pop();
            heap.push(item);
        }
    }
    while (heap.items.length > 0) out.push(heap.pop());
    return out;
}

function sortOrders(orders, prices, accounts) {
    const ranked = orders.map((o, i) => new Ranked(o.zone, prices[i], o.id, i));
    ranked.sort((a, b) => a.zone - b.zone || b.cents - a.cents || a.id - b.id);
    const check = ranked.reduce((c, r) => mix(c, r.id), 0);
    const byName = accounts.toSorted((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    const names = byName.reduce((c, a) => mix(c, a.index), 0);
    const loads = largest(orders, 1000, (a, b) => a.grams < b.grams || (a.grams === b.grams && a.id < b.id));
    const best = largest(accounts, 1000, (a, b) => a.grams < b.grams || (a.grams === b.grams && a.index < b.index));
    console.log(`sort ${check} ${names} ${loads.reduce((c, o) => mix(c, o.id), 0)} ${best.reduce((c, a) => mix(c, a.index), 0)}`);
    return ranked;
}

// ---------------------------------------------------------------- index

class Node {
    constructor(key, at) {
        this.key = key;
        this.at = at;
        this.left = null;
        this.right = null;
    }
}

class Tree {
    constructor() {
        this.root = null;
    }

    // Adds a node and gives its depth.
    insert(key, at) {
        const fresh = new Node(key, at);
        let n = this.root;
        if (n === null) {
            this.root = fresh;
            return 1;
        }
        for (let depth = 2; ; depth++) {
            const next = key < n.key ? n.left : n.right;
            if (next === null) {
                if (key < n.key) n.left = fresh;
                else n.right = fresh;
                return depth;
            }
            n = next;
        }
    }

    find(key) {
        let n = this.root;
        while (n !== null && n.key !== key) n = key < n.key ? n.left : n.right;
        return n;
    }

    remove(key) {
        let parent = null, n = this.root;
        while (n !== null && n.key !== key) {
            parent = n;
            n = key < n.key ? n.left : n.right;
        }
        if (n === null) return false;
        if (n.left !== null && n.right !== null) {
            // The smallest of the right side takes this node's place.
            let above = n, least = n.right;
            while (least.left !== null) {
                above = least;
                least = least.left;
            }
            n.key = least.key;
            n.at = least.at;
            if (above === n) above.right = least.right;
            else above.left = least.right;
            return true;
        }
        const child = n.left ?? n.right;
        if (parent === null) this.root = child;
        else if (parent.left === n) parent.left = child;
        else parent.right = child;
        return true;
    }
}

function walk(n, check) {
    return n === null ? check : walk(n.right, mix(walk(n.left, check), n.at));
}

function keyOf(id) {
    const product = id * 2654435761;
    return product - Math.floor(product / 4294967296) * 4294967296;
}

function indexOrders(orders, size) {
    const tree = new Tree();
    let depth = 0, found = 0, sum = 0, removed = 0;
    for (let i = 0; i < orders.length; i++) depth = Math.max(depth, tree.insert(keyOf(orders[i].id), i));
    for (let q = 0; q < 2 * size; q++) {
        const n = tree.find(keyOf(q));
        if (n !== null) {
            found++;
            sum += n.at;
        }
    }
    for (let q = 0; q < size; q += 2) if (tree.remove(keyOf(q))) removed++;
    console.log(`index ${depth} ${found} ${sum} ${removed} ${walk(tree.root, 0)}`);
}

// ---------------------------------------------------------------- route

const HUB = 5000;

function between(ax, ay, bx, by) {
    const dx = ax - bx, dy = ay - by;
    return Math.sqrt(dx * dx + dy * dy);
}

function swap(v, i, j) {
    const a = v[i];
    v[i] = v[j];
    v[j] = a;
}

// The stops from the hub and back, held in x, y and ids from `start` to
// `end`: each time the nearest one next, then pairs of legs crossed over
// while that makes the tour shorter.
function plan(x, y, ids, start, end) {
    let fx = HUB, fy = HUB;
    for (let i = start; i < end; i++) {
        let best = i, least = 0x7fffffff;
        for (let j = i; j < end; j++) {
            const dx = x[j] - fx, dy = y[j] - fy, d = dx * dx + dy * dy;
            if (d < least) {
                least = d;
                best = j;
            }
        }
        swap(x, i, best);
        swap(y, i, best);
        swap(ids, i, best);
        fx = x[i];
        fy = y[i];
    }
    let better = true;
    for (let pass = 0; better && pass < 4; pass++) {
        better = false;
        for (let i = start; i < end - 1; i++) {
            const ax = i === start ? HUB : x[i - 1], ay = i === start ? HUB : y[i - 1];
            let bx = x[i], by = y[i], ab = between(ax, ay, bx, by);
            for (let j = i + 1; j < end; j++) {
                const cx = x[j], cy = y[j];
                const dx = j + 1 === end ? HUB : x[j + 1], dy = j + 1 === end ? HUB : y[j + 1];
                if (between(ax, ay, cx, cy) + between(bx, by, dx, dy) < ab + between(cx, cy, dx, dy) - 0.0000001) {
                    for (let l = i, r = j; l < r; l++, r--) {
                        swap(x, l, r);
                        swap(y, l, r);
                        swap(ids, l, r);
                    }
                    bx = cx;
                    by = cy;
                    ab = between(ax, ay, bx, by);
                    better = true;
                }
            }
        }
    }
    let length = 0, check = 0;
    fx = fy = HUB;
    for (let i = start; i < end; i++) {
        length += between(fx, fy, x[i], y[i]);
        check = mix(check, ids[i]);
        fx = x[i];
        fy = y[i];
    }
    length += between(fx, fy, HUB, HUB);
    return { millis: Math.floor(length * 1000), check };
}

// What the threads share: the stops, the start of each tour, the number of
// the next one to plan and the two results of each.
function planTours({ x, y, ids, starts, next, millis, checks }) {
    for (let i; (i = Atomics.add(next, 0, 1)) < millis.length; ) {
        const p = plan(x, y, ids, starts[i], starts[i + 1]);
        millis[i] = p.millis;
        checks[i] = p.check;
    }
}

const sharedInts = (n) => new Int32Array(new SharedArrayBuffer(4 * n));

async function routeOrders(orders, ranked) {
    const n = ranked.length, bounds = [];
    const x = sharedInts(n), y = sharedInts(n), ids = sharedInts(n);
    for (let i = 0, start = 0; i < n; i++) {
        if (i === 0 || ranked[i].zone !== ranked[start].zone || i - start === TOUR) bounds.push((start = i));
        const o = orders[ranked[i].at];
        x[i] = o.x;
        y[i] = o.y;
        ids[i] = o.id;
    }
    const tours = bounds.length, starts = sharedInts(tours + 1);
    starts.set(bounds);
    starts[tours] = n;
    const work = {
        x, y, ids, starts,
        next: sharedInts(1),
        millis: new Float64Array(new SharedArrayBuffer(8 * tours)),
        checks: sharedInts(tours),
    };
    // This thread plans too, beside the ones it starts.
    const workers = [];
    for (let w = 1; w < THREADS; w++) {
        workers.push(new Promise((resolve, reject) => {
            new Worker(__filename, { workerData: work }).on("error", reject).on("exit", resolve);
        }));
    }
    planTours(work);
    await Promise.all(workers);
    let millis = 0, check = 0;
    for (let i = 0; i < tours; i++) {
        millis += work.millis[i];
        check = mix(check, work.checks[i]);
    }
    console.log(`route ${tours} ${millis} ${check}`);
}

// ---------------------------------------------------------------- track

// A first-in first-out queue whose shift is O(1): an array and the index
// of its first element, compacted when half of it has been taken.
class Fifo {
    constructor() {
        this.items = [];
        this.head = 0;
    }

    get length() {
        return this.items.length - this.head;
    }

    push(v) {
        this.items.push(v);
    }

    shift() {
        const v = this.items[this.head++];
        if (this.head > 4096 && this.head * 2 > this.items.length) {
            this.items = this.items.slice(this.head);
            this.head = 0;
        }
        return v;
    }
}

class Channel {
    constructor(capacity) {
        this.capacity = capacity;
        this.items = new Fifo();
        this.senders = new Fifo();
        this.receivers = new Fifo();
    }

    send(v) {
        if (this.receivers.length > 0) {
            this.receivers.shift()(v);
            return Promise.resolve();
        }
        if (this.items.length < this.capacity) {
            this.items.push(v);
            return Promise.resolve();
        }
        return new Promise((resolve) => this.senders.push(() => {
            this.items.push(v);
            resolve();
        }));
    }

    recv() {
        if (this.items.length > 0) {
            const v = this.items.shift();
            if (this.senders.length > 0) this.senders.shift()();
            return Promise.resolve(v);
        }
        return new Promise((resolve) => this.receivers.push(resolve));
    }
}

const BOOKED = 0, LOADED = 1, MOVING = 2, HELD = 3, DELIVERED = 4;

// What happens to a parcel in at most 24 scans.
function journey(id) {
    const dice = new Dice(id + 1);
    let state = BOOKED, minutes = 0;
    for (let k = 0; k < 24 && state !== DELIVERED; k++) {
        const roll = dice.next(240), event = roll % 4;
        minutes += roll >> 2;
        switch (state) {
            case BOOKED:
                state = event === 0 ? BOOKED : LOADED;
                break;
            case LOADED:
                state = event === 1 ? HELD : MOVING;
                break;
            case MOVING:
                state = event === 3 ? HELD : event === 2 ? DELIVERED : MOVING;
                break;
            case HELD:
                minutes += 30;
                state = MOVING;
                break;
        }
    }
    return { minutes, delivered: state === DELIVERED };
}

async function track(o, depot, arrivals) {
    const a = journey(o.id);
    depot.parcels++;
    depot.minutes += a.minutes;
    await arrivals.send(a);
}

async function trackOrders(orders) {
    const depots = Array.from({ length: DEPOTS }, () => ({ parcels: 0, minutes: 0 }));
    const arrivals = new Channel(1024);
    for (const o of orders) track(o, depots[o.zone % DEPOTS], arrivals);
    let minutes = 0, longest = 0, delivered = 0;
    const hours = new Array(64).fill(0);
    for (let i = 0; i < orders.length; i++) {
        const a = await arrivals.recv();
        minutes += a.minutes;
        longest = Math.max(longest, a.minutes);
        if (a.delivered) delivered++;
        hours[(a.minutes / 60) | 0]++;
    }
    const spread = hours.reduce(mix, 0);
    const check = depots.reduce((c, d) => mix(c, d.parcels * 1000003 + d.minutes), 0);
    console.log(`track ${minutes} ${longest} ${delivered} ${spread} ${check}`);
}

// ---------------------------------------------------------------- report

function textToJson(s) {
    let out = '"', start = 0;
    for (let i = 0; i < s.length; i++) {
        const c = s.charCodeAt(i);
        if (c === QUOTE || c === BACKSLASH) {
            out += s.slice(start, i) + "\\";
            start = i;
        }
    }
    return out + (start === 0 ? s : s.slice(start)) + '"';
}

function toJson(v) {
    switch (typeof v) {
        case "string":
            return textToJson(v);
        case "object": {
            let out = "";
            if (Array.isArray(v)) {
                for (const item of v) out += (out === "" ? "[" : ",") + toJson(item);
                return out === "" ? "[]" : out + "]";
            }
            for (const key in v) out += (out === "" ? "{" : ",") + textToJson(key) + ":" + toJson(v[key]);
            return out + "}";
        }
        default:
            return String(v);
    }
}

class JsonReader {
    constructor(text) {
        this.text = text;
        this.at = 0;
    }

    bad() {
        return new SyntaxError(`not JSON at byte ${this.at}`);
    }

    expect(c) {
        if (this.text.charCodeAt(this.at) !== c) throw this.bad();
        this.at++;
    }

    string() {
        const text = this.text;
        this.expect(QUOTE);
        let out = "", start = this.at;
        for (let i = start; i < text.length; i++) {
            const c = text.charCodeAt(i);
            if (c === QUOTE) {
                this.at = i + 1;
                return out === "" ? text.slice(start, i) : out + text.slice(start, i);
            }
            if (c === BACKSLASH) {
                out += text.slice(start, i);
                start = ++i;
            }
        }
        throw this.bad();
    }

    word(w, on) {
        if (!this.text.startsWith(w, this.at)) throw this.bad();
        this.at += w.length;
        return on;
    }

    value() {
        const text = this.text;
        switch (text.charCodeAt(this.at)) {
            case 0x7b: {
                const v = {};
                do {
                    this.at++;
                    const key = this.string();
                    this.expect(0x3a);
                    v[key] = this.value();
                } while (text.charCodeAt(this.at) === 0x2c);
                this.expect(0x7d);
                return v;
            }
            case 0x5b: {
                const v = [];
                if (text.charCodeAt(this.at + 1) === 0x5d) {
                    this.at += 2;
                    return v;
                }
                do {
                    this.at++;
                    v.push(this.value());
                } while (text.charCodeAt(this.at) === 0x2c);
                this.expect(0x5d);
                return v;
            }
            case QUOTE:
                return this.string();
            case 0x74:
                return this.word("true", true);
            case 0x66:
                return this.word("false", false);
        }
        const start = this.at;
        let n = 0;
        for (let c; (c = text.charCodeAt(this.at)) >= 48 && c <= 57; this.at++) n = n * 10 + (c - 48);
        if (this.at === start) throw this.bad();
        return n;
    }
}

function count(v, t) {
    t.values++;
    switch (typeof v) {
        case "boolean":
            if (v) t.flags++;
            break;
        case "number":
            t.numbers += v;
            break;
        case "string":
            t.texts += v.length;
            break;
        default:
            if (Array.isArray(v)) for (const item of v) count(item, t);
            else for (const key in v) count(v[key], t);
    }
}

function reportOrders(orders, ranked) {
    const zones = [];
    let parcels = [], cents = 0;
    for (let i = 0; i < ranked.length; i++) {
        const r = ranked[i], o = orders[r.at];
        cents += r.cents;
        if (parcels.length < LISTED) {
            parcels.push({ id: o.id, customer: o.customer, cents: r.cents, heavy: o.grams > 20000, note: o.note });
        }
        if (i + 1 === ranked.length || ranked[i + 1].zone !== r.zone) {
            zones.push({ zone: r.zone, cents, parcels });
            parcels = [];
            cents = 0;
        }
    }
    fs.writeFileSync(REPORT, toJson(zones));
    const text = fs.readFileSync(REPORT, "utf8");
    fs.unlinkSync(REPORT);
    const t = { values: 0, numbers: 0, texts: 0, flags: 0 };
    count(new JsonReader(text).value(), t);
    console.log(`report ${text.length} ${t.values} ${t.numbers} ${t.texts} ${t.flags}`);
}

// ----------------------------------------------------------------

let last = 0;

function lap(step) {
    const now = performance.now();
    console.error(`${step} ${Math.round((now - last) * 1000)}`);
    last = now;
}

async function main() {
    const size = Number(process.argv[2] ?? 1000);
    last = performance.now();
    const text = writeOrders(size);
    console.log(`write ${text.length}`);
    lap("write");
    const orders = parseOrders(text);
    lap("parse");
    const accounts = groupOrders(orders);
    lap("group");
    const prices = priceOrders(orders, accounts);
    lap("price");
    const ranked = sortOrders(orders, prices, accounts);
    lap("sort");
    indexOrders(orders, size);
    lap("index");
    await routeOrders(orders, ranked);
    lap("route");
    await trackOrders(orders);
    lap("track");
    reportOrders(orders, ranked);
    lap("report");
}

if (isMainThread) main();
else planTours(workerData);

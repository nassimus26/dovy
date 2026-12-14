// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tasks in JavaScript, written as main.dovy is: SIZE async functions, one
// per job, each computing the Collatz length of its number and sending it
// on a bounded channel of 1024 (written here with promises: JavaScript has
// none), while the main function receives every result. All of it runs
// on the one thread of the event loop.

"use strict";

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

function collatz(n) {
    let steps = 0;
    while (n !== 1) {
        n = n % 2 === 0 ? n / 2 : 3 * n + 1;
        steps++;
    }
    return steps;
}

async function job(i, results) {
    await results.send(collatz(i + 1));
}

async function main() {
    const size = process.argv.length > 2 ? parseInt(process.argv[2], 10) : 1000;
    const results = new Channel(1024);
    const spawner = (async () => {
        for (let i = 0; i < size; i++) {
            job(i, results);
            if (i % 1024 === 1023) await null;
        }
    })();
    let total = 0, longest = 0;
    for (let i = 0; i < size; i++) {
        const steps = await results.recv();
        total += steps;
        if (steps > longest) longest = steps;
    }
    await spawner;
    console.log(total, longest);
}

main();

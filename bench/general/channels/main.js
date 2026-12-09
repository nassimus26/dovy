// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in JavaScript, written as main.dovy is: async functions on
// one thread, joined by bounded asynchronous channels.

class Channel {
  constructor(capacity) {
    this.capacity = capacity;
    this.items = [];
    this.closed = false;
    this.receivers = [];
    this.senders = [];
  }
  async send(v) {
    while (this.items.length >= this.capacity) await new Promise((r) => this.senders.push(r));
    this.items.push(v);
    const r = this.receivers.shift();
    if (r) r();
  }
  close() {
    this.closed = true;
    for (const r of this.receivers.splice(0)) r();
  }
  async *[Symbol.asyncIterator]() {
    for (;;) {
      while (this.items.length === 0 && !this.closed) await new Promise((r) => this.receivers.push(r));
      if (this.items.length === 0) return;
      const v = this.items.shift();
      const s = this.senders.shift();
      if (s) s();
      yield v;
    }
  }
}

async function stage(input, output) {
  for await (const v of input) await output.send(v + 1);
  output.close();
}

async function main() {
  const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
  const first = new Channel(64);
  let last = first;
  for (let s = 0; s < 4; s++) {
    const next = new Channel(64);
    stage(last, next);
    last = next;
  }
  (async () => {
    for (let i = 0; i < size; i++) await first.send(i);
    first.close();
  })();
  let sum = 0;
  for await (const v of last) sum += v;
  console.log(String(sum));
}

main();

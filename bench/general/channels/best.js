// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in JavaScript at its best: async functions and a ring of 64 numbers
// between two of them, which waits only when the ring is full or empty. (Its
// workers share no channel, and a message between two of them is dearer.)

class Channel {
  constructor(capacity) {
    this.ring = new Float64Array(capacity);
    this.capacity = capacity;
    this.head = 0;
    this.length = 0;
    this.closed = false;
    this.reader = null;
    this.writer = null;
  }
  get full() {
    return this.length === this.capacity;
  }
  get empty() {
    return this.length === 0;
  }
  room() {
    return new Promise((go) => (this.writer = go));
  }
  // Whether there is something to read, now or later.
  something() {
    return this.closed ? false : new Promise((go) => (this.reader = go));
  }
  put(v) {
    let at = this.head + this.length;
    if (at >= this.capacity) at -= this.capacity;
    this.ring[at] = v;
    this.length++;
    if (this.reader !== null) {
      const go = this.reader;
      this.reader = null;
      go(true);
    }
  }
  take() {
    const v = this.ring[this.head];
    this.head = this.head + 1 === this.capacity ? 0 : this.head + 1;
    this.length--;
    if (this.writer !== null) {
      const go = this.writer;
      this.writer = null;
      go();
    }
    return v;
  }
  close() {
    this.closed = true;
    if (this.reader !== null) this.reader(false);
  }
}

async function stage(input, output) {
  while (!input.empty || (await input.something())) {
    const v = input.take();
    if (output.full) await output.room();
    output.put(v + 1);
  }
  output.close();
}

async function produce(output, size) {
  for (let i = 0; i < size; i++) {
    if (output.full) await output.room();
    output.put(i);
  }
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
  produce(first, size);
  let sum = 0;
  while (!last.empty || (await last.something())) sum += last.take();
  console.log(String(sum));
}

main();

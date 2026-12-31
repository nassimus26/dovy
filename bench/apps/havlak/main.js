// Copyright 2011 Google Inc.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: Apache-2.0

// Havlak in JavaScript: main.dovy says what it is. Blocks and nodes are known
// by their number, loops are objects, and a search uses again the lists of
// the one before.

"use strict";

const MOD = 1000000007, NONE = -1;
const NON_HEADER = 0, REDUCIBLE = 1, SELF = 2, IRREDUCIBLE = 3;

class Graph {
  ins = [];
  outs = [];

  connect(from, to) {
    while (this.ins.length <= Math.max(from, to)) {
      this.ins.push([]);
      this.outs.push([]);
    }
    this.outs[from].push(to);
    this.ins[to].push(from);
  }

  diamond(start) {
    this.connect(start, start + 1);
    this.connect(start, start + 2);
    this.connect(start + 1, start + 3);
    this.connect(start + 2, start + 3);
    return start + 3;
  }

  straight(start) {
    this.connect(start, start + 1);
    return start + 1;
  }

  // A loop around two others, each around a diamond.
  baseLoop(from) {
    const header = this.straight(from);
    const first = this.diamond(header);
    const between = this.straight(first);
    const second = this.diamond(between);
    const footer = this.straight(second);
    this.connect(second, between);
    this.connect(first, header);
    this.connect(footer, from);
    return this.straight(footer);
  }

  enlarge() {
    let n = 2;
    for (let i = 0; i < 10; i++) {
      this.connect(2, n + 1);
      n++;
      for (let j = 0; j < 10; j++) {
        const top = n;
        n = this.straight(n);
        for (let k = 0; k < 5; k++) n = this.baseLoop(n);
        const bottom = this.straight(n);
        this.connect(n, top);
        n = bottom;
      }
      this.connect(n, 1);
    }
  }
}

// A loop with the blocks and the loops in it.
class Loop {
  children = [];
  parent = null;
  nesting = 0;
  depth = 0;
  constructor(header, reducible) {
    this.header = header;
    this.reducible = reducible;
    this.blocks = header === NONE ? [] : [header];
  }

  setParent(parent) {
    this.parent = parent;
    parent.children.push(this);
  }

  nest(depth) {
    this.depth = depth;
    for (const child of this.children) {
      child.nest(depth + 1);
      this.nesting = Math.max(this.nesting, child.nesting + 1);
    }
  }
}

// The loops found. The first is the root of all.
class LoopGraph {
  loops = [new Loop(NONE, true)];

  nest() {
    const root = this.loops[0];
    for (const l of this.loops) if (l.parent === null && l !== root) l.setParent(root);
    root.nest(0);
  }
}

function addNew(list, x) {
  if (!list.includes(x)) list.push(x);
}

// What is known of the blocks, by their number in a depth-first search.
// Blocks of one loop become one: `parent` leads to the block that stands for
// all.
class Finder {
  number = new Int32Array(0);
  pool = [];
  constructor(graph) { this.graph = graph; }

  prepare(size) {
    if (this.number.length < size) {
      this.number = new Int32Array(size);
      this.parent = new Int32Array(size);
      this.block = new Int32Array(size);
      this.last = new Int32Array(size);
      this.loop = new Array(size).fill(null);
      this.back = Array.from({ length: size }, () => []);
      this.others = Array.from({ length: size }, () => []);
    }
    this.number.fill(NONE);
    this.block.fill(NONE);
    this.loop.fill(null);
    for (let i = 0; i < size; i++) {
      this.parent[i] = i;
      if (this.back[i].length > 0) this.back[i].length = 0;
      if (this.others[i].length > 0) this.others[i].length = 0;
    }
  }

  search(at, current) {
    this.block[current] = at;
    this.number[at] = current;
    let last = current;
    const out = this.graph.outs[at];
    for (let i = 0; i < out.length; i++) {
      if (this.number[out[i]] === NONE) last = this.search(out[i], last + 1);
    }
    this.last[current] = last;
    return last;
  }

  find(at) {
    const parent = this.parent;
    let root = at;
    while (parent[root] !== root) root = parent[root];
    while (parent[at] !== root) {
      const next = parent[at];
      parent[at] = root;
      at = next;
    }
    return root;
  }

  // An edge from a block below in the search's tree goes back, and the
  // others don't.
  sortEdges(size) {
    const { block, number, last } = this;
    for (let w = 0; w < size; w++) {
      if (block[w] === NONE) continue;
      for (const from of this.graph.ins[block[w]]) {
        const v = number[from];
        if (v === NONE) continue;
        if (w <= v && v <= last[w]) this.back[w].push(v);
        else addNew(this.others[w], v);
      }
    }
  }

  findLoops(found) {
    const size = this.graph.ins.length;
    this.prepare(size);
    this.search(0, 0);
    this.sortEdges(size);

    // From the last block to the first, so that inner loops come before the
    // ones around them: goes up from the edges back to `w`, and collects the
    // body of its loop in `pool`.
    const { block, last, parent, loop, back, others, pool } = this;
    for (let w = size - 1; w >= 0; w--) {
      if (block[w] === NONE) continue;
      let kind = NON_HEADER;
      if (pool.length > 0) pool.length = 0;
      for (const v of back[w]) {
        if (v !== w) pool.push(this.find(v));
        else kind = SELF;
      }
      if (pool.length > 0) kind = REDUCIBLE;
      for (let at = 0; at < pool.length; at++) {
        for (const other of others[pool[at]]) {
          const y = this.find(other);
          if (y < w || y > last[w]) {
            // Another way into the loop.
            kind = IRREDUCIBLE;
            addNew(others[w], y);
          } else if (y !== w) {
            addNew(pool, y);
          }
        }
      }
      if (kind === NON_HEADER) continue;
      const made = new Loop(block[w], kind !== IRREDUCIBLE);
      found.loops.push(made);
      loop[w] = made;
      for (const node of pool) {
        parent[node] = w;
        if (loop[node] !== null) loop[node].setParent(made);
        else made.blocks.push(block[node]);
      }
    }
  }
}

const mix = (check, n) => (check * 31 + n) % MOD;

const size = Number(process.argv[2] ?? 50);
const graph = new Graph();
graph.baseLoop(0);
graph.connect(0, 2);
const finder = new Finder(graph);
const all = new LoopGraph();
for (let i = 0; i < 30 * size; i++) finder.findLoops(all);
graph.enlarge();
finder.findLoops(all);
let again = 0;
for (let i = 0; i < size; i++) {
  const loops = new LoopGraph();
  finder.findLoops(loops);
  again += loops.loops.length;
}
all.nest();
let check = 0;
for (const l of all.loops) {
  check = mix(check, l.depth * 10 + l.nesting);
  check = mix(check, l.blocks.length * 100 + l.children.length);
  check = mix(check, l.header * 2 + (l.reducible ? 1 : 0));
}
console.log(`${all.loops.length} ${graph.ins.length} ${again} ${all.loops[0].nesting} ${check}`);

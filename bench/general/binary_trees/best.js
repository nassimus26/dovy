// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in JavaScript at its best: the nodes of a tree live side by side
// in one Int32Array, two places a node, and name their children by position,
// so a tree is let go all at once and the collector has nothing to follow.

// The children of node `i` are at 2 * i and 2 * i + 1; -1 is no child.
class Pool {
  constructor(depth) {
    this.children = new Int32Array(4 << depth);
    this.used = 0;
  }
}

function make(pool, depth) {
  let left = -1, right = -1;
  if (depth > 0) {
    left = make(pool, depth - 1);
    right = make(pool, depth - 1);
  }
  const at = pool.used++;
  pool.children[2 * at] = left;
  pool.children[2 * at + 1] = right;
  return at;
}

function check(children, at) {
  let n = 1;
  const left = children[2 * at], right = children[2 * at + 1];
  if (left >= 0) n += check(children, left);
  if (right >= 0) n += check(children, right);
  return n;
}

function tree(pool, depth) {
  pool.used = 0;
  const root = make(pool, depth);
  return check(pool.children, root);
}

const size = process.argv.length > 2 ? Number(process.argv[2]) : 10;
const maxDepth = Math.max(size, 6);
const pool = new Pool(maxDepth + 1);
console.log(`stretch tree of depth ${maxDepth + 1}\t check: ${tree(pool, maxDepth + 1)}`);
const longPool = new Pool(maxDepth);
const longLived = make(longPool, maxDepth);
for (let depth = 4; depth <= maxDepth; depth += 2) {
  const iterations = 2 ** (maxDepth - depth + 4);
  let total = 0;
  for (let i = 0; i < iterations; i++) total += tree(pool, depth);
  console.log(`${iterations}\t trees of depth ${depth}\t check: ${total}`);
}
console.log(`long lived tree of depth ${maxDepth}\t check: ${check(longPool.children, longLived)}`);

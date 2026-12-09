// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in JavaScript, written as main.dovy is.

class Node {
  constructor(left, right) {
    this.left = left;
    this.right = right;
  }
}

function make(depth) {
  return depth === 0 ? new Node(null, null) : new Node(make(depth - 1), make(depth - 1));
}

function check(node) {
  let n = 1;
  if (node.left !== null) n += check(node.left);
  if (node.right !== null) n += check(node.right);
  return n;
}

const size = process.argv.length > 2 ? Number(process.argv[2]) : 10;
const maxDepth = Math.max(size, 6);
console.log(`stretch tree of depth ${maxDepth + 1}\t check: ${check(make(maxDepth + 1))}`);
const longLived = make(maxDepth);
for (let depth = 4; depth <= maxDepth; depth += 2) {
  const iterations = 2 ** (maxDepth - depth + 4);
  let total = 0;
  for (let i = 0; i < iterations; i++) total += check(make(depth));
  console.log(`${iterations}\t trees of depth ${depth}\t check: ${total}`);
}
console.log(`long lived tree of depth ${maxDepth}\t check: ${check(longLived)}`);

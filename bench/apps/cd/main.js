// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

// CD in JavaScript: main.dovy says what it is. Trees, vectors and motions are
// objects that hold references to each other.

"use strict";

const AIRCRAFT = 500, FRAMES = 200;
const MAX_X = 1000, MAX_Y = 1000, MAX_Z = 10, RADIUS = 1, VOXEL = 2;

class Vec3 {
  constructor(x, y, z) {
    this.x = x;
    this.y = y;
    this.z = z;
  }
  plus(o) { return new Vec3(this.x + o.x, this.y + o.y, this.z + o.z); }
  minus(o) { return new Vec3(this.x - o.x, this.y - o.y, this.z - o.z); }
  times(k) { return new Vec3(this.x * k, this.y * k, this.z * k); }
  dot(o) { return this.x * o.x + this.y * o.y + this.z * o.z; }
}

class Motion {
  constructor(sign, from, to) {
    this.sign = sign;
    this.from = from;
    this.to = to;
  }
}

class Node {
  value = null;
  left = null;
  right = null;
  red = true;
  constructor(x, y, parent) {
    this.x = x;
    this.y = y;
    this.parent = parent;
  }
}

// A red-black tree, whose keys are points.
class Tree {
  root = null;

  replace(x, y) {
    const p = x.parent;
    y.parent = p;
    if (p === null) this.root = y;
    else if (p.left === x) p.left = y;
    else p.right = y;
    x.parent = y;
  }

  rotateLeft(x) {
    const y = x.right;
    x.right = y.left;
    if (y.left !== null) y.left.parent = x;
    this.replace(x, y);
    y.left = x;
  }

  rotateRight(x) {
    const y = x.left;
    x.left = y.right;
    if (y.right !== null) y.right.parent = x;
    this.replace(x, y);
    y.right = x;
  }

  // The node of a key. The value of a new one is null.
  insert(x, y) {
    let parent = null, before = false;
    for (let at = this.root; at !== null; at = before ? at.left : at.right) {
      if (x === at.x && y === at.y) return at;
      parent = at;
      before = x < at.x || (x === at.x && y < at.y);
    }
    const made = new Node(x, y, parent);
    if (parent === null) this.root = made;
    else if (before) parent.left = made;
    else parent.right = made;
    this.balance(made);
    return made;
  }

  balance(x) {
    while (x !== this.root && x.parent.red) {
      const p = x.parent, g = p.parent, onLeft = p === g.left;
      const uncle = onLeft ? g.right : g.left;
      if (uncle !== null && uncle.red) {
        p.red = false;
        uncle.red = false;
        g.red = true;
        x = g;
        continue;
      }
      if (onLeft) {
        if (x === p.right) {
          x = p;
          this.rotateLeft(x);
        }
      } else if (x === p.left) {
        x = p;
        this.rotateRight(x);
      }
      x.parent.red = false;
      g.red = true;
      if (onLeft) this.rotateRight(g);
      else this.rotateLeft(g);
    }
    this.root.red = false;
  }
}

// When a motion on one axis is near [v, v + VOXEL], in frames, or null.
class Span {
  static ALWAYS = new Span(-Infinity, Infinity);
  constructor(low, high) {
    this.low = low;
    this.high = high;
  }
  static on(v, from, speed) {
    const r = RADIUS / 2;
    if (speed === 0) return v <= from + r && from - r <= v + VOXEL ? Span.ALWAYS : null;
    const a = (v - r - from) / speed, b = (v + VOXEL + r - from) / speed;
    const low = speed < 0 ? b : a, high = speed < 0 ? a : b;
    return low <= 1 && high >= 0 ? new Span(low, high) : null;
  }
}

function inVoxel(x, y, m) {
  if (x > MAX_X || x < 0 || y > MAX_Y || y < 0) return false;
  const onX = Span.on(x, m.from.x, m.to.x - m.from.x);
  if (onX === null) return false;
  const onY = Span.on(y, m.from.y, m.to.y - m.from.y);
  return onY !== null && onX.low <= onY.high && onY.low <= onX.high;
}

function voxelOf(x) {
  const v = VOXEL * Math.trunc(x / VOXEL);
  return x < 0 ? v - VOXEL : v;
}

// Goes from a voxel to those around it, as long as the motion is in them.
function draw(voxels, seen, x, y, m) {
  if (!inVoxel(x, y, m)) return;
  const mark = seen.insert(x, y);
  if (mark.value !== null) return;
  mark.value = true;
  const node = voxels.insert(x, y);
  if (node.value === null) node.value = [m];
  else node.value.push(m);
  draw(voxels, seen, x - VOXEL, y, m);
  draw(voxels, seen, x + VOXEL, y, m);
  draw(voxels, seen, x, y - VOXEL, m);
  draw(voxels, seen, x, y + VOXEL, m);
  draw(voxels, seen, x - VOXEL, y - VOXEL, m);
  draw(voxels, seen, x - VOXEL, y + VOXEL, m);
  draw(voxels, seen, x + VOXEL, y - VOXEL, m);
  draw(voxels, seen, x + VOXEL, y + VOXEL, m);
}

// Where two aircraft come within RADIUS of each other in a frame, or null.
function meeting(a, b) {
  const va = a.to.minus(a.from), vb = b.to.minus(b.from);
  const apart = a.from.minus(b.from), speed = va.minus(vb);
  const qa = speed.dot(speed);
  if (qa === 0) return Math.sqrt(apart.dot(apart)) <= RADIUS ? a.from.plus(b.from).times(0.5) : null;
  const qb = 2 * apart.dot(speed), qc = apart.dot(apart) - RADIUS * RADIUS;
  const d = qb * qb - 4 * qa * qc;
  if (d < 0) return null;
  const v1 = (-qb - Math.sqrt(d)) / (2 * qa), v2 = (-qb + Math.sqrt(d)) / (2 * qa);
  if (v1 > 1 || v2 < 0) return null;
  const v = v1 <= 0 ? 0 : v1;
  const w = a.from.plus(va.times(v)).plus(b.from.plus(vb.times(v))).times(0.5);
  return w.x >= 0 && w.x <= MAX_X && w.y >= 0 && w.y <= MAX_Y && w.z >= 0 && w.z <= MAX_Z ? w : null;
}

const mix = (check, n) => (check * 31 + n) % 1000000007;

class Found {
  count = 0;
  check = 0;
  sum = 0;

  // The meetings of a voxel, after those of the voxels before it.
  collide(node) {
    if (node === null) return;
    this.collide(node.left);
    const here = node.value;
    for (let i = 0; i < here.length; i++) {
      for (let j = i + 1; j < here.length; j++) {
        const a = here[i], b = here[j], w = meeting(a, b);
        if (w === null) continue;
        this.count++;
        this.check = mix(mix(this.check, a.sign), b.sign);
        this.sum += w.x + w.y + w.z;
      }
    }
    this.collide(node.right);
  }

  simulate() {
    const state = new Tree();
    for (let frame = 0; frame < FRAMES; frame++) {
      const time = frame / 10, even = Math.cos(time) * 2, odd = Math.sin(time) * 2;
      const motions = [];
      for (let i = 0; i < AIRCRAFT; i++) {
        const now = new Vec3(time, (i % 2 === 0 ? even : odd) + (i - i % 2) * 3, 10);
        const node = state.insert(i, 0);
        motions.push(new Motion(i, node.value ?? now, now));
        node.value = now;
      }
      const voxels = new Tree();
      for (const m of motions) draw(voxels, new Tree(), voxelOf(m.from.x), voxelOf(m.from.y), m);
      this.collide(voxels.root);
    }
  }
}

const size = Number(process.argv[2] ?? 1);
const found = new Found();
for (let i = 0; i < size; i++) found.simulate();
console.log(`${found.count} ${found.check} ${Math.trunc(found.sum * 1000)}`);

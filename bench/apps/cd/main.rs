// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

// CD in Rust: main.dovy says what it is. The nodes of a tree live in a
// vector and know each other by their number.

use std::cmp::Ordering;
use std::ops::{Add, Mul, Sub};

const AIRCRAFT: u32 = 500;
const FRAMES: u32 = 200;
const NONE: u32 = u32::MAX;
const MAX_X: f64 = 1000.0;
const MAX_Y: f64 = 1000.0;
const MAX_Z: f64 = 10.0;
const RADIUS: f64 = 1.0;
const VOXEL: f64 = 2.0;

#[derive(Clone, Copy)]
struct Vec3 {
    x: f64,
    y: f64,
    z: f64,
}

impl Vec3 {
    fn dot(self, o: Vec3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3 { x: self.x + o.x, y: self.y + o.y, z: self.z + o.z }
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3 { x: self.x - o.x, y: self.y - o.y, z: self.z - o.z }
    }
}

impl Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, k: f64) -> Vec3 {
        Vec3 { x: self.x * k, y: self.y * k, z: self.z * k }
    }
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
struct Point {
    x: f64,
    y: f64,
}

struct Motion {
    sign: u32,
    from: Vec3,
    to: Vec3,
}

struct Node<K> {
    key: K,
    left: u32,
    right: u32,
    parent: u32,
    red: bool,
}

// A red-black tree. Its nodes are known by the order in which they came.
struct Tree<K> {
    nodes: Vec<Node<K>>,
    root: u32,
}

impl<K: PartialOrd + Copy> Tree<K> {
    fn new() -> Self {
        Tree { nodes: Vec::new(), root: NONE }
    }

    fn clear(&mut self) {
        self.nodes.clear();
        self.root = NONE;
    }

    fn at(&mut self, i: u32) -> &mut Node<K> {
        &mut self.nodes[i as usize]
    }

    fn red(&self, i: u32) -> bool {
        self.nodes[i as usize].red
    }

    fn replace(&mut self, x: u32, y: u32) {
        let p = std::mem::replace(&mut self.at(x).parent, y);
        self.at(y).parent = p;
        if p == NONE {
            self.root = y;
        } else if self.at(p).left == x {
            self.at(p).left = y;
        } else {
            self.at(p).right = y;
        }
    }

    fn rotate_left(&mut self, x: u32) {
        let y = self.at(x).right;
        let inner = std::mem::replace(&mut self.at(y).left, x);
        self.at(x).right = inner;
        if inner != NONE {
            self.at(inner).parent = x;
        }
        self.replace(x, y);
    }

    fn rotate_right(&mut self, x: u32) {
        let y = self.at(x).left;
        let inner = std::mem::replace(&mut self.at(y).right, x);
        self.at(x).left = inner;
        if inner != NONE {
            self.at(inner).parent = x;
        }
        self.replace(x, y);
    }

    // The node of a key, which is a new one if it is the last.
    fn insert(&mut self, key: K) -> usize {
        let (mut parent, mut at, mut before) = (NONE, self.root, false);
        while at != NONE {
            let n = &self.nodes[at as usize];
            parent = at;
            match key.partial_cmp(&n.key) {
                Some(Ordering::Equal) => return at as usize,
                Some(Ordering::Less) => (at, before) = (n.left, true),
                _ => (at, before) = (n.right, false),
            }
        }
        let made = self.nodes.len() as u32;
        self.nodes.push(Node { key, left: NONE, right: NONE, parent, red: true });
        if parent == NONE {
            self.root = made;
        } else if before {
            self.at(parent).left = made;
        } else {
            self.at(parent).right = made;
        }
        self.balance(made);
        made as usize
    }

    fn balance(&mut self, mut x: u32) {
        while x != self.root {
            let p = self.at(x).parent;
            if !self.red(p) {
                break;
            }
            let g = self.at(p).parent;
            let Node { left, right, .. } = *self.at(g);
            let on_left = p == left;
            let uncle = if on_left { right } else { left };
            if uncle != NONE && self.red(uncle) {
                self.at(p).red = false;
                self.at(uncle).red = false;
                self.at(g).red = true;
                x = g;
                continue;
            }
            if on_left && x == self.at(p).right {
                x = p;
                self.rotate_left(x);
            } else if !on_left && x == self.at(p).left {
                x = p;
                self.rotate_right(x);
            }
            let p = self.at(x).parent;
            self.at(p).red = false;
            self.at(g).red = true;
            if on_left {
                self.rotate_right(g);
            } else {
                self.rotate_left(g);
            }
        }
        let root = self.root;
        self.at(root).red = false;
    }
}

// When a motion on one axis is near [v, v + VOXEL], in frames.
fn span(v: f64, from: f64, speed: f64) -> Option<(f64, f64)> {
    let r = RADIUS / 2.0;
    if speed == 0.0 {
        return (v <= from + r && from - r <= v + VOXEL).then_some((f64::NEG_INFINITY, f64::INFINITY));
    }
    let (a, b) = ((v - r - from) / speed, (v + VOXEL + r - from) / speed);
    let (low, high) = if speed < 0.0 { (b, a) } else { (a, b) };
    (low <= 1.0 && high >= 0.0).then_some((low, high))
}

fn in_voxel(v: Point, m: &Motion) -> bool {
    if v.x > MAX_X || v.x < 0.0 || v.y > MAX_Y || v.y < 0.0 {
        return false;
    }
    let Some(x) = span(v.x, m.from.x, m.to.x - m.from.x) else { return false };
    let Some(y) = span(v.y, m.from.y, m.to.y - m.from.y) else { return false };
    x.0 <= y.1 && y.0 <= x.1
}

fn voxel_of(x: f64) -> f64 {
    let v = VOXEL * (x / VOXEL).trunc();
    if x < 0.0 { v - VOXEL } else { v }
}

// The voxels that the motions of a frame go through, and the motions in each.
struct VoxelMap {
    voxels: Tree<Point>,
    motions: Vec<Vec<u32>>,
    seen: Tree<Point>,
}

impl VoxelMap {
    // Goes from a voxel to those around it, as long as the motion is in them.
    fn draw(&mut self, v: Point, m: &Motion) {
        if !in_voxel(v, m) {
            return;
        }
        let known = self.seen.nodes.len();
        if self.seen.insert(v) != known {
            return;
        }
        let at = self.voxels.insert(v);
        if at == self.motions.len() {
            self.motions.push(Vec::new());
        }
        self.motions[at].push(m.sign);
        for (x, y) in [
            (-VOXEL, 0.0),
            (VOXEL, 0.0),
            (0.0, -VOXEL),
            (0.0, VOXEL),
            (-VOXEL, -VOXEL),
            (-VOXEL, VOXEL),
            (VOXEL, -VOXEL),
            (VOXEL, VOXEL),
        ] {
            self.draw(Point { x: v.x + x, y: v.y + y }, m);
        }
    }

    fn clear(&mut self) {
        self.voxels.clear();
        for list in &mut self.motions {
            list.clear();
        }
    }
}

// Where two aircraft come within RADIUS of each other in a frame, if they do.
fn meeting(a: &Motion, b: &Motion) -> Option<Vec3> {
    let (va, vb) = (a.to - a.from, b.to - b.from);
    let (apart, speed) = (a.from - b.from, va - vb);
    let qa = speed.dot(speed);
    if qa == 0.0 {
        return (apart.dot(apart).sqrt() <= RADIUS).then(|| (a.from + b.from) * 0.5);
    }
    let qb = 2.0 * apart.dot(speed);
    let qc = apart.dot(apart) - RADIUS * RADIUS;
    let d = qb * qb - 4.0 * qa * qc;
    if d < 0.0 {
        return None;
    }
    let v1 = (-qb - d.sqrt()) / (2.0 * qa);
    let v2 = (-qb + d.sqrt()) / (2.0 * qa);
    if v1 > 1.0 || v2 < 0.0 {
        return None;
    }
    let v = if v1 <= 0.0 { 0.0 } else { v1 };
    let w = ((a.from + va * v) + (b.from + vb * v)) * 0.5;
    let inside = (0.0..=MAX_X).contains(&w.x) && (0.0..=MAX_Y).contains(&w.y) && (0.0..=MAX_Z).contains(&w.z);
    inside.then_some(w)
}

fn mix(check: i64, n: u32) -> i64 {
    (check * 31 + n as i64) % 1000000007
}

#[derive(Default)]
struct Found {
    count: i64,
    check: i64,
    sum: f64,
}

impl Found {
    // The meetings of a voxel, after those of the voxels before it.
    fn collide(&mut self, map: &VoxelMap, motions: &[Motion], voxel: u32) {
        if voxel == NONE {
            return;
        }
        let node = &map.voxels.nodes[voxel as usize];
        self.collide(map, motions, node.left);
        let here = &map.motions[voxel as usize];
        for (i, &a) in here.iter().enumerate() {
            for &b in &here[i + 1..] {
                let (a, b) = (&motions[a as usize], &motions[b as usize]);
                if let Some(w) = meeting(a, b) {
                    self.count += 1;
                    self.check = mix(mix(self.check, a.sign), b.sign);
                    self.sum += w.x + w.y + w.z;
                }
            }
        }
        self.collide(map, motions, node.right);
    }

    fn simulate(&mut self) {
        let mut state: Tree<u32> = Tree::new();
        let mut positions: Vec<Vec3> = Vec::new();
        let mut map = VoxelMap { voxels: Tree::new(), motions: Vec::new(), seen: Tree::new() };
        let mut motions = Vec::with_capacity(AIRCRAFT as usize);
        for frame in 0..FRAMES {
            let time = frame as f64 / 10.0;
            let across = [time.cos() * 2.0, time.sin() * 2.0];
            motions.clear();
            for i in 0..AIRCRAFT {
                let now = Vec3 { x: time, y: across[i as usize % 2] + ((i - i % 2) * 3) as f64, z: 10.0 };
                let at = state.insert(i);
                if at == positions.len() {
                    positions.push(now);
                }
                motions.push(Motion { sign: i, from: std::mem::replace(&mut positions[at], now), to: now });
            }
            map.clear();
            for m in &motions {
                map.seen.clear();
                map.draw(Point { x: voxel_of(m.from.x), y: voxel_of(m.from.y) }, m);
            }
            self.collide(&map, &motions, map.voxels.root);
        }
    }
}

fn main() {
    let size = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut found = Found::default();
    for _ in 0..size {
        found.simulate();
    }
    println!("{} {} {}", found.count, found.check, (found.sum * 1000.0) as i64);
}

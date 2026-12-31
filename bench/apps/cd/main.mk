// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

// CD in Mk: main.dovy says what it is. The nodes of a tree live in a list and
// know each other by their number.

import std.math

const Aircraft = 500
const Frames = 200
const None = -1
const MaxX = 1000.0
const MaxY = 1000.0
const MaxZ = 10.0
const Radius = 1.0
const Voxel = 2.0

struct Vec3 {
    x: f64
    y: f64
    z: f64
}

Vec3.Plus(&self, o: Vec3): Vec3 { return Vec3(x: self.x + o.x, y: self.y + o.y, z: self.z + o.z) }

Vec3.Minus(&self, o: Vec3): Vec3 { return Vec3(x: self.x - o.x, y: self.y - o.y, z: self.z - o.z) }

Vec3.Times(&self, k: f64): Vec3 { return Vec3(x: self.x * k, y: self.y * k, z: self.z * k) }

Vec3.Dot(&self, o: Vec3): f64 { return self.x * o.x + self.y * o.y + self.z * o.z }

struct Motion {
    sign: int
    start: Vec3
    end: Vec3
}

struct Node {
    x: f64
    y: f64
    left: int
    right: int
    parent: int
    red: bool
}

// A red-black tree, whose keys are points. Its nodes are known by the order
// in which they came.
struct Tree {
    nodes: List[Node]
    root: int
}

Tree.New(a: &Arena): Tree from a { return Tree(nodes: List[Node].New(a), root: None) }

Tree.Clear(mut self) {
    self.nodes.Clear()
    self.root = None
}

Tree.Replace(mut self, x: int, y: int) {
    p := self.nodes[x].parent
    self.nodes[y].parent = p
    if p == None {
        self.root = y
    } else if self.nodes[p].left == x {
        self.nodes[p].left = y
    } else {
        self.nodes[p].right = y
    }
    self.nodes[x].parent = y
}

Tree.RotateLeft(mut self, x: int) {
    y := self.nodes[x].right
    inner := self.nodes[y].left
    self.nodes[x].right = inner
    if inner != None { self.nodes[inner].parent = x }
    self.Replace(x, y)
    self.nodes[y].left = x
}

Tree.RotateRight(mut self, x: int) {
    y := self.nodes[x].left
    inner := self.nodes[y].right
    self.nodes[x].left = inner
    if inner != None { self.nodes[inner].parent = x }
    self.Replace(x, y)
    self.nodes[y].right = x
}

// The node of a key, which is a new one if it is the last.
Tree.Insert(mut self, x: f64, y: f64): OutOfMemory!int {
    var parent := None
    var at := self.root
    var before := false
    for at != None {
        n := &self.nodes[at]
        if x == n.x && y == n.y { return at }
        parent = at
        before = x < n.x || (x == n.x && y < n.y)
        at = if before { n.left } else { n.right }
    }
    made := self.nodes.Len()
    try self.nodes.Push(Node(x, y, left: None, right: None, parent, red: true))
    if parent == None {
        self.root = made
    } else if before {
        self.nodes[parent].left = made
    } else {
        self.nodes[parent].right = made
    }
    self.Balance(made)
    return made
}

Tree.Balance(mut self, made: int) {
    var x := made
    for x != self.root && self.nodes[self.nodes[x].parent].red {
        p := self.nodes[x].parent
        g := self.nodes[p].parent
        on_left := p == self.nodes[g].left
        uncle := if on_left { self.nodes[g].right } else { self.nodes[g].left }
        if uncle != None && self.nodes[uncle].red {
            self.nodes[p].red = false
            self.nodes[uncle].red = false
            self.nodes[g].red = true
            x = g
            continue
        }
        if on_left {
            if x == self.nodes[p].right {
                x = p
                self.RotateLeft(x)
            }
        } else if x == self.nodes[p].left {
            x = p
            self.RotateRight(x)
        }
        self.nodes[self.nodes[x].parent].red = false
        self.nodes[g].red = true
        if on_left { self.RotateRight(g) } else { self.RotateLeft(g) }
    }
    self.nodes[self.root].red = false
}

// When a motion on one axis is near [v, v + Voxel], in frames.
struct Span {
    near: bool
    low: f64
    high: f64
}

SpanOn(v: f64, start: f64, speed: f64): Span {
    r := Radius / 2.0
    if speed == 0.0 {
        return Span(near: v <= start + r && start - r <= v + Voxel, low: -1e300, high: 1e300)
    }
    a := (v - r - start) / speed
    b := (v + Voxel + r - start) / speed
    low := if speed < 0.0 { b } else { a }
    high := if speed < 0.0 { a } else { b }
    return Span(near: low <= 1.0 && high >= 0.0, low, high)
}

InVoxel(x: f64, y: f64, m: &Motion): bool {
    if x > MaxX || x < 0.0 || y > MaxY || y < 0.0 { return false }
    on_x := SpanOn(x, m.start.x, m.end.x - m.start.x)
    if !on_x.near { return false }
    on_y := SpanOn(y, m.start.y, m.end.y - m.start.y)
    return on_y.near && on_x.low <= on_y.high && on_y.low <= on_x.high
}

VoxelOf(x: f64): f64 {
    v := Voxel * Cast[f64](Cast[int](x / Voxel))
    return if x < 0.0 { v - Voxel } else { v }
}

// The voxels that the motions of a frame go through, and the motions in each.
struct VoxelMap {
    voxels: Tree
    motions: List[List[int]]
    seen: Tree
}

// Goes from a voxel to those around it, as long as the motion is in them.
VoxelMap.Draw(mut self, a: &Arena into self, x: f64, y: f64, m: &Motion): OutOfMemory!void {
    if !InVoxel(x, y, m) { return }
    known := self.seen.nodes.Len()
    if try self.seen.Insert(x, y) != known { return }
    at := try self.voxels.Insert(x, y)
    if at == self.motions.Len() { try self.motions.Push(List[int].New(a)) }
    try self.motions[at].Push(m.sign)
    try self.Draw(a, x - Voxel, y, m)
    try self.Draw(a, x + Voxel, y, m)
    try self.Draw(a, x, y - Voxel, m)
    try self.Draw(a, x, y + Voxel, m)
    try self.Draw(a, x - Voxel, y - Voxel, m)
    try self.Draw(a, x - Voxel, y + Voxel, m)
    try self.Draw(a, x + Voxel, y - Voxel, m)
    try self.Draw(a, x + Voxel, y + Voxel, m)
}

// Where two aircraft come within Radius of each other in a frame, if they do.
Meeting(a: &Motion, b: &Motion): ?Vec3 {
    va := a.end.Minus(a.start)
    vb := b.end.Minus(b.start)
    apart := a.start.Minus(b.start)
    speed := va.Minus(vb)
    qa := speed.Dot(speed)
    if qa == 0.0 {
        if math.Sqrt(apart.Dot(apart)) > Radius { return none }
        return some(a.start.Plus(b.start).Times(0.5))
    }
    qb := 2.0 * apart.Dot(speed)
    qc := apart.Dot(apart) - Radius * Radius
    d := qb * qb - 4.0 * qa * qc
    if d < 0.0 { return none }
    v1 := (-qb - math.Sqrt(d)) / (2.0 * qa)
    v2 := (-qb + math.Sqrt(d)) / (2.0 * qa)
    if v1 > 1.0 || v2 < 0.0 { return none }
    v := if v1 <= 0.0 { 0.0 } else { v1 }
    w := a.start.Plus(va.Times(v)).Plus(b.start.Plus(vb.Times(v))).Times(0.5)
    if w.x < 0.0 || w.x > MaxX || w.y < 0.0 || w.y > MaxY || w.z < 0.0 || w.z > MaxZ { return none }
    return some(w)
}

Mix(check: int, n: int): int { return (check * 31 + n) % 1000000007 }

struct Found {
    count: int
    check: int
    sum: f64
}

// The meetings of a voxel, after those of the voxels before it.
Found.Collide(mut self, map: &VoxelMap, motions: &List[Motion], at: int) {
    if at == None { return }
    n := &map.voxels.nodes[at]
    self.Collide(map, motions, n.left)
    here := &map.motions[at]
    for i in 0..here.Len() {
        for j in i + 1..here.Len() {
            a := &motions[here[i]]
            b := &motions[here[j]]
            w := Meeting(a, b) else { continue }
            self.count += 1
            self.check = Mix(Mix(self.check, a.sign), b.sign)
            self.sum += w.x + w.y + w.z
        }
    }
    self.Collide(map, motions, n.right)
}

Found.Simulate(mut self, a: &Arena): OutOfMemory!void {
    var state := Tree.New(a)
    var positions := List[Vec3].New(a)
    var motions := try List[Motion].WithCapacity(a, Aircraft)
    var map := VoxelMap(voxels: Tree.New(a), motions: List[List[int]].New(a), seen: Tree.New(a))
    for frame in 0..Frames {
        time := Cast[f64](frame) / 10.0
        even := math.Cos(time) * 2.0
        odd := math.Sin(time) * 2.0
        motions.Clear()
        for i in 0..Aircraft {
            across := if i % 2 == 0 { even } else { odd }
            now := Vec3(x: time, y: across + Cast[f64]((i - i % 2) * 3), z: 10.0)
            at := try state.Insert(Cast[f64](i), 0.0)
            if at == positions.Len() { try positions.Push(now) }
            try motions.Push(Motion(sign: i, start: positions[at], end: now))
            positions[at] = now
        }
        map.voxels.Clear()
        for i in 0..map.motions.Len() { map.motions[i].Clear() }
        for m in &motions {
            map.seen.Clear()
            try map.Draw(a, VoxelOf(m.start.x), VoxelOf(m.start.y), m)
        }
        self.Collide(&map, &motions, map.voxels.root)
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1 }
    var found := Found(count: 0, check: 0, sum: 0.0)
    for _ in 0..size {
        var a := try Arena.New(sys.heap)
        defer a.Free()
        try found.Simulate(&a)
    }
    sum := Cast[int](found.sum * 1000.0)
    count := found.count
    check := found.check
    try sys.Print("{count} {check} {sum}\n")
}

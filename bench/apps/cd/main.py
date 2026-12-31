# Copyright (c) 2001-2010, Purdue University. All rights reserved.
# Copyright (C) 2015 Apple Inc. All rights reserved.
# Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
# SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

"""CD in Python: main.dovy says what it is. Vectors and keys are tuples, and
the nodes of a tree hold references to each other."""

import sys
from math import cos, inf, sin, sqrt

AIRCRAFT, FRAMES = 500, 200
MAX_X, MAX_Y, MAX_Z = 1000.0, 1000.0, 10.0
RADIUS, VOXEL = 1.0, 2.0
HALF = RADIUS / 2
AROUND = [
    (-VOXEL, 0.0), (VOXEL, 0.0), (0.0, -VOXEL), (0.0, VOXEL),
    (-VOXEL, -VOXEL), (-VOXEL, VOXEL), (VOXEL, -VOXEL), (VOXEL, VOXEL),
]


class Node:
    __slots__ = ("key", "value", "left", "right", "parent", "red")

    def __init__(self, key, parent):
        self.key = key
        self.value = None
        self.left = None
        self.right = None
        self.parent = parent
        self.red = True


class Tree:
    """A red-black tree."""

    __slots__ = ("root",)

    def __init__(self):
        self.root = None

    def replace(self, x, y):
        p = x.parent
        y.parent = p
        if p is None:
            self.root = y
        elif p.left is x:
            p.left = y
        else:
            p.right = y
        x.parent = y

    def rotate_left(self, x):
        y = x.right
        inner = x.right = y.left
        if inner is not None:
            inner.parent = x
        self.replace(x, y)
        y.left = x

    def rotate_right(self, x):
        y = x.left
        inner = x.left = y.right
        if inner is not None:
            inner.parent = x
        self.replace(x, y)
        y.right = x

    def insert(self, key):
        """The node of a key. The value of a new one is None."""
        at = self.root
        if at is None:
            self.root = made = Node(key, None)
            made.red = False
            return made
        while True:
            here = at.key
            if key == here:
                return at
            if key < here:
                if at.left is None:
                    made = at.left = Node(key, at)
                    break
                at = at.left
            else:
                if at.right is None:
                    made = at.right = Node(key, at)
                    break
                at = at.right
        if at.red:
            self.balance(made)
        return made

    def balance(self, x):
        while x is not self.root and x.parent.red:
            p = x.parent
            g = p.parent
            on_left = p is g.left
            uncle = g.right if on_left else g.left
            if uncle is not None and uncle.red:
                p.red = uncle.red = False
                g.red = True
                x = g
                continue
            if on_left:
                if x is p.right:
                    x = p
                    self.rotate_left(x)
            elif x is p.left:
                x = p
                self.rotate_right(x)
            x.parent.red = False
            g.red = True
            if on_left:
                self.rotate_right(g)
            else:
                self.rotate_left(g)
        self.root.red = False


def span_on(v, start, speed):
    """When a motion on one axis is near [v, v + VOXEL], in frames, or
    None."""
    if speed == 0:
        return (-inf, inf) if v <= start + HALF and start - HALF <= v + VOXEL else None
    low = (v - HALF - start) / speed
    high = (v + VOXEL + HALF - start) / speed
    if speed < 0:
        low, high = high, low
    return (low, high) if low <= 1 and high >= 0 else None


def in_voxel(v, motion):
    x, y = v
    if x > MAX_X or x < 0 or y > MAX_Y or y < 0:
        return False
    _, start, end = motion
    on_x = span_on(x, start[0], end[0] - start[0])
    if on_x is None:
        return False
    on_y = span_on(y, start[1], end[1] - start[1])
    return on_y is not None and on_x[0] <= on_y[1] and on_y[0] <= on_x[1]


def voxel_of(x):
    v = VOXEL * int(x / VOXEL)
    return v - VOXEL if x < 0 else v


def draw(voxels, seen, v, motion):
    """Goes from a voxel to those around it, as long as the motion is in
    them."""
    if not in_voxel(v, motion):
        return
    mark = seen.insert(v)
    if mark.value:
        return
    mark.value = True
    node = voxels.insert(v)
    if node.value is None:
        node.value = [motion]
    else:
        node.value.append(motion)
    x, y = v
    for dx, dy in AROUND:
        draw(voxels, seen, (x + dx, y + dy), motion)


def meeting(a, b):
    """Where two aircraft come within RADIUS of each other in a frame, or
    None."""
    _, (ax, ay, az), (atx, aty, atz) = a
    _, (bx, by, bz), (btx, bty, btz) = b
    vax, vay, vaz = atx - ax, aty - ay, atz - az
    vbx, vby, vbz = btx - bx, bty - by, btz - bz
    dx, dy, dz = ax - bx, ay - by, az - bz
    sx, sy, sz = vax - vbx, vay - vby, vaz - vbz
    apart = dx * dx + dy * dy + dz * dz
    qa = sx * sx + sy * sy + sz * sz
    if qa == 0:
        return ((ax + bx) * 0.5, (ay + by) * 0.5, (az + bz) * 0.5) if sqrt(apart) <= RADIUS else None
    qb = 2 * (dx * sx + dy * sy + dz * sz)
    d = qb * qb - 4 * qa * (apart - RADIUS * RADIUS)
    if d < 0:
        return None
    v1 = (-qb - sqrt(d)) / (2 * qa)
    v2 = (-qb + sqrt(d)) / (2 * qa)
    if v1 > 1 or v2 < 0:
        return None
    v = 0.0 if v1 <= 0 else v1
    x = ((ax + vax * v) + (bx + vbx * v)) * 0.5
    y = ((ay + vay * v) + (by + vby * v)) * 0.5
    z = ((az + vaz * v) + (bz + vbz * v)) * 0.5
    return (x, y, z) if 0 <= x <= MAX_X and 0 <= y <= MAX_Y and 0 <= z <= MAX_Z else None


class Found:
    def __init__(self):
        self.count = 0
        self.check = 0
        self.sum = 0.0

    def collide(self, node):
        """The meetings of a voxel, after those of the voxels before it."""
        if node is None:
            return
        self.collide(node.left)
        here = node.value
        for i, a in enumerate(here):
            for b in here[i + 1:]:
                w = meeting(a, b)
                if w is not None:
                    self.count += 1
                    self.check = ((self.check * 31 + a[0]) * 31 + b[0]) % 1000000007
                    self.sum += w[0] + w[1] + w[2]
        self.collide(node.right)

    def simulate(self):
        state = Tree()
        for frame in range(FRAMES):
            time = frame / 10
            across = cos(time) * 2, sin(time) * 2
            motions = []
            for i in range(AIRCRAFT):
                now = time, across[i % 2] + (i - i % 2) * 3, 10.0
                node = state.insert(i)
                motions.append((i, node.value or now, now))
                node.value = now
            voxels = Tree()
            for m in motions:
                x, y, _ = m[1]
                draw(voxels, Tree(), (voxel_of(x), voxel_of(y)), m)
            self.collide(voxels.root)


def main():
    found = Found()
    for _ in range(int(sys.argv[1]) if len(sys.argv) > 1 else 1):
        found.simulate()
    print(found.count, found.check, int(found.sum * 1000))


main()

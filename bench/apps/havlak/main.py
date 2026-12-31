# Copyright 2011 Google Inc.
# Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
# SPDX-License-Identifier: Apache-2.0

"""Havlak in Python: main.dovy says what it is. Blocks and nodes are known by
their number, and loops are objects."""

import sys

MOD = 1000000007
NON_HEADER, REDUCIBLE, SELF, IRREDUCIBLE = range(4)


class Graph:
    def __init__(self):
        self.ins = []
        self.outs = []

    def connect(self, start, end):
        while len(self.ins) <= max(start, end):
            self.ins.append([])
            self.outs.append([])
        self.outs[start].append(end)
        self.ins[end].append(start)

    def diamond(self, start):
        self.connect(start, start + 1)
        self.connect(start, start + 2)
        self.connect(start + 1, start + 3)
        self.connect(start + 2, start + 3)
        return start + 3

    def straight(self, start):
        self.connect(start, start + 1)
        return start + 1

    def base_loop(self, start):
        """A loop around two others, each around a diamond."""
        header = self.straight(start)
        first = self.diamond(header)
        between = self.straight(first)
        second = self.diamond(between)
        footer = self.straight(second)
        self.connect(second, between)
        self.connect(first, header)
        self.connect(footer, start)
        return self.straight(footer)

    def enlarge(self):
        n = 2
        for _ in range(10):
            self.connect(2, n + 1)
            n += 1
            for _ in range(10):
                top = n
                n = self.straight(n)
                for _ in range(5):
                    n = self.base_loop(n)
                bottom = self.straight(n)
                self.connect(n, top)
                n = bottom
            self.connect(n, 1)


class Loop:
    """A loop with the blocks and the loops in it."""

    __slots__ = ("header", "reducible", "blocks", "children", "parent", "nesting", "depth")

    def __init__(self, header, reducible, blocks):
        self.header = header
        self.reducible = reducible
        self.blocks = blocks
        self.children = []
        self.parent = None
        self.nesting = 0
        self.depth = 0

    def set_parent(self, parent):
        self.parent = parent
        parent.children.append(self)

    def nest(self, depth):
        self.depth = depth
        for child in self.children:
            child.nest(depth + 1)
            self.nesting = max(self.nesting, child.nesting + 1)


def nest(loops):
    root = loops[0]
    for l in loops[1:]:
        if l.parent is None:
            l.set_parent(root)
    root.nest(0)


def new_loops():
    """The loops found. The first is the root of all."""
    return [Loop(-1, True, [])]


def find(parent, at):
    """The node that stands for all those of its loop."""
    root = at
    while parent[root] != root:
        root = parent[root]
    while parent[at] != root:
        parent[at], at = root, parent[at]
    return root


def find_loops(graph, found):
    size = len(graph.ins)
    outs = graph.outs
    number = [None] * size
    block = [None] * size
    last = [0] * size

    def search(at, current):
        block[current] = at
        number[at] = current
        below = current
        for target in outs[at]:
            if number[target] is None:
                below = search(target, below + 1)
        last[current] = below
        return below

    search(0, 0)

    # An edge from a block below in the search's tree goes back, and the
    # others don't.
    back = [[] for _ in range(size)]
    others = [[] for _ in range(size)]
    for w, name in enumerate(block):
        if name is None:
            continue
        for start in graph.ins[name]:
            v = number[start]
            if v is None:
                continue
            if w <= v <= last[w]:
                back[w].append(v)
            elif v not in others[w]:
                others[w].append(v)

    # From the last block to the first, so that inner loops come before the
    # ones around them: goes up from the edges back to `w`, and collects the
    # body of its loop in `pool`, which grows while it is read.
    parent = list(range(size))
    loop = [None] * size
    for w in range(size - 1, -1, -1):
        if not back[w]:
            continue
        kind = NON_HEADER
        pool = []
        for v in back[w]:
            if v != w:
                pool.append(find(parent, v))
            else:
                kind = SELF
        if pool:
            kind = REDUCIBLE
        end = last[w]
        for x in pool:
            for other in others[x]:
                y = find(parent, other)
                if not w <= y <= end:
                    # Another way into the loop.
                    kind = IRREDUCIBLE
                    if y not in others[w]:
                        others[w].append(y)
                elif y != w and y not in pool:
                    pool.append(y)
        blocks = [block[w]]
        made = Loop(block[w], kind != IRREDUCIBLE, blocks)
        found.append(made)
        loop[w] = made
        for node in pool:
            parent[node] = w
            if loop[node] is not None:
                loop[node].set_parent(made)
            else:
                blocks.append(block[node])


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 50
    sys.setrecursionlimit(20000)
    graph = Graph()
    graph.base_loop(0)
    graph.connect(0, 2)
    loops = new_loops()
    for _ in range(30 * size):
        find_loops(graph, loops)
    graph.enlarge()
    find_loops(graph, loops)
    again = 0
    for _ in range(size):
        others = new_loops()
        find_loops(graph, others)
        again += len(others)
    nest(loops)
    check = 0
    for l in loops:
        check = (check * 31 + l.depth * 10 + l.nesting) % MOD
        check = (check * 31 + len(l.blocks) * 100 + len(l.children)) % MOD
        check = (check * 31 + l.header * 2 + l.reducible) % MOD
    print(len(loops), len(graph.ins), again, loops[0].nesting, check)


main()

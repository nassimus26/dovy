// Copyright 2011 Google Inc.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: Apache-2.0

// Havlak in Rust: main.dovy says what it is. Blocks, loops and nodes are
// known by their number, and a search uses again the memory of the one before.

const MOD: i64 = 1000000007;
const NONE: u32 = u32::MAX;

#[derive(Default)]
struct BasicBlock {
    ins: Vec<u32>,
    outs: Vec<u32>,
}

#[derive(Default)]
struct Graph {
    blocks: Vec<BasicBlock>,
}

impl Graph {
    fn connect(&mut self, from: u32, to: u32) {
        let count = from.max(to) as usize + 1;
        if self.blocks.len() < count {
            self.blocks.resize_with(count, Default::default);
        }
        self.blocks[from as usize].outs.push(to);
        self.blocks[to as usize].ins.push(from);
    }

    fn diamond(&mut self, start: u32) -> u32 {
        self.connect(start, start + 1);
        self.connect(start, start + 2);
        self.connect(start + 1, start + 3);
        self.connect(start + 2, start + 3);
        start + 3
    }

    fn straight(&mut self, start: u32) -> u32 {
        self.connect(start, start + 1);
        start + 1
    }

    // A loop around two others, each around a diamond.
    fn base_loop(&mut self, from: u32) -> u32 {
        let header = self.straight(from);
        let first = self.diamond(header);
        let between = self.straight(first);
        let second = self.diamond(between);
        let footer = self.straight(second);
        self.connect(second, between);
        self.connect(first, header);
        self.connect(footer, from);
        self.straight(footer)
    }

    fn enlarge(&mut self) {
        let mut n = 2;
        for _ in 0..10 {
            self.connect(2, n + 1);
            n += 1;
            for _ in 0..10 {
                let top = n;
                n = self.straight(n);
                for _ in 0..5 {
                    n = self.base_loop(n);
                }
                let bottom = self.straight(n);
                self.connect(n, top);
                n = bottom;
            }
            self.connect(n, 1);
        }
    }
}

// A loop with the blocks and the loops in it.
struct Loop {
    blocks: Vec<u32>,
    children: Vec<u32>,
    header: u32,
    parent: u32,
    nesting: i64,
    depth: i64,
    reducible: bool,
}

// The loops found. Loop 0 is the root of all.
struct LoopGraph {
    loops: Vec<Loop>,
}

impl LoopGraph {
    fn new() -> Self {
        let mut graph = LoopGraph { loops: Vec::new() };
        graph.add(NONE, true, Vec::new());
        graph
    }

    fn add(&mut self, header: u32, reducible: bool, blocks: Vec<u32>) -> u32 {
        self.loops.push(Loop { blocks, children: Vec::new(), header, parent: NONE, nesting: 0, depth: 0, reducible });
        self.loops.len() as u32 - 1
    }

    fn set_parent(&mut self, child: u32, parent: u32) {
        self.loops[child as usize].parent = parent;
        self.loops[parent as usize].children.push(child);
    }

    fn nest_from(&mut self, at: usize, depth: i64) {
        self.loops[at].depth = depth;
        for i in 0..self.loops[at].children.len() {
            let child = self.loops[at].children[i] as usize;
            self.nest_from(child, depth + 1);
            self.loops[at].nesting = self.loops[at].nesting.max(self.loops[child].nesting + 1);
        }
    }

    fn nest(&mut self) {
        for i in 1..self.loops.len() {
            if self.loops[i].parent == NONE {
                self.set_parent(i as u32, 0);
            }
        }
        self.nest_from(0, 0);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    NonHeader,
    Reducible,
    Own,
    Irreducible,
}

// What is known of a block, by its number in the depth-first search. Blocks
// of one loop become one: `parent` leads to the block that stands for all.
#[derive(Default)]
struct Node {
    parent: u32,
    block: u32,
    found: u32,
    last: u32,
    back: Vec<u32>,
    others: Vec<u32>,
}

fn search(graph: &Graph, nodes: &mut [Node], number: &mut [u32], block: u32, current: u32) -> u32 {
    nodes[current as usize].block = block;
    number[block as usize] = current;
    let mut last = current;
    for &target in &graph.blocks[block as usize].outs {
        if number[target as usize] == NONE {
            last = search(graph, nodes, number, target, last + 1);
        }
    }
    nodes[current as usize].last = last;
    last
}

fn find(nodes: &mut [Node], mut at: u32) -> u32 {
    let mut root = at;
    while nodes[root as usize].parent != root {
        root = nodes[root as usize].parent;
    }
    while nodes[at as usize].parent != root {
        at = std::mem::replace(&mut nodes[at as usize].parent, root);
    }
    root
}

fn add_new(list: &mut Vec<u32>, x: u32) {
    if !list.contains(&x) {
        list.push(x);
    }
}

#[derive(Default)]
struct Finder {
    nodes: Vec<Node>,
    number: Vec<u32>,
    pool: Vec<u32>,
}

fn find_loops(Finder { nodes, number, pool }: &mut Finder, graph: &Graph, found: &mut LoopGraph) {
    let size = graph.blocks.len();
    number.clear();
    number.resize(size, NONE);
    nodes.resize_with(size, Default::default);
    for (i, node) in nodes.iter_mut().enumerate() {
        node.parent = i as u32;
        node.block = NONE;
        node.found = NONE;
        node.back.clear();
        node.others.clear();
    }
    search(graph, nodes, number, 0, 0);

    // An edge from a block below in the search's tree goes back, and the
    // others don't.
    for (w, node) in nodes.iter_mut().enumerate() {
        if node.block == NONE {
            continue;
        }
        for &from in &graph.blocks[node.block as usize].ins {
            let v = number[from as usize];
            if v == NONE {
                continue;
            }
            if (w as u32..=node.last).contains(&v) {
                node.back.push(v);
            } else {
                add_new(&mut node.others, v);
            }
        }
    }

    // From the last block to the first, so that inner loops come before the
    // ones around them: goes up from the edges back to `w`, and collects the
    // body of its loop in `pool`.
    for w in (0..size as u32).rev() {
        let Node { block, last, .. } = nodes[w as usize];
        if block == NONE {
            continue;
        }
        let mut kind = Kind::NonHeader;
        pool.clear();
        for i in 0..nodes[w as usize].back.len() {
            let v = nodes[w as usize].back[i];
            if v != w {
                pool.push(find(nodes, v));
            } else {
                kind = Kind::Own;
            }
        }
        if !pool.is_empty() {
            kind = Kind::Reducible;
        }
        let mut at = 0;
        while at < pool.len() {
            let x = pool[at] as usize;
            for i in 0..nodes[x].others.len() {
                let other = nodes[x].others[i];
                let y = find(nodes, other);
                if !(w..=last).contains(&y) {
                    // Another way into the loop.
                    kind = Kind::Irreducible;
                    add_new(&mut nodes[w as usize].others, y);
                } else if y != w {
                    add_new(pool, y);
                }
            }
            at += 1;
        }
        if kind == Kind::NonHeader {
            continue;
        }
        let made = found.add(block, kind != Kind::Irreducible, vec![block]);
        nodes[w as usize].found = made;
        for &i in &*pool {
            let node = &mut nodes[i as usize];
            node.parent = w;
            if node.found != NONE {
                found.set_parent(node.found, made);
            } else {
                found.loops[made as usize].blocks.push(node.block);
            }
        }
    }
}

fn mix(check: i64, n: i64) -> i64 {
    (check * 31 + n) % MOD
}

fn main() {
    let size = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(50);
    let mut graph = Graph::default();
    graph.base_loop(0);
    graph.connect(0, 2);
    let mut finder = Finder::default();
    let mut all = LoopGraph::new();
    for _ in 0..30 * size {
        find_loops(&mut finder, &graph, &mut all);
    }
    graph.enlarge();
    find_loops(&mut finder, &graph, &mut all);
    let mut again = 0;
    for _ in 0..size {
        let mut loops = LoopGraph::new();
        find_loops(&mut finder, &graph, &mut loops);
        again += loops.loops.len();
    }
    all.nest();
    let mut check = 0;
    for l in &all.loops {
        let header = if l.header == NONE { -1 } else { l.header as i64 };
        check = mix(check, l.depth * 10 + l.nesting);
        check = mix(check, (l.blocks.len() * 100 + l.children.len()) as i64);
        check = mix(check, header * 2 + l.reducible as i64);
    }
    println!("{} {} {again} {} {check}", all.loops.len(), graph.blocks.len(), all.loops[0].nesting);
}

// Copyright 2011 Google Inc.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: Apache-2.0

// Havlak in Go: main.dovy says what it is. Blocks, loops and nodes are known
// by their number, and a search uses again the memory of the one before.

package main

import (
	"fmt"
	"os"
	"slices"
	"strconv"
)

const mod = 1000000007
const none = -1

type basicBlock struct{ in, out []int32 }

type graph struct{ blocks []basicBlock }

func (g *graph) connect(from, to int32) {
	for len(g.blocks) <= int(max(from, to)) {
		g.blocks = append(g.blocks, basicBlock{})
	}
	g.blocks[from].out = append(g.blocks[from].out, to)
	g.blocks[to].in = append(g.blocks[to].in, from)
}

func (g *graph) diamond(start int32) int32 {
	g.connect(start, start+1)
	g.connect(start, start+2)
	g.connect(start+1, start+3)
	g.connect(start+2, start+3)
	return start + 3
}

func (g *graph) straight(start int32) int32 {
	g.connect(start, start+1)
	return start + 1
}

// A loop around two others, each around a diamond.
func (g *graph) baseLoop(from int32) int32 {
	header := g.straight(from)
	first := g.diamond(header)
	between := g.straight(first)
	second := g.diamond(between)
	footer := g.straight(second)
	g.connect(second, between)
	g.connect(first, header)
	g.connect(footer, from)
	return g.straight(footer)
}

func (g *graph) enlarge() {
	n := int32(2)
	for range 10 {
		g.connect(2, n+1)
		n++
		for range 10 {
			top := n
			n = g.straight(n)
			for range 5 {
				n = g.baseLoop(n)
			}
			bottom := g.straight(n)
			g.connect(n, top)
			n = bottom
		}
		g.connect(n, 1)
	}
}

// A loop with the blocks and the loops in it.
type loop struct {
	blocks, children []int32
	header, parent   int32
	nesting, depth   int
	reducible        bool
}

// The loops found. Loop 0 is the root of all.
type loopGraph struct{ loops []loop }

func newLoopGraph() *loopGraph {
	return &loopGraph{loops: []loop{{header: none, parent: none, reducible: true}}}
}

func (g *loopGraph) setParent(child, parent int32) {
	g.loops[child].parent = parent
	l := &g.loops[parent]
	l.children = append(l.children, child)
}

func (g *loopGraph) nestFrom(at int32, depth int) {
	l := &g.loops[at]
	l.depth = depth
	for _, child := range l.children {
		g.nestFrom(child, depth+1)
		l.nesting = max(l.nesting, g.loops[child].nesting+1)
	}
}

func (g *loopGraph) nest() {
	for i := 1; i < len(g.loops); i++ {
		if g.loops[i].parent == none {
			g.setParent(int32(i), 0)
		}
	}
	g.nestFrom(0, 0)
}

const (
	nonHeader = iota
	reducible
	self
	irreducible
)

// What is known of a block, by its number in the depth-first search. Blocks
// of one loop become one: `parent` leads to the block that stands for all.
type node struct {
	parent, block, loop, last int32
	back, others              []int32
}

type finder struct {
	graph        *graph
	nodes        []node
	number, pool []int32
}

func (f *finder) search(block, current int32) int32 {
	f.nodes[current].block = block
	f.number[block] = current
	last := current
	for _, target := range f.graph.blocks[block].out {
		if f.number[target] == none {
			last = f.search(target, last+1)
		}
	}
	f.nodes[current].last = last
	return last
}

func (f *finder) find(at int32) int32 {
	nodes := f.nodes
	root := at
	for nodes[root].parent != root {
		root = nodes[root].parent
	}
	for nodes[at].parent != root {
		at, nodes[at].parent = nodes[at].parent, root
	}
	return root
}

func addNew(list []int32, x int32) []int32 {
	if slices.Contains(list, x) {
		return list
	}
	return append(list, x)
}

func (f *finder) findLoops(found *loopGraph) {
	g := f.graph
	size := len(g.blocks)
	if len(f.nodes) < size {
		f.nodes = make([]node, size)
		f.number = make([]int32, size)
	}
	nodes := f.nodes
	for i := range nodes {
		n := &nodes[i]
		*n = node{parent: int32(i), block: none, loop: none, back: n.back[:0], others: n.others[:0]}
		f.number[i] = none
	}
	f.search(0, 0)

	// An edge from a block below in the search's tree goes back, and the
	// others don't.
	for i := range nodes {
		n := &nodes[i]
		if n.block == none {
			continue
		}
		for _, from := range g.blocks[n.block].in {
			v := f.number[from]
			if v == none {
				continue
			}
			if int32(i) <= v && v <= n.last {
				n.back = append(n.back, v)
			} else {
				n.others = addNew(n.others, v)
			}
		}
	}

	// From the last block to the first, so that inner loops come before the
	// ones around them: goes up from the edges back to `w`, and collects the
	// body of its loop in `pool`.
	pool := f.pool
	for w := int32(size - 1); w >= 0; w-- {
		head := &nodes[w]
		if head.block == none {
			continue
		}
		kind := nonHeader
		pool = pool[:0]
		for _, v := range head.back {
			if v != w {
				pool = append(pool, f.find(v))
			} else {
				kind = self
			}
		}
		if len(pool) > 0 {
			kind = reducible
		}
		for at := 0; at < len(pool); at++ {
			for _, other := range nodes[pool[at]].others {
				y := f.find(other)
				if y < w || y > head.last {
					// Another way into the loop.
					kind = irreducible
					head.others = addNew(head.others, y)
				} else if y != w {
					pool = addNew(pool, y)
				}
			}
		}
		if kind == nonHeader {
			continue
		}
		made := int32(len(found.loops))
		blocks := append(make([]int32, 0, 4), head.block)
		found.loops = append(found.loops, loop{header: head.block, parent: none, reducible: kind != irreducible})
		head.loop = made
		for _, i := range pool {
			n := &nodes[i]
			n.parent = w
			if n.loop != none {
				found.setParent(n.loop, made)
			} else {
				blocks = append(blocks, n.block)
			}
		}
		found.loops[made].blocks = blocks
	}
	f.pool = pool
}

func mix(check, n int) int { return (check*31 + n) % mod }

func main() {
	size := 50
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	g := &graph{}
	g.baseLoop(0)
	g.connect(0, 2)
	f := &finder{graph: g}
	all := newLoopGraph()
	for range 30 * size {
		f.findLoops(all)
	}
	g.enlarge()
	f.findLoops(all)
	again := 0
	for range size {
		loops := newLoopGraph()
		f.findLoops(loops)
		again += len(loops.loops)
	}
	all.nest()
	check := 0
	for _, l := range all.loops {
		kind := int(l.header) * 2
		if l.reducible {
			kind++
		}
		check = mix(check, l.depth*10+l.nesting)
		check = mix(check, len(l.blocks)*100+len(l.children))
		check = mix(check, kind)
	}
	fmt.Println(len(all.loops), len(g.blocks), again, all.loops[0].nesting, check)
}

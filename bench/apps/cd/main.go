// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

// CD in Go: main.dovy says what it is. The nodes of a tree live in a slice
// and know each other by their number.

package main

import (
	"fmt"
	"math"
	"os"
	"strconv"
)

const (
	aircraft = 500
	frames   = 200
	none     = -1
	maxX     = 1000.0
	maxY     = 1000.0
	maxZ     = 10.0
	radius   = 1.0
	voxel    = 2.0
)

type vec3 struct{ x, y, z float64 }

func (a vec3) plus(b vec3) vec3     { return vec3{a.x + b.x, a.y + b.y, a.z + b.z} }
func (a vec3) minus(b vec3) vec3    { return vec3{a.x - b.x, a.y - b.y, a.z - b.z} }
func (a vec3) times(k float64) vec3 { return vec3{a.x * k, a.y * k, a.z * k} }
func (a vec3) dot(b vec3) float64   { return a.x*b.x + a.y*b.y + a.z*b.z }

type point struct{ x, y float64 }

type motion struct {
	sign     int32
	from, to vec3
}

type node struct {
	key                 point
	left, right, parent int32
	red                 bool
}

// A red-black tree. Its nodes are known by the order in which they came.
type tree struct {
	nodes []node
	root  int32
}

func (t *tree) clear() {
	t.nodes = t.nodes[:0]
	t.root = none
}

func (t *tree) replace(x, y int32) {
	n := t.nodes
	p := n[x].parent
	n[y].parent = p
	if p == none {
		t.root = y
	} else if n[p].left == x {
		n[p].left = y
	} else {
		n[p].right = y
	}
	n[x].parent = y
}

func (t *tree) rotateLeft(x int32) {
	n := t.nodes
	y := n[x].right
	inner := n[y].left
	n[x].right = inner
	if inner != none {
		n[inner].parent = x
	}
	t.replace(x, y)
	n[y].left = x
}

func (t *tree) rotateRight(x int32) {
	n := t.nodes
	y := n[x].left
	inner := n[y].right
	n[x].left = inner
	if inner != none {
		n[inner].parent = x
	}
	t.replace(x, y)
	n[y].right = x
}

// The node of a key, which is a new one if it is the last.
func (t *tree) insert(key point) int32 {
	parent, at, before := int32(none), t.root, false
	for at != none {
		n := &t.nodes[at]
		if key == n.key {
			return at
		}
		parent = at
		before = key.x < n.key.x || key.x == n.key.x && key.y < n.key.y
		if before {
			at = n.left
		} else {
			at = n.right
		}
	}
	made := int32(len(t.nodes))
	t.nodes = append(t.nodes, node{key, none, none, parent, true})
	n := t.nodes
	if parent == none {
		t.root = made
	} else if before {
		n[parent].left = made
	} else {
		n[parent].right = made
	}
	for x := made; x != t.root && n[n[x].parent].red; {
		p := n[x].parent
		g := n[p].parent
		onLeft := p == n[g].left
		uncle := n[g].left
		if onLeft {
			uncle = n[g].right
		}
		if uncle != none && n[uncle].red {
			n[p].red, n[uncle].red, n[g].red = false, false, true
			x = g
			continue
		}
		if onLeft {
			if x == n[p].right {
				x = p
				t.rotateLeft(x)
			}
		} else if x == n[p].left {
			x = p
			t.rotateRight(x)
		}
		n[n[x].parent].red = false
		n[g].red = true
		if onLeft {
			t.rotateRight(g)
		} else {
			t.rotateLeft(g)
		}
	}
	n[t.root].red = false
	return made
}

// When a motion on one axis is near [v, v + voxel], in frames.
func spanOn(v, from, speed float64) (low, high float64, near bool) {
	const r = radius / 2
	if speed == 0 {
		return math.Inf(-1), math.Inf(1), v <= from+r && from-r <= v+voxel
	}
	low, high = (v-r-from)/speed, (v+voxel+r-from)/speed
	if speed < 0 {
		low, high = high, low
	}
	return low, high, low <= 1 && high >= 0
}

func inVoxel(v point, m *motion) bool {
	if v.x > maxX || v.x < 0 || v.y > maxY || v.y < 0 {
		return false
	}
	lowX, highX, near := spanOn(v.x, m.from.x, m.to.x-m.from.x)
	if !near {
		return false
	}
	lowY, highY, near := spanOn(v.y, m.from.y, m.to.y-m.from.y)
	return near && lowX <= highY && lowY <= highX
}

func voxelOf(x float64) float64 {
	v := voxel * float64(int(x/voxel))
	if x < 0 {
		return v - voxel
	}
	return v
}

// The voxels that the motions of a frame go through, and the motions in each.
type voxelMap struct {
	voxels  tree
	motions [][]int32
	seen    tree
}

var around = [...]point{{-voxel, 0}, {voxel, 0}, {0, -voxel}, {0, voxel}, {-voxel, -voxel}, {-voxel, voxel}, {voxel, -voxel}, {voxel, voxel}}

// Goes from a voxel to those around it, as long as the motion is in them.
func (g *voxelMap) draw(v point, m *motion) {
	if !inVoxel(v, m) {
		return
	}
	known := len(g.seen.nodes)
	if int(g.seen.insert(v)) != known {
		return
	}
	at := int(g.voxels.insert(v))
	if at == len(g.motions) {
		g.motions = append(g.motions, nil)
	}
	g.motions[at] = append(g.motions[at], m.sign)
	for i := range around {
		g.draw(point{v.x + around[i].x, v.y + around[i].y}, m)
	}
}

func between(x, high float64) bool { return x >= 0 && x <= high }

// Where two aircraft come within radius of each other in a frame, if they do.
func meeting(a, b *motion) (vec3, bool) {
	va, vb := a.to.minus(a.from), b.to.minus(b.from)
	apart, speed := a.from.minus(b.from), va.minus(vb)
	qa := speed.dot(speed)
	if qa == 0 {
		return a.from.plus(b.from).times(0.5), math.Sqrt(apart.dot(apart)) <= radius
	}
	qb := 2 * apart.dot(speed)
	qc := apart.dot(apart) - radius*radius
	d := qb*qb - 4*qa*qc
	if d < 0 {
		return vec3{}, false
	}
	v1 := (-qb - math.Sqrt(d)) / (2 * qa)
	v2 := (-qb + math.Sqrt(d)) / (2 * qa)
	if v1 > 1 || v2 < 0 {
		return vec3{}, false
	}
	v := v1
	if v1 <= 0 {
		v = 0
	}
	w := a.from.plus(va.times(v)).plus(b.from.plus(vb.times(v))).times(0.5)
	return w, between(w.x, maxX) && between(w.y, maxY) && between(w.z, maxZ)
}

func mix(check int, n int32) int { return (check*31 + int(n)) % 1000000007 }

type meetings struct {
	count, check int
	sum          float64
}

// The meetings of a voxel, after those of the voxels before it.
func (f *meetings) collide(g *voxelMap, motions []motion, at int32) {
	if at == none {
		return
	}
	n := &g.voxels.nodes[at]
	f.collide(g, motions, n.left)
	here := g.motions[at]
	for i := range here {
		for _, j := range here[i+1:] {
			a, b := &motions[here[i]], &motions[j]
			if w, ok := meeting(a, b); ok {
				f.count++
				f.check = mix(mix(f.check, a.sign), b.sign)
				f.sum += w.x + w.y + w.z
			}
		}
	}
	f.collide(g, motions, n.right)
}

func (f *meetings) simulate() {
	state := tree{root: none}
	var positions []vec3
	g := &voxelMap{}
	motions := make([]motion, aircraft)
	for frame := range frames {
		time := float64(frame) / 10
		across := [2]float64{math.Cos(time) * 2, math.Sin(time) * 2}
		for i := range motions {
			now := vec3{time, across[i%2] + float64((i-i%2)*3), 10}
			at := int(state.insert(point{float64(i), 0}))
			if at == len(positions) {
				positions = append(positions, now)
			}
			motions[i] = motion{int32(i), positions[at], now}
			positions[at] = now
		}
		g.voxels.clear()
		for i := range g.motions {
			g.motions[i] = g.motions[i][:0]
		}
		for i := range motions {
			g.seen.clear()
			m := &motions[i]
			g.draw(point{voxelOf(m.from.x), voxelOf(m.from.y)}, m)
		}
		f.collide(g, motions, g.voxels.root)
	}
}

func main() {
	size := 1
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	f := meetings{}
	for range size {
		f.simulate()
	}
	fmt.Println(f.count, f.check, int(f.sum*1000))
}

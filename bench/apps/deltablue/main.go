// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// DeltaBlue in Go: main.dovy says what it is. The four kinds of constraint
// are one structure, told apart by its kind.

package main

import (
	"fmt"
	"os"
	"slices"
	"strconv"
)

// From the strongest to the weakest.
const (
	required = iota
	strongPreferred
	preferred
	strongDefault
	normal
	weakDefault
	weakest
)
const (
	stay = iota
	edit
	equal
	scaled
)
const (
	none = iota
	forward
	backward
)
const rounds, mod = 20, 1000000007

type variable struct {
	value       int
	by          *constraint
	constraints []*constraint
	mark, walk  int
	stay        bool
}

// `b` is what the constraint sets when it points forward: the one variable
// of a stay or an edit, the second of the others.
type constraint struct {
	a, b, scale, offset       *variable
	kind, strength, direction int
}

func (c *constraint) output() *variable {
	if c.direction == backward {
		return c.a
	}
	return c.b
}

func (c *constraint) input() *variable {
	if c.direction == backward {
		return c.b
	}
	return c.a
}

func (c *constraint) execute() {
	switch c.kind {
	case equal:
		c.output().value = c.input().value
	case scaled:
		if c.direction == forward {
			c.b.value = c.a.value*c.scale.value + c.offset.value
		} else {
			c.a.value = (c.b.value - c.offset.value) / c.scale.value
		}
	}
}

func choice(yes bool, direction int) int {
	if yes {
		return direction
	}
	return none
}

// Chooses which variable to set, if the constraint can be satisfied: one
// not yet marked, and held by something weaker.
func (c *constraint) choose(mark int) {
	a, b := c.a, c.b
	toB := b.mark != mark && c.strength < b.walk
	if a == nil {
		c.direction = choice(toB, forward)
		return
	}
	toA := a.mark != mark && c.strength < a.walk
	switch {
	case a.mark == mark:
		c.direction = choice(toB, forward)
	case b.mark == mark || a.walk > b.walk:
		c.direction = choice(toA, backward)
	default:
		c.direction = choice(toB, forward)
	}
}

func (v *variable) known(mark int) bool { return v.mark == mark || v.stay || v.by == nil }

func (c *constraint) inputsKnown(mark int) bool {
	return c.a == nil || c.input().known(mark) && (c.kind != scaled || c.scale.known(mark) && c.offset.known(mark))
}

func (c *constraint) recalculate() {
	out := c.output()
	if c.a == nil {
		out.walk = c.strength
		out.stay = c.kind != edit
	} else {
		in := c.input()
		out.walk = max(c.strength, in.walk)
		out.stay = in.stay && (c.kind != scaled || c.scale.stay && c.offset.stay)
	}
	if out.stay {
		c.execute()
	}
}

type planner struct {
	mark int
	todo []*constraint
	// Has room for all that the problem needs, so they never move.
	made []constraint
}

func newPlanner(n int) *planner { return &planner{made: make([]constraint, 0, n)} }

func (p *planner) pop() *constraint {
	last := len(p.todo) - 1
	c := p.todo[last]
	p.todo = p.todo[:last]
	return c
}

// Adds the satisfied constraints that read a variable to those to visit.
func (p *planner) addReaders(v *variable) {
	for _, c := range v.constraints {
		if c != v.by && c.direction != none {
			p.todo = append(p.todo, c)
		}
	}
}

func (p *planner) propagate(c *constraint, mark int) {
	p.todo = append(p.todo[:0], c)
	for len(p.todo) > 0 {
		d := p.pop()
		out := d.output()
		if out.mark == mark {
			panic("a cycle of constraints")
		}
		d.recalculate()
		p.addReaders(out)
	}
}

// Satisfies a constraint if it can, and gives the one it took the place of.
func (p *planner) satisfy(c *constraint, mark int) *constraint {
	c.choose(mark)
	if c.direction == none {
		if c.strength == required {
			panic("a required constraint fails")
		}
		return nil
	}
	if c.a != nil {
		c.input().mark = mark
	}
	if c.kind == scaled {
		c.scale.mark, c.offset.mark = mark, mark
	}
	out := c.output()
	overridden := out.by
	if overridden != nil {
		overridden.direction = none
	}
	out.by = c
	p.propagate(c, mark)
	out.mark = mark
	return overridden
}

func (p *planner) incrementalAdd(c *constraint) {
	p.mark++
	mark := p.mark
	for c != nil {
		c = p.satisfy(c, mark)
	}
}

func (p *planner) constrain(made constraint) *constraint {
	p.made = append(p.made, made)
	c := &p.made[len(p.made)-1]
	for _, v := range [...]*variable{c.b, c.a, c.scale, c.offset} {
		if v != nil {
			v.constraints = append(v.constraints, c)
		}
	}
	p.incrementalAdd(c)
	return c
}

// Takes a stay or an edit away, and satisfies what it held back, the
// strongest first.
func (p *planner) remove(c *constraint) {
	out := c.b
	at := len(out.constraints) - 1
	for out.constraints[at] != c {
		at--
	}
	out.constraints = slices.Delete(out.constraints, at, at+1)
	if c.direction == none {
		return
	}
	var unsatisfied []*constraint
	out.by = nil
	out.walk = weakest
	out.stay = true
	p.todo = p.todo[:0]
	for v := out; ; v = p.pop().output() {
		for _, d := range v.constraints {
			if d.direction == none {
				unsatisfied = append(unsatisfied, d)
			} else if d != v.by {
				d.recalculate()
				p.todo = append(p.todo, d)
			}
		}
		if len(p.todo) == 0 {
			break
		}
	}
	for s := required; s < weakest; s++ {
		for _, d := range unsatisfied {
			if d.strength == s {
				p.incrementalAdd(d)
			}
		}
	}
}

// The constraints to run, in order, when an edited variable changes.
func (p *planner) plan(edit *constraint) []*constraint {
	var plan []*constraint
	p.mark++
	mark := p.mark
	p.todo = p.todo[:0]
	if edit.direction != none {
		p.todo = append(p.todo, edit)
	}
	for len(p.todo) > 0 {
		c := p.pop()
		out := c.output()
		if out.mark != mark && c.inputsKnown(mark) {
			plan = append(plan, c)
			out.mark = mark
			p.addReaders(out)
		}
	}
	return plan
}

func run(plan []*constraint) {
	for _, c := range plan {
		c.execute()
	}
}

func variables(n int) []variable {
	v := make([]variable, n)
	for i := range v {
		v[i].walk = weakest
		v[i].stay = true
	}
	return v
}

func mix(check, n int) int { return (check*31 + n) % mod }

// A chain of equal variables: the last one follows the first.
func chain(p *planner, n int) int {
	check := 0
	v := variables(n + 1)
	for i := range n {
		p.constrain(constraint{a: &v[i], b: &v[i+1], kind: equal, strength: required})
	}
	p.constrain(constraint{b: &v[n], kind: stay, strength: strongDefault})
	first := p.constrain(constraint{b: &v[0], kind: edit, strength: preferred})
	plan := p.plan(first)
	for i := range 100 {
		v[0].value = i
		run(plan)
		check = mix(check, v[n].value)
	}
	p.remove(first)
	return mix(check, len(plan))
}

func change(p *planner, v *variable, value int) int {
	c := p.constrain(constraint{b: v, kind: edit, strength: preferred})
	plan := p.plan(c)
	for range 10 {
		v.value = value
		run(plan)
	}
	p.remove(c)
	return len(plan)
}

// Pairs of variables tied by one scale and one offset, changed from every
// side.
func projection(p *planner, n int) int {
	check := 0
	v := variables(2*n + 2)
	scale, offset := &v[2*n], &v[2*n+1]
	scale.value = 10
	offset.value = 1000
	for i := range n {
		from, to := &v[2*i], &v[2*i+1]
		from.value, to.value = i, i
		p.constrain(constraint{b: from, kind: stay, strength: normal})
		p.constrain(constraint{a: from, b: to, scale: scale, offset: offset, kind: scaled, strength: required})
	}
	for _, c := range []struct {
		v     *variable
		value int
	}{{&v[2*n-2], 17}, {&v[2*n-1], 1050}, {scale, 5}, {offset, 2000}} {
		check = mix(check, change(p, c.v, c.value))
		for i := range v[:2*n] {
			check = mix(check, v[i].value)
		}
	}
	return check
}

func main() {
	size := 100
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	check := 0
	for r := range rounds {
		one, two := chain(newPlanner(size+2), size), projection(newPlanner(2*size+4), size)
		if r == 0 {
			fmt.Println(one, two)
		}
		check = mix(mix(check, one), two)
	}
	fmt.Println(check)
}

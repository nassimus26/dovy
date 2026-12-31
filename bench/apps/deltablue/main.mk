// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// DeltaBlue in Mk: main.dovy says what it is. Variables and constraints live
// in two lists and know each other by their number.

import std.math

const Rounds = 20
const Mod = 1000000007
const None = -1

// From the strongest to the weakest.
const Required = 0
const Preferred = 2
const StrongDefault = 3
const Normal = 4
const Weakest = 6

enum Kind {
    Stay
    Edit
    Equal
    Scale
}

enum Direction {
    None
    Forward
    Backward
}

struct Variable {
    value: int
    by: int
    mark: int
    walk: int
    stay: bool
    readers: List[int]
}

// `b` is what the constraint sets when it points forward: the one variable
// of a stay or an edit, the second of the others.
struct Constraint {
    a: int
    b: int
    scale: int
    offset: int
    kind: Kind
    direction: Direction
    strength: int
}

Constraint.Output(&self): int { return if self.direction == .Backward { self.a } else { self.b } }

Constraint.Input(&self): int { return if self.direction == .Backward { self.b } else { self.a } }

struct Planner {
    v: List[Variable]
    c: List[Constraint]
    todo: List[int]
    mark: int
}

Planner.New(a: &Arena, n: int): OutOfMemory!Planner from a {
    v := try List[Variable].WithCapacity(a, n)
    c := try List[Constraint].WithCapacity(a, n)
    return Planner(v, c, todo: List[int].New(a), mark: 0)
}

Planner.AddVariable(mut self, a: &Arena into self, value: int): OutOfMemory!int {
    try self.v.Push(Variable(value, by: None, mark: 0, walk: Weakest, stay: true, readers: List[int].New(a)))
    return self.v.Len() - 1
}

Planner.Execute(mut self, at: int) {
    c := &self.c[at]
    if c.kind == .Equal {
        self.v[c.Output()].value = self.v[c.Input()].value
    } else if c.kind == .Scale {
        scale := self.v[c.scale].value
        offset := self.v[c.offset].value
        if c.direction == .Forward {
            self.v[c.b].value = self.v[c.a].value * scale + offset
        } else {
            self.v[c.a].value = (self.v[c.b].value - offset) / scale
        }
    }
}

// Chooses which variable to set, if the constraint can be satisfied: one not
// yet marked, and held by something weaker.
Planner.Choose(&self, c: &Constraint): Direction {
    b := &self.v[c.b]
    if c.a != None {
        a := &self.v[c.a]
        if a.mark != self.mark && (b.mark == self.mark || a.walk > b.walk) {
            return if c.strength < a.walk { Direction.Backward } else { Direction.None }
        }
    }
    return if b.mark != self.mark && c.strength < b.walk { Direction.Forward } else { Direction.None }
}

Planner.Known(&self, at: int): bool {
    v := &self.v[at]
    return v.mark == self.mark || v.stay || v.by == None
}

Planner.InputsKnown(&self, c: &Constraint): bool {
    return c.a == None || (self.Known(c.Input()) && (c.kind != .Scale || (self.Known(c.scale) && self.Known(c.offset))))
}

Planner.Recalculate(mut self, at: int) {
    c := &self.c[at]
    var walk := c.strength
    var stay := c.kind != .Edit
    if c.a != None {
        input := &self.v[c.Input()]
        walk = math.Max(walk, input.walk)
        stay = input.stay && (c.kind != .Scale || (self.v[c.scale].stay && self.v[c.offset].stay))
    }
    out := mut self.v[c.Output()]
    out.walk = walk
    out.stay = stay
    if stay { self.Execute(at) }
}

// Adds the satisfied constraints that read a variable to those to visit.
Planner.AddReaders(mut self, at: int): OutOfMemory!void {
    v := &self.v[at]
    for c in v.readers {
        if c != v.by && self.c[c].direction != .None { try self.todo.Push(c) }
    }
}

Planner.Propagate(mut self, first: int): OutOfMemory!void {
    self.todo.Clear()
    try self.todo.Push(first)
    for c := self.todo.Pop() {
        out := self.c[c].Output()
        Assert(self.v[out].mark != self.mark)
        self.Recalculate(c)
        try self.AddReaders(out)
    }
}

// Satisfies a constraint if it can, and gives the one it took the place of,
// or None.
Planner.Satisfy(mut self, at: int): OutOfMemory!int {
    direction := self.Choose(&self.c[at])
    self.c[at].direction = direction
    c := &self.c[at]
    if direction == .None {
        Assert(c.strength != Required)
        return None
    }
    if c.a != None { self.v[c.Input()].mark = self.mark }
    if c.kind == .Scale {
        self.v[c.scale].mark = self.mark
        self.v[c.offset].mark = self.mark
    }
    out := c.Output()
    overridden := self.v[out].by
    if overridden != None { self.c[overridden].direction = .None }
    self.v[out].by = at
    try self.Propagate(at)
    self.v[out].mark = self.mark
    return overridden
}

Planner.IncrementalAdd(mut self, first: int): OutOfMemory!void {
    self.mark += 1
    var c := first
    for c != None { c = try self.Satisfy(c) }
}

Planner.Constrain(mut self, b: int, kind: Kind, strength: int, a: int, scale: int, offset: int): OutOfMemory!int {
    at := self.c.Len()
    try self.c.Push(Constraint(a, b, scale, offset, kind, direction: .None, strength))
    for v in [b, a, scale, offset] {
        if v != None { try self.v[v].readers.Push(at) }
    }
    try self.IncrementalAdd(at)
    return at
}

// Takes a stay or an edit away, and satisfies what it held back, the
// strongest first.
Planner.Remove(mut self, a: &Arena, c: int): OutOfMemory!void {
    out := self.c[c].b
    v := mut self.v[out]
    var at := v.readers.Len() - 1
    for v.readers[at] != c { at -= 1 }
    last := v.readers.Len() - 1
    for i in at..last { v.readers[i] = v.readers[i + 1] }
    v.readers.Truncate(last)
    if self.c[c].direction == .None { return }
    v.by = None
    v.walk = Weakest
    v.stay = true
    self.todo.Clear()
    var unsatisfied := List[int].New(a)
    var next := out
    for {
        by := self.v[next].by
        for i in 0..self.v[next].readers.Len() {
            d := self.v[next].readers[i]
            if self.c[d].direction == .None {
                try unsatisfied.Push(d)
            } else if d != by {
                self.Recalculate(d)
                try self.todo.Push(d)
            }
        }
        d := self.todo.Pop() else { break }
        next = self.c[d].Output()
    }
    for strength in Required..Weakest {
        for d in unsatisfied {
            if self.c[d].strength == strength { try self.IncrementalAdd(d) }
        }
    }
}

// The constraints to run, in order, when an edited variable changes.
Planner.Plan(mut self, a: &Arena, edit: int): OutOfMemory!List[int] from a {
    var plan := List[int].New(a)
    self.mark += 1
    self.todo.Clear()
    if self.c[edit].direction != .None { try self.todo.Push(edit) }
    for at := self.todo.Pop() {
        c := &self.c[at]
        out := c.Output()
        if self.v[out].mark != self.mark && self.InputsKnown(c) {
            try plan.Push(at)
            self.v[out].mark = self.mark
            try self.AddReaders(out)
        }
    }
    return plan
}

Planner.RunPlan(mut self, plan: &List[int]) {
    for c in plan { self.Execute(c) }
}

Planner.Change(mut self, a: &Arena, v: int, value: int): OutOfMemory!int {
    edit := try self.Constrain(v, Kind.Edit, Preferred, None, None, None)
    plan := try self.Plan(a, edit)
    for _ in 0..10 {
        self.v[v].value = value
        self.RunPlan(&plan)
    }
    try self.Remove(a, edit)
    return plan.Len()
}

Mix(check: int, n: int): int { return (check * 31 + n) % Mod }

// A chain of equal variables: the last one follows the first.
Chain(a: &Arena, n: int): OutOfMemory!int {
    var p := try Planner.New(a, n + 2)
    var check := 0
    for _ in 0..n + 1 { _ = try p.AddVariable(a, 0) }
    for i in 0..n { _ = try p.Constrain(i + 1, Kind.Equal, Required, i, None, None) }
    _ = try p.Constrain(n, Kind.Stay, StrongDefault, None, None, None)
    edit := try p.Constrain(0, Kind.Edit, Preferred, None, None, None)
    plan := try p.Plan(a, edit)
    for i in 0..100 {
        p.v[0].value = i
        p.RunPlan(&plan)
        check = Mix(check, p.v[n].value)
    }
    try p.Remove(a, edit)
    return Mix(check, plan.Len())
}

// Pairs of variables tied by one scale and one offset, changed from every
// side.
Projection(a: &Arena, n: int): OutOfMemory!int {
    var p := try Planner.New(a, 2 * n + 4)
    var check := 0
    for i in 0..n {
        _ = try p.AddVariable(a, i)
        _ = try p.AddVariable(a, i)
    }
    scale := try p.AddVariable(a, 10)
    offset := try p.AddVariable(a, 1000)
    for i in 0..n {
        _ = try p.Constrain(2 * i, Kind.Stay, Normal, None, None, None)
        _ = try p.Constrain(2 * i + 1, Kind.Scale, Required, 2 * i, scale, offset)
    }
    for c in [(v: 2 * n - 2, value: 17), (v: 2 * n - 1, value: 1050), (v: scale, value: 5), (v: offset, value: 2000)] {
        check = Mix(check, try p.Change(a, c.v, c.value))
        for i in 0..2 * n { check = Mix(check, p.v[i].value) }
    }
    return check
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 100 }
    var check := 0
    for r in 0..Rounds {
        var a := try Arena.New(sys.heap)
        defer a.Free()
        one := try Chain(&a, size)
        two := try Projection(&a, size)
        if r == 0 { try sys.Print("{one} {two}\n") }
        check = Mix(Mix(check, one), two)
    }
    try sys.Print("{check}\n")
}

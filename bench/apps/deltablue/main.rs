// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// DeltaBlue in Rust: main.dovy says what it is. Variables and constraints
// live in two vectors and know each other by their number.

const ROUNDS: usize = 20;
const MOD: i64 = 1000000007;
const NONE: u32 = u32::MAX;

// From the strongest to the weakest.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[allow(dead_code)]
enum Strength {
    Required,
    StrongPreferred,
    Preferred,
    StrongDefault,
    Normal,
    WeakDefault,
    Weakest,
}

#[derive(Clone, Copy, PartialEq)]
enum Direction {
    None,
    Forward,
    Backward,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Stay,
    Edit,
    Equal { a: u32 },
    Scale { a: u32, scale: u32, offset: u32 },
}

struct Variable {
    value: i64,
    by: u32,
    mark: u32,
    walk: Strength,
    stay: bool,
    constraints: Vec<u32>,
}

// `b` is what the constraint sets when it points forward: the one variable
// of a stay or an edit, the second of the others.
#[derive(Clone, Copy)]
struct Constraint {
    b: u32,
    kind: Kind,
    strength: Strength,
    direction: Direction,
}

impl Constraint {
    // What it reads if it points forward.
    fn a(&self) -> Option<u32> {
        match self.kind {
            Kind::Equal { a } | Kind::Scale { a, .. } => Some(a),
            _ => None,
        }
    }

    fn output(&self) -> u32 {
        if self.direction == Direction::Backward { self.a().unwrap_or(self.b) } else { self.b }
    }

    fn input(&self) -> Option<u32> {
        if self.direction == Direction::Backward { Some(self.b) } else { self.a() }
    }
}

#[derive(Default)]
struct Planner {
    v: Vec<Variable>,
    c: Vec<Constraint>,
    todo: Vec<u32>,
    mark: u32,
}

impl Planner {
    fn variable(&mut self, value: i64) -> u32 {
        self.v.push(Variable { value, by: NONE, mark: 0, walk: Strength::Weakest, stay: true, constraints: Vec::new() });
        self.v.len() as u32 - 1
    }

    fn execute(&mut self, c: u32) {
        let c = &self.c[c as usize];
        let v = &mut self.v;
        let b = c.b as usize;
        match (c.kind, c.direction) {
            (Kind::Equal { a }, Direction::Forward) => v[b].value = v[a as usize].value,
            (Kind::Equal { a }, _) => v[a as usize].value = v[b].value,
            (Kind::Scale { a, scale, offset }, Direction::Forward) => {
                v[b].value = v[a as usize].value * v[scale as usize].value + v[offset as usize].value;
            }
            (Kind::Scale { a, scale, offset }, _) => {
                v[a as usize].value = (v[b].value - v[offset as usize].value) / v[scale as usize].value;
            }
            _ => {}
        }
    }

    // Chooses which variable to set, if the constraint can be satisfied: one
    // not yet marked, and held by something weaker.
    fn choose(&mut self, c: u32, mark: u32) {
        let c = &mut self.c[c as usize];
        let b = &self.v[c.b as usize];
        let forward = if b.mark != mark && c.strength < b.walk { Direction::Forward } else { Direction::None };
        c.direction = match c.a() {
            Some(a) => {
                let a = &self.v[a as usize];
                if a.mark != mark && (b.mark == mark || a.walk > b.walk) {
                    if c.strength < a.walk { Direction::Backward } else { Direction::None }
                } else {
                    forward
                }
            }
            None => forward,
        };
    }

    fn known(&self, v: u32, mark: u32) -> bool {
        let v = &self.v[v as usize];
        v.mark == mark || v.stay || v.by == NONE
    }

    fn inputs_known(&self, c: &Constraint, mark: u32) -> bool {
        c.input().is_none_or(|v| self.known(v, mark))
            && match c.kind {
                Kind::Scale { scale, offset, .. } => self.known(scale, mark) && self.known(offset, mark),
                _ => true,
            }
    }

    fn recalculate(&mut self, at: u32) {
        let c = self.c[at as usize];
        let (walk, stay) = match c.input() {
            None => (c.strength, c.kind != Kind::Edit),
            Some(input) => {
                let v = &self.v[input as usize];
                let held = match c.kind {
                    Kind::Scale { scale, offset, .. } => self.v[scale as usize].stay && self.v[offset as usize].stay,
                    _ => true,
                };
                (c.strength.max(v.walk), v.stay && held)
            }
        };
        let out = &mut self.v[c.output() as usize];
        out.walk = walk;
        out.stay = stay;
        if stay {
            self.execute(at);
        }
    }

    // Adds the satisfied constraints that read a variable to those to visit.
    fn add_readers(&mut self, v: u32) {
        let v = &self.v[v as usize];
        let c = &self.c;
        self.todo.extend(v.constraints.iter().filter(|&&i| i != v.by && c[i as usize].direction != Direction::None));
    }

    fn propagate(&mut self, c: u32, mark: u32) {
        self.todo.clear();
        self.todo.push(c);
        while let Some(d) = self.todo.pop() {
            let out = self.c[d as usize].output();
            assert!(self.v[out as usize].mark != mark, "a cycle of constraints");
            self.recalculate(d);
            self.add_readers(out);
        }
    }

    // Satisfies a constraint if it can, and gives the one it took the place
    // of, or NONE.
    fn satisfy(&mut self, at: u32, mark: u32) -> u32 {
        self.choose(at, mark);
        let c = self.c[at as usize];
        if c.direction == Direction::None {
            assert!(c.strength != Strength::Required, "a required constraint fails");
            return NONE;
        }
        if let Some(input) = c.input() {
            self.v[input as usize].mark = mark;
        }
        if let Kind::Scale { scale, offset, .. } = c.kind {
            self.v[scale as usize].mark = mark;
            self.v[offset as usize].mark = mark;
        }
        let out = c.output() as usize;
        let overridden = std::mem::replace(&mut self.v[out].by, at);
        if overridden != NONE {
            self.c[overridden as usize].direction = Direction::None;
        }
        self.propagate(at, mark);
        self.v[out].mark = mark;
        overridden
    }

    fn incremental_add(&mut self, mut c: u32) {
        self.mark += 1;
        let mark = self.mark;
        while c != NONE {
            c = self.satisfy(c, mark);
        }
    }

    fn constrain(&mut self, b: u32, kind: Kind, strength: Strength) -> u32 {
        let c = self.c.len() as u32;
        self.c.push(Constraint { b, kind, strength, direction: Direction::None });
        self.v[b as usize].constraints.push(c);
        match kind {
            Kind::Equal { a } => self.v[a as usize].constraints.push(c),
            Kind::Scale { a, scale, offset } => {
                for v in [a, scale, offset] {
                    self.v[v as usize].constraints.push(c);
                }
            }
            _ => {}
        }
        self.incremental_add(c);
        c
    }

    // Takes a stay or an edit away, and satisfies what it held back, the
    // strongest first.
    fn remove(&mut self, c: u32) {
        let Constraint { b: out, direction, .. } = self.c[c as usize];
        let v = &mut self.v[out as usize];
        if let Some(at) = v.constraints.iter().rposition(|&d| d == c) {
            v.constraints.remove(at);
        }
        if direction == Direction::None {
            return;
        }
        v.by = NONE;
        v.walk = Strength::Weakest;
        v.stay = true;
        self.todo.clear();
        let mut unsatisfied = Vec::new();
        let mut at = out as usize;
        loop {
            for i in 0..self.v[at].constraints.len() {
                let d = self.v[at].constraints[i];
                if self.c[d as usize].direction == Direction::None {
                    unsatisfied.push(d);
                } else if d != self.v[at].by {
                    self.recalculate(d);
                    self.todo.push(d);
                }
            }
            let Some(d) = self.todo.pop() else { break };
            at = self.c[d as usize].output() as usize;
        }
        unsatisfied.sort_by_key(|&d| self.c[d as usize].strength);
        for d in unsatisfied {
            self.incremental_add(d);
        }
    }

    // The constraints to run, in order, when an edited variable changes.
    fn plan(&mut self, edit: u32) -> Vec<u32> {
        let mut plan = Vec::new();
        self.mark += 1;
        let mark = self.mark;
        self.todo.clear();
        if self.c[edit as usize].direction != Direction::None {
            self.todo.push(edit);
        }
        while let Some(at) = self.todo.pop() {
            let c = &self.c[at as usize];
            let out = c.output();
            if self.v[out as usize].mark != mark && self.inputs_known(c, mark) {
                plan.push(at);
                self.v[out as usize].mark = mark;
                self.add_readers(out);
            }
        }
        plan
    }

    fn run(&mut self, plan: &[u32]) {
        for &c in plan {
            self.execute(c);
        }
    }

    fn change(&mut self, v: u32, value: i64) -> i64 {
        let edit = self.constrain(v, Kind::Edit, Strength::Preferred);
        let plan = self.plan(edit);
        for _ in 0..10 {
            self.v[v as usize].value = value;
            self.run(&plan);
        }
        self.remove(edit);
        plan.len() as i64
    }
}

fn mix(check: i64, n: i64) -> i64 {
    (check * 31 + n) % MOD
}

// A chain of equal variables: the last one follows the first.
fn chain(n: u32) -> i64 {
    let mut p = Planner::default();
    let mut check = 0;
    for _ in 0..=n {
        p.variable(0);
    }
    for i in 0..n {
        p.constrain(i + 1, Kind::Equal { a: i }, Strength::Required);
    }
    p.constrain(n, Kind::Stay, Strength::StrongDefault);
    let edit = p.constrain(0, Kind::Edit, Strength::Preferred);
    let plan = p.plan(edit);
    for i in 0..100 {
        p.v[0].value = i;
        p.run(&plan);
        check = mix(check, p.v[n as usize].value);
    }
    p.remove(edit);
    mix(check, plan.len() as i64)
}

// Pairs of variables tied by one scale and one offset, changed from every
// side.
fn projection(n: u32) -> i64 {
    let mut p = Planner::default();
    let mut check = 0;
    for i in 0..n as i64 {
        p.variable(i);
        p.variable(i);
    }
    let scale = p.variable(10);
    let offset = p.variable(1000);
    for i in 0..n {
        p.constrain(2 * i, Kind::Stay, Strength::Normal);
        p.constrain(2 * i + 1, Kind::Scale { a: 2 * i, scale, offset }, Strength::Required);
    }
    for (v, value) in [(2 * n - 2, 17), (2 * n - 1, 1050), (scale, 5), (offset, 2000)] {
        check = mix(check, p.change(v, value));
        check = p.v[..2 * n as usize].iter().fold(check, |check, v| mix(check, v.value));
    }
    check
}

fn main() {
    let size = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(100);
    let mut check = 0;
    for r in 0..ROUNDS {
        let (one, two) = (chain(size), projection(size));
        if r == 0 {
            println!("{one} {two}");
        }
        check = mix(mix(check, one), two);
    }
    println!("{check}");
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// DeltaBlue in JavaScript: main.dovy says what it is. The four kinds of
// constraint are classes, and variables and constraints hold references to
// each other.

"use strict";

const ROUNDS = 20, MOD = 1000000007;
// From the strongest to the weakest.
const REQUIRED = 0, PREFERRED = 2, STRONG_DEFAULT = 3, NORMAL = 4, WEAKEST = 6;
const NONE = 0, FORWARD = 1, BACKWARD = 2;

class Variable {
  by = null;
  constraints = [];
  mark = 0;
  walk = WEAKEST;
  stay = true;
  constructor(value) { this.value = value; }
  known(mark) { return this.mark === mark || this.stay || this.by === null; }
}

class Unary {
  direction = NONE;
  constructor(out, strength, edit) {
    this.out = out;
    this.strength = strength;
    this.edit = edit;
  }
  output() { return this.out; }
  execute() {}
  choose(mark) { this.direction = this.out.mark !== mark && this.strength < this.out.walk ? FORWARD : NONE; }
  markInputs(mark) {}
  inputsKnown(mark) { return true; }
  recalculate() {
    this.out.walk = this.strength;
    this.out.stay = !this.edit;
  }
  attach() { this.out.constraints.push(this); }
}

class Equal {
  direction = NONE;
  constructor(a, b, strength) {
    this.a = a;
    this.b = b;
    this.strength = strength;
  }
  output() { return this.direction === BACKWARD ? this.a : this.b; }
  input() { return this.direction === BACKWARD ? this.b : this.a; }
  execute() { this.output().value = this.input().value; }
  // Chooses which variable to set, if the constraint can be satisfied: one
  // not yet marked, and held by something weaker.
  choose(mark) {
    const { a, b, strength } = this;
    if (a.mark !== mark && (b.mark === mark || a.walk > b.walk)) {
      this.direction = strength < a.walk ? BACKWARD : NONE;
    } else {
      this.direction = b.mark !== mark && strength < b.walk ? FORWARD : NONE;
    }
  }
  markInputs(mark) { this.input().mark = mark; }
  inputsKnown(mark) { return this.input().known(mark); }
  fixed() { return true; }
  recalculate() {
    const from = this.input(), to = this.output();
    to.walk = this.strength > from.walk ? this.strength : from.walk;
    to.stay = from.stay && this.fixed();
    if (to.stay) this.execute();
  }
  attach() {
    this.b.constraints.push(this);
    this.a.constraints.push(this);
  }
}

class Scale extends Equal {
  constructor(a, scale, offset, b, strength) {
    super(a, b, strength);
    this.scale = scale;
    this.offset = offset;
  }
  execute() {
    const { a, b, scale, offset } = this;
    if (this.direction === FORWARD) b.value = a.value * scale.value + offset.value;
    else a.value = Math.trunc((b.value - offset.value) / scale.value);
  }
  markInputs(mark) {
    super.markInputs(mark);
    this.scale.mark = this.offset.mark = mark;
  }
  inputsKnown(mark) { return super.inputsKnown(mark) && this.scale.known(mark) && this.offset.known(mark); }
  fixed() { return this.scale.stay && this.offset.stay; }
  attach() {
    super.attach();
    this.scale.constraints.push(this);
    this.offset.constraints.push(this);
  }
}

class Planner {
  mark = 0;
  todo = [];

  // Adds the satisfied constraints that read a variable to those to visit.
  addReaders(v) {
    for (const c of v.constraints) if (c !== v.by && c.direction !== NONE) this.todo.push(c);
  }

  propagate(first) {
    const todo = this.todo;
    for (let c = first; c !== undefined; c = todo.pop()) {
      const to = c.output();
      if (to.mark === this.mark) throw new Error("a cycle of constraints");
      c.recalculate();
      this.addReaders(to);
    }
  }

  // Satisfies a constraint if it can, and gives the one it took the place of.
  satisfy(c) {
    c.choose(this.mark);
    if (c.direction === NONE) {
      if (c.strength === REQUIRED) throw new Error("a required constraint fails");
      return null;
    }
    c.markInputs(this.mark);
    const to = c.output(), overridden = to.by;
    if (overridden !== null) overridden.direction = NONE;
    to.by = c;
    this.propagate(c);
    to.mark = this.mark;
    return overridden;
  }

  incrementalAdd(c) {
    this.mark++;
    while (c !== null) c = this.satisfy(c);
  }

  constrain(c) {
    c.attach();
    this.incrementalAdd(c);
    return c;
  }

  // Takes a stay or an edit away, and satisfies what it held back, the
  // strongest first.
  remove(c) {
    const to = c.out, todo = this.todo, unsatisfied = [];
    to.constraints.splice(to.constraints.lastIndexOf(c), 1);
    if (c.direction === NONE) return;
    to.by = null;
    to.walk = WEAKEST;
    to.stay = true;
    for (let v = to; ;) {
      for (const d of v.constraints) {
        if (d.direction === NONE) {
          unsatisfied.push(d);
        } else if (d !== v.by) {
          d.recalculate();
          todo.push(d);
        }
      }
      if (todo.length === 0) break;
      v = todo.pop().output();
    }
    unsatisfied.sort((x, y) => x.strength - y.strength);
    for (const d of unsatisfied) this.incrementalAdd(d);
  }

  // The constraints to run, in order, when an edited variable changes.
  plan(edit) {
    const plan = [], todo = this.todo, mark = ++this.mark;
    if (edit.direction !== NONE) todo.push(edit);
    while (todo.length > 0) {
      const c = todo.pop(), to = c.output();
      if (to.mark !== mark && c.inputsKnown(mark)) {
        plan.push(c);
        to.mark = mark;
        this.addReaders(to);
      }
    }
    return plan;
  }

  change(v, value) {
    const edit = this.constrain(new Unary(v, PREFERRED, true));
    const plan = this.plan(edit);
    for (let i = 0; i < 10; i++) {
      v.value = value;
      run(plan);
    }
    this.remove(edit);
    return plan.length;
  }
}

function run(plan) {
  for (let i = 0; i < plan.length; i++) plan[i].execute();
}

const mix = (check, n) => (check * 31 + n) % MOD;

// A chain of equal variables: the last one follows the first.
function chain(n) {
  const p = new Planner();
  let check = 0;
  const v = Array.from({ length: n + 1 }, () => new Variable(0));
  for (let i = 0; i < n; i++) p.constrain(new Equal(v[i], v[i + 1], REQUIRED));
  p.constrain(new Unary(v[n], STRONG_DEFAULT, false));
  const edit = p.constrain(new Unary(v[0], PREFERRED, true));
  const plan = p.plan(edit);
  for (let i = 0; i < 100; i++) {
    v[0].value = i;
    run(plan);
    check = mix(check, v[n].value);
  }
  p.remove(edit);
  return mix(check, plan.length);
}

// Pairs of variables tied by one scale and one offset, changed from every
// side.
function projection(n) {
  const p = new Planner();
  let check = 0;
  const v = Array.from({ length: 2 * n }, (_, i) => new Variable(i >> 1));
  const scale = new Variable(10), offset = new Variable(1000);
  for (let i = 0; i < n; i++) {
    p.constrain(new Unary(v[2 * i], NORMAL, false));
    p.constrain(new Scale(v[2 * i], scale, offset, v[2 * i + 1], REQUIRED));
  }
  for (const [target, value] of [[v[2 * n - 2], 17], [v[2 * n - 1], 1050], [scale, 5], [offset, 2000]]) {
    check = mix(check, p.change(target, value));
    for (const x of v) check = mix(check, x.value);
  }
  return check;
}

const size = Number(process.argv[2] ?? 100);
let check = 0;
for (let r = 0; r < ROUNDS; r++) {
  const one = chain(size), two = projection(size);
  if (r === 0) console.log(`${one} ${two}`);
  check = mix(mix(check, one), two);
}
console.log(String(check));

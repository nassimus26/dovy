# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""DeltaBlue in Python: main.dovy says what it is. The four kinds of
constraint are classes, and variables and constraints hold references to each
other."""

import sys

ROUNDS, MOD = 20, 1000000007
# From the strongest to the weakest.
REQUIRED, PREFERRED, STRONG_DEFAULT, NORMAL, WEAKEST = 0, 2, 3, 4, 6


class Variable:
    __slots__ = ("value", "by", "constraints", "mark", "walk", "stay")

    def __init__(self, value):
        self.value = value
        self.by = None
        self.constraints = []
        self.mark = 0
        self.walk = WEAKEST
        self.stay = True

    def known(self, mark):
        return self.mark == mark or self.stay or self.by is None


class Unary:
    """A stay or an edit. `out` is what a satisfied constraint sets."""

    __slots__ = ("target", "strength", "edit", "out")

    def __init__(self, target, strength, edit):
        self.target = target
        self.strength = strength
        self.edit = edit
        self.out = None

    def execute(self):
        pass

    def choose(self, mark):
        v = self.target
        self.out = v if v.mark != mark and self.strength < v.walk else None

    def mark_inputs(self, mark):
        pass

    def inputs_known(self, mark):
        return True

    def recalculate(self):
        self.out.walk = self.strength
        self.out.stay = not self.edit

    def attach(self):
        self.target.constraints.append(self)


class Equal:
    """`source` and `out` say which way a satisfied constraint points."""

    __slots__ = ("a", "b", "strength", "source", "out")

    def __init__(self, a, b, strength):
        self.a = a
        self.b = b
        self.strength = strength
        self.source = self.out = None

    def execute(self):
        self.out.value = self.source.value

    def choose(self, mark):
        """Chooses which variable to set, if the constraint can be satisfied:
        one not yet marked, and held by something weaker."""
        a, b = self.a, self.b
        if a.mark != mark and (b.mark == mark or a.walk > b.walk):
            self.source, self.out = b, a if self.strength < a.walk else None
        else:
            self.source, self.out = a, b if b.mark != mark and self.strength < b.walk else None

    def mark_inputs(self, mark):
        self.source.mark = mark

    def inputs_known(self, mark):
        return self.source.known(mark)

    def recalculate(self):
        source, out, strength = self.source, self.out, self.strength
        out.walk = strength if strength > source.walk else source.walk
        out.stay = source.stay
        if out.stay:
            out.value = source.value

    def attach(self):
        self.b.constraints.append(self)
        self.a.constraints.append(self)


class Scale(Equal):
    __slots__ = ("scale", "offset")

    def __init__(self, a, scale, offset, b, strength):
        super().__init__(a, b, strength)
        self.scale = scale
        self.offset = offset

    def execute(self):
        if self.out is self.b:
            self.b.value = self.a.value * self.scale.value + self.offset.value
        else:
            self.a.value = int((self.b.value - self.offset.value) / self.scale.value)

    def mark_inputs(self, mark):
        self.source.mark = self.scale.mark = self.offset.mark = mark

    def inputs_known(self, mark):
        return self.source.known(mark) and self.scale.known(mark) and self.offset.known(mark)

    def recalculate(self):
        source, out = self.source, self.out
        out.walk = max(self.strength, source.walk)
        out.stay = source.stay and self.scale.stay and self.offset.stay
        if out.stay:
            self.execute()

    def attach(self):
        super().attach()
        self.scale.constraints.append(self)
        self.offset.constraints.append(self)


def readers(v):
    """The satisfied constraints that read a variable."""
    by = v.by
    return [c for c in v.constraints if c is not by and c.out is not None]


class Planner:
    def __init__(self):
        self.mark = 0

    def propagate(self, first, mark):
        todo = [first]
        while todo:
            c = todo.pop()
            out = c.out
            if out.mark == mark:
                raise RuntimeError("a cycle of constraints")
            c.recalculate()
            todo += readers(out)

    def satisfy(self, c, mark):
        """Satisfies a constraint if it can, and gives the one it took the
        place of."""
        c.choose(mark)
        out = c.out
        if out is None:
            if c.strength == REQUIRED:
                raise RuntimeError("a required constraint fails")
            return None
        c.mark_inputs(mark)
        overridden = out.by
        if overridden is not None:
            overridden.out = None
        out.by = c
        self.propagate(c, mark)
        out.mark = mark
        return overridden

    def incremental_add(self, c):
        self.mark += 1
        while c is not None:
            c = self.satisfy(c, self.mark)

    def constrain(self, c):
        c.attach()
        self.incremental_add(c)
        return c

    def remove(self, c):
        """Takes a stay or an edit away, and satisfies what it held back, the
        strongest first."""
        v = c.target
        last = len(v.constraints) - 1
        while v.constraints[last] is not c:
            last -= 1
        del v.constraints[last]
        if c.out is None:
            return
        v.by = None
        v.walk = WEAKEST
        v.stay = True
        unsatisfied, todo = [], []
        while True:
            by = v.by
            for d in v.constraints:
                if d.out is None:
                    unsatisfied.append(d)
                elif d is not by:
                    d.recalculate()
                    todo.append(d)
            if not todo:
                break
            v = todo.pop().out
        unsatisfied.sort(key=lambda d: d.strength)
        for d in unsatisfied:
            self.incremental_add(d)

    def plan(self, edit):
        """The constraints to run, in order, when an edited variable
        changes."""
        self.mark += 1
        mark = self.mark
        plan = []
        todo = [edit] if edit.out is not None else []
        while todo:
            c = todo.pop()
            out = c.out
            if out.mark != mark and c.inputs_known(mark):
                plan.append(c)
                out.mark = mark
                todo += readers(out)
        return plan

    def change(self, v, value):
        edit = self.constrain(Unary(v, PREFERRED, True))
        plan = self.plan(edit)
        for _ in range(10):
            v.value = value
            run(plan)
        self.remove(edit)
        return len(plan)


def run(plan):
    for c in plan:
        c.execute()


def mix(check, n):
    return (check * 31 + n) % MOD


def chain(n):
    """A chain of equal variables: the last one follows the first."""
    p = Planner()
    check = 0
    v = [Variable(0) for _ in range(n + 1)]
    for a, b in zip(v, v[1:]):
        p.constrain(Equal(a, b, REQUIRED))
    p.constrain(Unary(v[n], STRONG_DEFAULT, False))
    edit = p.constrain(Unary(v[0], PREFERRED, True))
    plan = p.plan(edit)
    for i in range(100):
        v[0].value = i
        run(plan)
        check = mix(check, v[n].value)
    p.remove(edit)
    return mix(check, len(plan))


def projection(n):
    """Pairs of variables tied by one scale and one offset, changed from every
    side."""
    p = Planner()
    check = 0
    v = [Variable(i // 2) for i in range(2 * n)]
    scale, offset = Variable(10), Variable(1000)
    for i in range(0, 2 * n, 2):
        p.constrain(Unary(v[i], NORMAL, False))
        p.constrain(Scale(v[i], scale, offset, v[i + 1], REQUIRED))
    for target, value in (v[-2], 17), (v[-1], 1050), (scale, 5), (offset, 2000):
        check = mix(check, p.change(target, value))
        for x in v:
            check = mix(check, x.value)
    return check


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 100
    check = 0
    for r in range(ROUNDS):
        one, two = chain(size), projection(size)
        if r == 0:
            print(one, two)
        check = mix(mix(check, one), two)
    print(check)


main()

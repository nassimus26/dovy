// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// DeltaBlue in Java: main.dovy says what it is. The four kinds of constraint
// are classes, and variables and constraints hold references to each other.

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

final class Main {
    static final int ROUNDS = 20;
    static final long MOD = 1000000007;

    // From the strongest to the weakest.
    static final int REQUIRED = 0, PREFERRED = 2, STRONG_DEFAULT = 3, NORMAL = 4, WEAKEST = 6;

    static final class Variable {
        long value;
        Constraint by;
        final ArrayList<Constraint> constraints = new ArrayList<>(4);
        int mark;
        int walk = WEAKEST;
        boolean stay = true;

        Variable(long value) { this.value = value; }

        boolean known(int mark) { return this.mark == mark || stay || by == null; }
    }

    abstract static sealed class Constraint {
        final int strength;

        Constraint(int strength) { this.strength = strength; }

        abstract boolean satisfied();
        abstract void release();
        abstract Variable output();
        abstract void execute();
        /** Chooses which variable to set, if the constraint can be satisfied:
         *  one not yet marked, and held by something weaker. */
        abstract void choose(int mark);
        abstract void markInputs(int mark);
        abstract boolean inputsKnown(int mark);
        abstract void recalculate();
        abstract void attach();
    }

    static final class Unary extends Constraint {
        final Variable out;
        final boolean edit;
        boolean satisfied;

        Unary(Variable out, int strength, boolean edit) {
            super(strength);
            this.out = out;
            this.edit = edit;
        }

        boolean satisfied() { return satisfied; }
        void release() { satisfied = false; }
        Variable output() { return out; }
        void execute() {}
        void choose(int mark) { satisfied = out.mark != mark && strength < out.walk; }
        void markInputs(int mark) {}
        boolean inputsKnown(int mark) { return true; }
        void recalculate() {
            out.walk = strength;
            out.stay = !edit;
        }
        void attach() { out.constraints.add(this); }
    }

    enum Direction { NONE, FORWARD, BACKWARD }

    static sealed class Equal extends Constraint {
        final Variable a, b;
        Direction direction = Direction.NONE;

        Equal(Variable a, Variable b, int strength) {
            super(strength);
            this.a = a;
            this.b = b;
        }

        final boolean satisfied() { return direction != Direction.NONE; }
        final void release() { direction = Direction.NONE; }
        final Variable output() { return direction == Direction.BACKWARD ? a : b; }
        final Variable input() { return direction == Direction.BACKWARD ? b : a; }
        void execute() { output().value = input().value; }
        final void choose(int mark) {
            if (a.mark != mark && (b.mark == mark || a.walk > b.walk)) {
                direction = strength < a.walk ? Direction.BACKWARD : Direction.NONE;
            } else {
                direction = b.mark != mark && strength < b.walk ? Direction.FORWARD : Direction.NONE;
            }
        }
        void markInputs(int mark) { input().mark = mark; }
        boolean inputsKnown(int mark) { return input().known(mark); }
        boolean fixed() { return true; }
        final void recalculate() {
            Variable in = input(), out = output();
            out.walk = Math.max(strength, in.walk);
            out.stay = in.stay && fixed();
            if (out.stay) execute();
        }
        void attach() {
            b.constraints.add(this);
            a.constraints.add(this);
        }
    }

    static final class Scale extends Equal {
        final Variable scale, offset;

        Scale(Variable a, Variable scale, Variable offset, Variable b, int strength) {
            super(a, b, strength);
            this.scale = scale;
            this.offset = offset;
        }

        @Override void execute() {
            if (direction == Direction.FORWARD) b.value = a.value * scale.value + offset.value;
            else a.value = (b.value - offset.value) / scale.value;
        }
        @Override void markInputs(int mark) {
            super.markInputs(mark);
            scale.mark = mark;
            offset.mark = mark;
        }
        @Override boolean inputsKnown(int mark) {
            return super.inputsKnown(mark) && scale.known(mark) && offset.known(mark);
        }
        @Override boolean fixed() { return scale.stay && offset.stay; }
        @Override void attach() {
            super.attach();
            scale.constraints.add(this);
            offset.constraints.add(this);
        }
    }

    static final class Planner {
        int mark = 0;
        final ArrayDeque<Constraint> todo = new ArrayDeque<>();

        // Adds the satisfied constraints that read a variable to those to
        // visit.
        void addReaders(Variable v) {
            var list = v.constraints;
            for (int i = 0, n = list.size(); i < n; i++) {
                Constraint c = list.get(i);
                if (c != v.by && c.satisfied()) todo.addLast(c);
            }
        }

        void propagate(Constraint c, int mark) {
            todo.clear();
            for (Constraint d = c; d != null; d = todo.pollLast()) {
                Variable out = d.output();
                if (out.mark == mark) throw new IllegalStateException("a cycle of constraints");
                d.recalculate();
                addReaders(out);
            }
        }

        // Satisfies a constraint if it can, and gives the one it took the
        // place of.
        Constraint satisfy(Constraint c, int mark) {
            c.choose(mark);
            if (!c.satisfied()) {
                if (c.strength == REQUIRED) throw new IllegalStateException("a required constraint fails");
                return null;
            }
            c.markInputs(mark);
            Variable out = c.output();
            Constraint overridden = out.by;
            if (overridden != null) overridden.release();
            out.by = c;
            propagate(c, mark);
            out.mark = mark;
            return overridden;
        }

        void incrementalAdd(Constraint c) {
            mark++;
            while (c != null) c = satisfy(c, mark);
        }

        void constrain(Constraint c) {
            c.attach();
            incrementalAdd(c);
        }

        // Takes a stay or an edit away, and satisfies what it held back, the
        // strongest first.
        void remove(Unary c) {
            Variable out = c.out;
            out.constraints.remove(out.constraints.lastIndexOf(c));
            if (!c.satisfied) return;
            var unsatisfied = new ArrayList<Constraint>();
            out.by = null;
            out.walk = WEAKEST;
            out.stay = true;
            todo.clear();
            for (Variable v = out;;) {
                for (Constraint d : v.constraints) {
                    if (!d.satisfied()) {
                        unsatisfied.add(d);
                    } else if (d != v.by) {
                        d.recalculate();
                        todo.addLast(d);
                    }
                }
                Constraint next = todo.pollLast();
                if (next == null) break;
                v = next.output();
            }
            unsatisfied.sort(Comparator.comparingInt(d -> d.strength));
            for (Constraint d : unsatisfied) incrementalAdd(d);
        }

        // The constraints to run, in order, when an edited variable changes.
        Constraint[] plan(Unary edit) {
            var plan = new ArrayList<Constraint>();
            mark++;
            todo.clear();
            if (edit.satisfied) todo.addLast(edit);
            for (Constraint c; (c = todo.pollLast()) != null;) {
                Variable out = c.output();
                if (out.mark != mark && c.inputsKnown(mark)) {
                    plan.add(c);
                    out.mark = mark;
                    addReaders(out);
                }
            }
            return plan.toArray(Constraint[]::new);
        }

        int change(Variable v, long value) {
            var edit = new Unary(v, PREFERRED, true);
            constrain(edit);
            var plan = plan(edit);
            for (int i = 0; i < 10; i++) {
                v.value = value;
                run(plan);
            }
            remove(edit);
            return plan.length;
        }
    }

    static void run(Constraint[] plan) {
        for (Constraint c : plan) c.execute();
    }

    static long mix(long check, long n) { return (check * 31 + n) % MOD; }

    // A chain of equal variables: the last one follows the first.
    static long chain(int n) {
        var p = new Planner();
        long check = 0;
        var v = new Variable[n + 1];
        for (int i = 0; i <= n; i++) v[i] = new Variable(0);
        for (int i = 0; i < n; i++) p.constrain(new Equal(v[i], v[i + 1], REQUIRED));
        p.constrain(new Unary(v[n], STRONG_DEFAULT, false));
        var edit = new Unary(v[0], PREFERRED, true);
        p.constrain(edit);
        var plan = p.plan(edit);
        for (int i = 0; i < 100; i++) {
            v[0].value = i;
            run(plan);
            check = mix(check, v[n].value);
        }
        p.remove(edit);
        return mix(check, plan.length);
    }

    record Change(Variable v, long value) {}

    // Pairs of variables tied by one scale and one offset, changed from
    // every side.
    static long projection(int n) {
        var p = new Planner();
        long check = 0;
        var v = new Variable[2 * n];
        for (int i = 0; i < 2 * n; i++) v[i] = new Variable(i / 2);
        var scale = new Variable(10);
        var offset = new Variable(1000);
        for (int i = 0; i < n; i++) {
            p.constrain(new Unary(v[2 * i], NORMAL, false));
            p.constrain(new Scale(v[2 * i], scale, offset, v[2 * i + 1], REQUIRED));
        }
        for (var c : List.of(new Change(v[2 * n - 2], 17), new Change(v[2 * n - 1], 1050), new Change(scale, 5), new Change(offset, 2000))) {
            check = mix(check, p.change(c.v, c.value));
            for (var x : v) check = mix(check, x.value);
        }
        return check;
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 100;
        long check = 0;
        for (int r = 0; r < ROUNDS; r++) {
            long one = chain(size), two = projection(size);
            if (r == 0) System.out.println(one + " " + two);
            check = mix(mix(check, one), two);
        }
        System.out.println(check);
    }
}

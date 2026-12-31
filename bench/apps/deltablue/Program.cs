// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// DeltaBlue in C#: main.dovy says what it is. The four kinds of constraint
// are classes, and variables and constraints hold references to each other.

#nullable enable

using System;
using System.Collections.Generic;
using System.Linq;

const int Rounds = 20;

int size = args.Length > 0 ? int.Parse(args[0]) : 100;
long check = 0;
for (int r = 0; r < Rounds; r++)
{
    long one = Problems.Chain(size), two = Problems.Projection(size);
    if (r == 0) Console.WriteLine($"{one} {two}");
    check = Problems.Mix(Problems.Mix(check, one), two);
}
Console.WriteLine(check);

// From the strongest to the weakest.
enum Strength { Required, StrongPreferred, Preferred, StrongDefault, Normal, WeakDefault, Weakest }

enum Direction : byte { None, Forward, Backward }

sealed class Variable(long value)
{
    public long Value = value;
    public Constraint? By;
    public readonly List<Constraint> Constraints = new(4);
    public int Mark;
    public Strength Walk = Strength.Weakest;
    public bool Stay = true;

    public bool Known(int mark) => Mark == mark || Stay || By == null;
}

abstract class Constraint(Strength strength)
{
    public readonly Strength Strength = strength;
    public Direction Direction;

    public bool Satisfied => Direction != Direction.None;
    public abstract Variable Output { get; }
    public abstract void Execute();

    /// Chooses which variable to set, if the constraint can be satisfied: one
    /// not yet marked, and held by something weaker.
    public abstract void Choose(int mark);
    public abstract void MarkInputs(int mark);
    public abstract bool InputsKnown(int mark);
    public abstract void Recalculate();
    public abstract void Attach();
}

sealed class Unary(Variable target, Strength strength, bool edit) : Constraint(strength)
{
    public override Variable Output => target;
    public override void Execute() { }
    public override void Choose(int mark) =>
        Direction = target.Mark != mark && Strength < target.Walk ? Direction.Forward : Direction.None;
    public override void MarkInputs(int mark) { }
    public override bool InputsKnown(int mark) => true;
    public override void Recalculate()
    {
        target.Walk = Strength;
        target.Stay = !edit;
    }
    public override void Attach() => target.Constraints.Add(this);
}

class Equal(Variable a, Variable b, Strength strength) : Constraint(strength)
{
    protected readonly Variable A = a, B = b;

    public sealed override Variable Output => Direction == Direction.Backward ? A : B;
    protected Variable Input => Direction == Direction.Backward ? B : A;
    protected virtual bool Fixed => true;
    public override void Execute() => Output.Value = Input.Value;
    public sealed override void Choose(int mark)
    {
        if (A.Mark != mark && (B.Mark == mark || A.Walk > B.Walk))
            Direction = Strength < A.Walk ? Direction.Backward : Direction.None;
        else
            Direction = B.Mark != mark && Strength < B.Walk ? Direction.Forward : Direction.None;
    }
    public override void MarkInputs(int mark) => Input.Mark = mark;
    public override bool InputsKnown(int mark) => Input.Known(mark);
    public sealed override void Recalculate()
    {
        Variable from = Input, to = Output;
        to.Walk = Strength > from.Walk ? Strength : from.Walk;
        to.Stay = from.Stay && Fixed;
        if (to.Stay) Execute();
    }
    public override void Attach()
    {
        B.Constraints.Add(this);
        A.Constraints.Add(this);
    }
}

sealed class Scale(Variable a, Variable scale, Variable offset, Variable b, Strength strength) : Equal(a, b, strength)
{
    public override void Execute()
    {
        if (Direction == Direction.Forward) B.Value = A.Value * scale.Value + offset.Value;
        else A.Value = (B.Value - offset.Value) / scale.Value;
    }
    public override void MarkInputs(int mark)
    {
        base.MarkInputs(mark);
        scale.Mark = offset.Mark = mark;
    }
    public override bool InputsKnown(int mark) => base.InputsKnown(mark) && scale.Known(mark) && offset.Known(mark);
    protected override bool Fixed => scale.Stay && offset.Stay;
    public override void Attach()
    {
        base.Attach();
        scale.Constraints.Add(this);
        offset.Constraints.Add(this);
    }
}

sealed class Planner
{
    int mark;
    readonly Stack<Constraint> todo = new();

    // Adds the satisfied constraints that read a variable to those to visit.
    void AddReaders(Variable v)
    {
        foreach (var c in v.Constraints)
            if (c != v.By && c.Satisfied) todo.Push(c);
    }

    void Propagate(Constraint first)
    {
        todo.Clear();
        todo.Push(first);
        while (todo.TryPop(out var c))
        {
            var to = c.Output;
            if (to.Mark == mark) throw new InvalidOperationException("a cycle of constraints");
            c.Recalculate();
            AddReaders(to);
        }
    }

    // Satisfies a constraint if it can, and gives the one it took the place
    // of.
    Constraint? Satisfy(Constraint c)
    {
        c.Choose(mark);
        if (!c.Satisfied)
            return c.Strength == Strength.Required ? throw new InvalidOperationException("a required constraint fails") : null;
        c.MarkInputs(mark);
        var to = c.Output;
        var overridden = to.By;
        if (overridden != null) overridden.Direction = Direction.None;
        to.By = c;
        Propagate(c);
        to.Mark = mark;
        return overridden;
    }

    void IncrementalAdd(Constraint? c)
    {
        mark++;
        while (c != null) c = Satisfy(c);
    }

    public T Constrain<T>(T c) where T : Constraint
    {
        c.Attach();
        IncrementalAdd(c);
        return c;
    }

    // Takes a stay or an edit away, and satisfies what it held back, the
    // strongest first.
    public void Remove(Unary c)
    {
        var to = c.Output;
        to.Constraints.RemoveAt(to.Constraints.LastIndexOf(c));
        if (!c.Satisfied) return;
        var unsatisfied = new List<Constraint>();
        to.By = null;
        to.Walk = Strength.Weakest;
        to.Stay = true;
        todo.Clear();
        for (var v = to; ;)
        {
            foreach (var d in v.Constraints)
            {
                if (!d.Satisfied) unsatisfied.Add(d);
                else if (d != v.By)
                {
                    d.Recalculate();
                    todo.Push(d);
                }
            }
            if (!todo.TryPop(out var next)) break;
            v = next.Output;
        }
        foreach (var d in unsatisfied.OrderBy(d => d.Strength)) IncrementalAdd(d);
    }

    // The constraints to run, in order, when an edited variable changes.
    public Constraint[] Plan(Unary edit)
    {
        var plan = new List<Constraint>();
        mark++;
        todo.Clear();
        if (edit.Satisfied) todo.Push(edit);
        while (todo.TryPop(out var c))
        {
            var to = c.Output;
            if (to.Mark != mark && c.InputsKnown(mark))
            {
                plan.Add(c);
                to.Mark = mark;
                AddReaders(to);
            }
        }
        return plan.ToArray();
    }

    public static void Run(Constraint[] plan)
    {
        foreach (var c in plan) c.Execute();
    }

    public int Change(Variable v, long value)
    {
        var edit = Constrain(new Unary(v, Strength.Preferred, true));
        var plan = Plan(edit);
        for (int i = 0; i < 10; i++)
        {
            v.Value = value;
            Run(plan);
        }
        Remove(edit);
        return plan.Length;
    }
}

static class Problems
{
    public static long Mix(long check, long n) => (check * 31 + n) % 1000000007;

    // A chain of equal variables: the last one follows the first.
    public static long Chain(int n)
    {
        var p = new Planner();
        long check = 0;
        var v = new Variable[n + 1];
        for (int i = 0; i <= n; i++) v[i] = new Variable(0);
        for (int i = 0; i < n; i++) p.Constrain(new Equal(v[i], v[i + 1], Strength.Required));
        p.Constrain(new Unary(v[n], Strength.StrongDefault, false));
        var edit = p.Constrain(new Unary(v[0], Strength.Preferred, true));
        var plan = p.Plan(edit);
        for (int i = 0; i < 100; i++)
        {
            v[0].Value = i;
            Planner.Run(plan);
            check = Mix(check, v[n].Value);
        }
        p.Remove(edit);
        return Mix(check, plan.Length);
    }

    // Pairs of variables tied by one scale and one offset, changed from
    // every side.
    public static long Projection(int n)
    {
        var p = new Planner();
        long check = 0;
        var v = new Variable[2 * n];
        for (int i = 0; i < 2 * n; i++) v[i] = new Variable(i / 2);
        Variable scale = new(10), offset = new(1000);
        for (int i = 0; i < n; i++)
        {
            p.Constrain(new Unary(v[2 * i], Strength.Normal, false));
            p.Constrain(new Scale(v[2 * i], scale, offset, v[2 * i + 1], Strength.Required));
        }
        foreach (var (target, value) in new[] { (v[2 * n - 2], 17), (v[2 * n - 1], 1050), (scale, 5), (offset, 2000) })
        {
            check = Mix(check, p.Change(target, value));
            foreach (var x in v) check = Mix(check, x.Value);
        }
        return check;
    }
}

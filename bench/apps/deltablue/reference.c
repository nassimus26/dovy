// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// DeltaBlue in C: main.dovy says what it is. The four kinds of constraint
// are one structure, told apart by `kind`. Constraints are kept together,
// in an array as long as the problem needs.

#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

// From the strongest to the weakest.
enum { REQUIRED, STRONG_PREFERRED, PREFERRED, STRONG_DEFAULT, NORMAL, WEAK_DEFAULT, WEAKEST };
enum { ROUNDS = 20, MOD = 1000000007 };

typedef struct Constraint Constraint;
typedef struct { Constraint **p; int n, cap; } List;

typedef struct {
    long value;
    Constraint *by;
    List constraints;
    int mark, walk;
    bool stay;
} Variable;

typedef enum { STAY, EDIT, EQUAL, SCALE } Kind;
typedef enum { NONE, FORWARD, BACKWARD } Direction;

// `b` is what the constraint sets when it points forward: the one variable
// of a stay or an edit, the second of the others.
struct Constraint {
    Variable *a, *b, *scale, *offset;
    Kind kind;
    int strength;
    Direction direction;
};

static void *need(void *p) {
    if (!p) exit(1);
    return p;
}

static void add(List *l, Constraint *c) {
    if (l->n == l->cap) {
        l->cap = l->cap ? l->cap * 2 : 2;
        l->p = need(realloc(l->p, l->cap * sizeof(*l->p)));
    }
    l->p[l->n++] = c;
}

static void take_out(List *l, Constraint *c) {
    int i = l->n - 1;
    while (i >= 0 && l->p[i] != c) i--;
    if (i < 0) return;
    l->n--;
    for (; i < l->n; i++) l->p[i] = l->p[i + 1];
}

static Variable *output(const Constraint *c) { return c->direction == BACKWARD ? c->a : c->b; }
static Variable *input(const Constraint *c) { return c->direction == BACKWARD ? c->b : c->a; }

static void execute(Constraint *c) {
    switch (c->kind) {
    case STAY: case EDIT: break;
    case EQUAL: output(c)->value = input(c)->value; break;
    case SCALE:
        if (c->direction == FORWARD) c->b->value = c->a->value * c->scale->value + c->offset->value;
        else c->a->value = (c->b->value - c->offset->value) / c->scale->value;
    }
}

// Chooses which variable to set, if the constraint can be satisfied: one
// not yet marked, and held by something weaker.
static void choose(Constraint *c, int mark) {
    Variable *a = c->a, *b = c->b;
    bool to_b = b->mark != mark && c->strength < b->walk;
    if (!a) { c->direction = to_b ? FORWARD : NONE; return; }
    bool to_a = a->mark != mark && c->strength < a->walk;
    if (a->mark == mark) c->direction = to_b ? FORWARD : NONE;
    else if (b->mark == mark) c->direction = to_a ? BACKWARD : NONE;
    else if (a->walk > b->walk) c->direction = to_a ? BACKWARD : NONE;
    else c->direction = to_b ? FORWARD : NONE;
}

static bool known(const Variable *v, int mark) { return v->mark == mark || v->stay || !v->by; }

static bool inputs_known(const Constraint *c, int mark) {
    return !c->a || (known(input(c), mark) && (c->kind != SCALE || (known(c->scale, mark) && known(c->offset, mark))));
}

static void recalculate(Constraint *c) {
    Variable *out = output(c);
    if (!c->a) {
        out->walk = c->strength;
        out->stay = c->kind != EDIT;
    } else {
        Variable *in = input(c);
        out->walk = c->strength > in->walk ? c->strength : in->walk;
        out->stay = in->stay && (c->kind != SCALE || (c->scale->stay && c->offset->stay));
    }
    if (out->stay) execute(c);
}

typedef struct { int mark; List todo; Constraint *made; int count; } Planner;

// The satisfied constraints that read a variable.
static void add_readers(const Variable *v, List *to) {
    for (int i = 0; i < v->constraints.n; i++) {
        Constraint *c = v->constraints.p[i];
        if (c != v->by && c->direction != NONE) add(to, c);
    }
}

static void propagate(Planner *p, Constraint *c, int mark) {
    p->todo.n = 0;
    add(&p->todo, c);
    while (p->todo.n > 0) {
        Constraint *d = p->todo.p[--p->todo.n];
        Variable *out = output(d);
        if (out->mark == mark) {
            fprintf(stderr, "a cycle of constraints\n");
            exit(1);
        }
        recalculate(d);
        add_readers(out, &p->todo);
    }
}

// Satisfies a constraint if it can, and gives the one it took the place of.
static Constraint *satisfy(Planner *p, Constraint *c, int mark) {
    choose(c, mark);
    if (c->direction == NONE) {
        if (c->strength == REQUIRED) { fprintf(stderr, "a required constraint fails\n"); exit(1); }
        return NULL;
    }
    if (c->a) input(c)->mark = mark;
    if (c->kind == SCALE) c->scale->mark = c->offset->mark = mark;
    Variable *out = output(c);
    Constraint *overridden = out->by;
    if (overridden) overridden->direction = NONE;
    out->by = c;
    propagate(p, c, mark);
    out->mark = mark;
    return overridden;
}

static void incremental_add(Planner *p, Constraint *c) {
    int mark = ++p->mark;
    while (c) c = satisfy(p, c, mark);
}

static Constraint *constrain(Planner *p, Constraint c) {
    Constraint *n = &p->made[p->count++];
    *n = c;
    n->direction = NONE;
    add(&n->b->constraints, n);
    if (n->a) add(&n->a->constraints, n);
    if (n->kind == SCALE) { add(&n->scale->constraints, n); add(&n->offset->constraints, n); }
    incremental_add(p, n);
    return n;
}

// Takes a stay or an edit away, and satisfies what it held back, the
// strongest first.
static void remove_constraint(Planner *p, Constraint *c) {
    Variable *out = c->b;
    bool satisfied = c->direction != NONE;
    take_out(&out->constraints, c);
    if (satisfied) {
        List unsatisfied = {0};
        out->by = NULL;
        out->walk = WEAKEST;
        out->stay = true;
        p->todo.n = 0;
        // What is left to visit is the constraint that sets each variable,
        // and first, none.
        for (Variable *v = out;;) {
            for (int i = 0; i < v->constraints.n; i++) {
                Constraint *d = v->constraints.p[i];
                if (d->direction == NONE) add(&unsatisfied, d);
                else if (d != v->by) { recalculate(d); add(&p->todo, d); }
            }
            if (p->todo.n == 0) break;
            v = output(p->todo.p[--p->todo.n]);
        }
        for (int s = REQUIRED; s < WEAKEST; s++)
            for (int i = 0; i < unsatisfied.n; i++)
                if (unsatisfied.p[i]->strength == s) incremental_add(p, unsatisfied.p[i]);
        free(unsatisfied.p);
    }
}

// The constraints to run, in order, when an edited variable changes.
static List plan_from(Planner *p, Constraint *edit) {
    List plan = {0};
    int mark = ++p->mark;
    p->todo.n = 0;
    if (edit->direction != NONE) add(&p->todo, edit);
    while (p->todo.n > 0) {
        Constraint *c = p->todo.p[--p->todo.n];
        Variable *out = output(c);
        if (out->mark != mark && inputs_known(c, mark)) {
            add(&plan, c);
            out->mark = mark;
            add_readers(out, &p->todo);
        }
    }
    return plan;
}

static void run(List plan) {
    for (int i = 0; i < plan.n; i++) execute(plan.p[i]);
}

static Variable *variables(int n) {
    Variable *v = need(calloc(n, sizeof(Variable)));
    for (int i = 0; i < n; i++) v[i].walk = WEAKEST, v[i].stay = true;
    return v;
}

static void drop(Variable *v, int n) {
    for (int i = 0; i < n; i++) free(v[i].constraints.p);
    free(v);
}

static long mix(long check, long n) { return (check * 31 + n) % MOD; }

// A chain of equal variables: the last one follows the first.
static long chain(Planner *p, int n) {
    long check = 0;
    Variable *v = variables(n + 1);
    for (int i = 0; i < n; i++) constrain(p, (Constraint){.a = &v[i], .b = &v[i + 1], .kind = EQUAL, .strength = REQUIRED});
    constrain(p, (Constraint){.b = &v[n], .kind = STAY, .strength = STRONG_DEFAULT});
    Constraint *edit = constrain(p, (Constraint){.b = &v[0], .kind = EDIT, .strength = PREFERRED});
    List plan = plan_from(p, edit);
    for (int i = 0; i < 100; i++) {
        v[0].value = i;
        run(plan);
        check = mix(check, v[n].value);
    }
    check = mix(check, plan.n);
    free(plan.p);
    remove_constraint(p, edit);
    drop(v, n + 1);
    return check;
}

static long change(Planner *p, Variable *v, long value) {
    Constraint *edit = constrain(p, (Constraint){.b = v, .kind = EDIT, .strength = PREFERRED});
    List plan = plan_from(p, edit);
    for (int i = 0; i < 10; i++) {
        v->value = value;
        run(plan);
    }
    long steps = plan.n;
    free(plan.p);
    remove_constraint(p, edit);
    return steps;
}

// Pairs of variables tied by one scale and one offset, changed from every
// side.
static long projection(Planner *p, int n) {
    long check = 0;
    Variable *v = variables(2 * n + 2), *scale = &v[2 * n], *offset = &v[2 * n + 1];
    scale->value = 10;
    offset->value = 1000;
    for (int i = 0; i < n; i++) {
        v[2 * i].value = v[2 * i + 1].value = i;
        constrain(p, (Constraint){.b = &v[2 * i], .kind = STAY, .strength = NORMAL});
        constrain(p, (Constraint){.a = &v[2 * i], .b = &v[2 * i + 1], .scale = scale, .offset = offset, .kind = SCALE, .strength = REQUIRED});
    }
    struct { Variable *v; long value; } changes[4] = {{&v[2 * n - 2], 17}, {&v[2 * n - 1], 1050}, {scale, 5}, {offset, 2000}};
    for (int k = 0; k < 4; k++) {
        check = mix(check, change(p, changes[k].v, changes[k].value));
        for (int i = 0; i < 2 * n; i++) check = mix(check, v[i].value);
    }
    drop(v, 2 * n + 2);
    return check;
}

int main(int argc, char **argv) {
    int size = argc > 1 ? atoi(argv[1]) : 100;
    long check = 0;
    for (int r = 0; r < ROUNDS; r++) {
        // The larger problem needs two constraints a pair and four edits.
        Planner p = {.made = need(malloc((2 * size + 4) * sizeof(Constraint)))};
        long one = chain(&p, size);
        p.count = 0;
        long two = projection(&p, size);
        if (r == 0) printf("%ld %ld\n", one, two);
        check = mix(mix(check, one), two);
        free(p.todo.p);
        free(p.made);
    }
    printf("%ld\n", check);
}

<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// DeltaBlue in PHP: main.dovy says what it is. The four kinds of constraint
// are classes, and variables and constraints hold references to each other.

declare(strict_types=1);

const ROUNDS = 20, MOD = 1000000007;
// From the strongest to the weakest.
const REQUIRED = 0, PREFERRED = 2, STRONG_DEFAULT = 3, NORMAL = 4, WEAKEST = 6;

final class Variable {
    public ?Constraint $by = null;
    public array $constraints = [];
    public int $mark = 0, $walk = WEAKEST;
    public bool $stay = true;
    public function __construct(public int $value) {}

    public function known(int $mark): bool {
        return $this->mark === $mark || $this->stay || $this->by === null;
    }
}

abstract class Constraint {
    /** What it sets, or null while it is not satisfied. */
    public ?Variable $out = null;
    public function __construct(public readonly int $strength) {}

    abstract public function execute(): void;
    /** Chooses which variable to set, if the constraint can be satisfied: one
     *  not yet marked, and held by something weaker. */
    abstract public function choose(int $mark): void;
    abstract public function markInputs(int $mark): void;
    abstract public function inputsKnown(int $mark): bool;
    abstract public function recalculate(): void;
}

final class Unary extends Constraint {
    public function __construct(public readonly Variable $target, int $strength, private readonly bool $edit) {
        parent::__construct($strength);
        $target->constraints[] = $this;
    }
    public function execute(): void {}
    public function choose(int $mark): void {
        $v = $this->target;
        $this->out = $v->mark !== $mark && $this->strength < $v->walk ? $v : null;
    }
    public function markInputs(int $mark): void {}
    public function inputsKnown(int $mark): bool { return true; }
    public function recalculate(): void {
        $this->out->walk = $this->strength;
        $this->out->stay = !$this->edit;
    }
}

class Equal extends Constraint {
    protected ?Variable $in = null;
    public function __construct(protected readonly Variable $a, protected readonly Variable $b, int $strength) {
        parent::__construct($strength);
        $b->constraints[] = $this;
        $a->constraints[] = $this;
    }
    public function execute(): void { $this->out->value = $this->in->value; }
    public function choose(int $mark): void {
        $a = $this->a;
        $b = $this->b;
        if ($a->mark !== $mark && ($b->mark === $mark || $a->walk > $b->walk)) {
            $this->in = $b;
            $this->out = $this->strength < $a->walk ? $a : null;
        } else {
            $this->in = $a;
            $this->out = $b->mark !== $mark && $this->strength < $b->walk ? $b : null;
        }
    }
    public function markInputs(int $mark): void { $this->in->mark = $mark; }
    public function inputsKnown(int $mark): bool { return $this->in->known($mark); }
    public function recalculate(): void {
        $in = $this->in;
        $out = $this->out;
        $out->walk = $this->strength > $in->walk ? $this->strength : $in->walk;
        $out->stay = $in->stay;
        if ($out->stay) $out->value = $in->value;
    }
}

final class Scale extends Equal {
    public function __construct(Variable $a, private readonly Variable $scale, private readonly Variable $offset, Variable $b, int $strength) {
        parent::__construct($a, $b, $strength);
        $scale->constraints[] = $this;
        $offset->constraints[] = $this;
    }
    public function execute(): void {
        if ($this->out === $this->b) $this->b->value = $this->a->value * $this->scale->value + $this->offset->value;
        else $this->a->value = intdiv($this->b->value - $this->offset->value, $this->scale->value);
    }
    public function markInputs(int $mark): void {
        $this->in->mark = $mark;
        $this->scale->mark = $mark;
        $this->offset->mark = $mark;
    }
    public function inputsKnown(int $mark): bool {
        return $this->in->known($mark) && $this->scale->known($mark) && $this->offset->known($mark);
    }
    public function recalculate(): void {
        $in = $this->in;
        $out = $this->out;
        $out->walk = $this->strength > $in->walk ? $this->strength : $in->walk;
        $out->stay = $in->stay && $this->scale->stay && $this->offset->stay;
        if ($out->stay) $this->execute();
    }
}

final class Planner {
    private int $mark = 0;
    private array $todo = [];

    /** Adds the satisfied constraints that read a variable to those to visit. */
    private function addReaders(Variable $v): void {
        $by = $v->by;
        foreach ($v->constraints as $c) if ($c !== $by && $c->out !== null) $this->todo[] = $c;
    }

    private function propagate(Constraint $first): void {
        for ($c = $first; $c !== null; $c = array_pop($this->todo)) {
            $out = $c->out;
            if ($out->mark === $this->mark) throw new LogicException("a cycle of constraints");
            $c->recalculate();
            $this->addReaders($out);
        }
    }

    /** Satisfies a constraint if it can, and gives the one it took the place of. */
    private function satisfy(Constraint $c): ?Constraint {
        $c->choose($this->mark);
        $out = $c->out;
        if ($out === null) {
            if ($c->strength === REQUIRED) throw new LogicException("a required constraint fails");
            return null;
        }
        $c->markInputs($this->mark);
        $overridden = $out->by;
        if ($overridden !== null) $overridden->out = null;
        $out->by = $c;
        $this->propagate($c);
        $out->mark = $this->mark;
        return $overridden;
    }

    public function add(Constraint $c): void {
        $this->mark++;
        while ($c !== null) $c = $this->satisfy($c);
    }

    /** Takes a stay or an edit away, and satisfies what it held back, the
     *  strongest first. */
    public function remove(Unary $c): void {
        $v = $c->target;
        for ($at = count($v->constraints) - 1; $v->constraints[$at] !== $c;) $at--;
        array_splice($v->constraints, $at, 1);
        if ($c->out === null) return;
        $v->by = null;
        $v->walk = WEAKEST;
        $v->stay = true;
        $unsatisfied = [];
        while (true) {
            $by = $v->by;
            foreach ($v->constraints as $d) {
                if ($d->out === null) {
                    $unsatisfied[] = $d;
                } elseif ($d !== $by) {
                    $d->recalculate();
                    $this->todo[] = $d;
                }
            }
            if (!$this->todo) break;
            $v = array_pop($this->todo)->out;
        }
        usort($unsatisfied, static fn($x, $y) => $x->strength <=> $y->strength);
        foreach ($unsatisfied as $d) $this->add($d);
    }

    /** The constraints to run, in order, when an edited variable changes. */
    public function plan(Unary $edit): array {
        $plan = [];
        $mark = ++$this->mark;
        if ($edit->out !== null) $this->todo[] = $edit;
        while ($this->todo) {
            $c = array_pop($this->todo);
            $out = $c->out;
            if ($out->mark !== $mark && $c->inputsKnown($mark)) {
                $plan[] = $c;
                $out->mark = $mark;
                $this->addReaders($out);
            }
        }
        return $plan;
    }

    public function change(Variable $v, int $value): int {
        $edit = new Unary($v, PREFERRED, true);
        $this->add($edit);
        $plan = $this->plan($edit);
        for ($i = 0; $i < 10; $i++) {
            $v->value = $value;
            run($plan);
        }
        $this->remove($edit);
        return count($plan);
    }
}

function run(array $plan): void {
    foreach ($plan as $c) $c->execute();
}

function mix(int $check, int $n): int {
    return ($check * 31 + $n) % MOD;
}

/** A chain of equal variables: the last one follows the first. */
function chain(int $n): int {
    $p = new Planner();
    $check = 0;
    $v = [];
    for ($i = 0; $i <= $n; $i++) $v[] = new Variable(0);
    for ($i = 0; $i < $n; $i++) $p->add(new Equal($v[$i], $v[$i + 1], REQUIRED));
    $p->add(new Unary($v[$n], STRONG_DEFAULT, false));
    $edit = new Unary($v[0], PREFERRED, true);
    $p->add($edit);
    $plan = $p->plan($edit);
    for ($i = 0; $i < 100; $i++) {
        $v[0]->value = $i;
        run($plan);
        $check = mix($check, $v[$n]->value);
    }
    $p->remove($edit);
    return mix($check, count($plan));
}

/** Pairs of variables tied by one scale and one offset, changed from every
 *  side. */
function projection(int $n): int {
    $p = new Planner();
    $check = 0;
    $v = [];
    for ($i = 0; $i < 2 * $n; $i++) $v[] = new Variable($i >> 1);
    $scale = new Variable(10);
    $offset = new Variable(1000);
    for ($i = 0; $i < 2 * $n; $i += 2) {
        $p->add(new Unary($v[$i], NORMAL, false));
        $p->add(new Scale($v[$i], $scale, $offset, $v[$i + 1], REQUIRED));
    }
    foreach ([[$v[2 * $n - 2], 17], [$v[2 * $n - 1], 1050], [$scale, 5], [$offset, 2000]] as [$target, $value]) {
        $check = mix($check, $p->change($target, $value));
        foreach ($v as $x) $check = mix($check, $x->value);
    }
    return $check;
}

$size = (int)($argv[1] ?? 100);
$check = 0;
for ($r = 0; $r < ROUNDS; $r++) {
    $one = chain($size);
    $two = projection($size);
    if ($r === 0) echo "$one $two\n";
    $check = mix(mix($check, $one), $two);
}
echo "$check\n";

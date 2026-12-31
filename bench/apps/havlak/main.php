<?php
// Copyright 2011 Google Inc.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: Apache-2.0

// Havlak in PHP: main.dovy says what it is. Blocks and nodes are known by
// their number, and loops are objects.

declare(strict_types=1);

const MOD = 1000000007, NONE = -1;
const NON_HEADER = 0, REDUCIBLE = 1, SELF = 2, IRREDUCIBLE = 3;

final class Graph {
    public array $ins = [], $outs = [];

    public function connect(int $from, int $to): void {
        while (count($this->ins) <= max($from, $to)) {
            $this->ins[] = [];
            $this->outs[] = [];
        }
        $this->outs[$from][] = $to;
        $this->ins[$to][] = $from;
    }

    private function diamond(int $start): int {
        $this->connect($start, $start + 1);
        $this->connect($start, $start + 2);
        $this->connect($start + 1, $start + 3);
        $this->connect($start + 2, $start + 3);
        return $start + 3;
    }

    private function straight(int $start): int {
        $this->connect($start, $start + 1);
        return $start + 1;
    }

    /** A loop around two others, each around a diamond. */
    public function baseLoop(int $from): int {
        $header = $this->straight($from);
        $first = $this->diamond($header);
        $between = $this->straight($first);
        $second = $this->diamond($between);
        $footer = $this->straight($second);
        $this->connect($second, $between);
        $this->connect($first, $header);
        $this->connect($footer, $from);
        return $this->straight($footer);
    }

    public function enlarge(): void {
        $n = 2;
        for ($i = 0; $i < 10; $i++) {
            $this->connect(2, $n + 1);
            $n++;
            for ($j = 0; $j < 10; $j++) {
                $top = $n;
                $n = $this->straight($n);
                for ($k = 0; $k < 5; $k++) $n = $this->baseLoop($n);
                $bottom = $this->straight($n);
                $this->connect($n, $top);
                $n = $bottom;
            }
            $this->connect($n, 1);
        }
    }
}

/** A loop with the blocks and the loops in it. */
final class Loop {
    public array $children = [];
    public ?Loop $parent = null;
    public int $nesting = 0, $depth = 0;

    public function __construct(public readonly int $header, public readonly bool $reducible, public readonly array $blocks) {}

    public function setParent(Loop $parent): void {
        $this->parent = $parent;
        $parent->children[] = $this;
    }

    public function nest(int $depth): void {
        $this->depth = $depth;
        foreach ($this->children as $child) {
            $child->nest($depth + 1);
            $this->nesting = max($this->nesting, $child->nesting + 1);
        }
    }
}

/** The loops found. The first is the root of all. */
final class LoopGraph {
    public array $loops;

    public function __construct() { $this->loops = [new Loop(NONE, true, [])]; }

    public function nest(): void {
        $root = $this->loops[0];
        foreach ($this->loops as $l) if ($l->parent === null && $l !== $root) $l->setParent($root);
        $root->nest(0);
    }
}

/** What is known of the blocks, by their number in a depth-first search. */
final class Search {
    public array $number, $block, $last;

    public function __construct(private readonly array $outs) {
        $this->number = $this->block = $this->last = array_fill(0, count($outs), NONE);
    }

    public function visit(int $block, int $current): int {
        $this->block[$current] = $block;
        $this->number[$block] = $current;
        $last = $current;
        foreach ($this->outs[$block] as $target) {
            if ($this->number[$target] === NONE) $last = $this->visit($target, $last + 1);
        }
        $this->last[$current] = $last;
        return $last;
    }
}

/** The node that stands for all those of its loop. */
function find(array &$parent, int $at): int {
    $root = $at;
    while (($up = $parent[$root]) !== $root) $root = $up;
    while (($next = $parent[$at]) !== $root) {
        $parent[$at] = $root;
        $at = $next;
    }
    return $root;
}

function findLoops(Graph $graph, LoopGraph $found): void {
    $size = count($graph->ins);
    $search = new Search($graph->outs);
    $search->visit(0, 0);
    $number = $search->number;
    $block = $search->block;
    $last = $search->last;

    // An edge from a block below in the search's tree goes back, and the
    // others don't.
    $back = $others = array_fill(0, $size, []);
    foreach ($block as $w => $name) {
        if ($name === NONE) continue;
        foreach ($graph->ins[$name] as $from) {
            $v = $number[$from];
            if ($v === NONE) continue;
            if ($w <= $v && $v <= $last[$w]) $back[$w][] = $v;
            elseif (!in_array($v, $others[$w], true)) $others[$w][] = $v;
        }
    }

    // From the last block to the first, so that inner loops come before the
    // ones around them: goes up from the edges back to `w`, and collects the
    // body of its loop in `pool`.
    $parent = range(0, $size - 1);
    $loop = array_fill(0, $size, null);
    for ($w = $size - 1; $w >= 0; $w--) {
        if (!$back[$w]) continue;
        $kind = NON_HEADER;
        $pool = [];
        foreach ($back[$w] as $v) {
            if ($v !== $w) $pool[] = find($parent, $v);
            else $kind = SELF;
        }
        if ($pool) $kind = REDUCIBLE;
        $end = $last[$w];
        for ($at = 0; $at < count($pool); $at++) {
            foreach ($others[$pool[$at]] as $other) {
                $y = find($parent, $other);
                if ($y < $w || $y > $end) {
                    // Another way into the loop.
                    $kind = IRREDUCIBLE;
                    if (!in_array($y, $others[$w], true)) $others[$w][] = $y;
                } elseif ($y !== $w && !in_array($y, $pool, true)) {
                    $pool[] = $y;
                }
            }
        }
        $blocks = [$block[$w]];
        $inner = [];
        foreach ($pool as $node) {
            $parent[$node] = $w;
            if ($loop[$node] !== null) $inner[] = $loop[$node];
            else $blocks[] = $block[$node];
        }
        $made = new Loop($block[$w], $kind !== IRREDUCIBLE, $blocks);
        $found->loops[] = $made;
        $loop[$w] = $made;
        foreach ($inner as $child) $child->setParent($made);
    }
}

function mix(int $check, int $n): int {
    return ($check * 31 + $n) % MOD;
}

$size = (int)($argv[1] ?? 50);
$graph = new Graph();
$graph->baseLoop(0);
$graph->connect(0, 2);
$all = new LoopGraph();
for ($i = 0; $i < 30 * $size; $i++) findLoops($graph, $all);
$graph->enlarge();
findLoops($graph, $all);
$again = 0;
for ($i = 0; $i < $size; $i++) {
    $loops = new LoopGraph();
    findLoops($graph, $loops);
    $again += count($loops->loops);
}
$all->nest();
$check = 0;
foreach ($all->loops as $l) {
    $check = mix($check, $l->depth * 10 + $l->nesting);
    $check = mix($check, count($l->blocks) * 100 + count($l->children));
    $check = mix($check, $l->header * 2 + (int)$l->reducible);
}
echo count($all->loops), " ", count($graph->ins), " $again {$all->loops[0]->nesting} $check\n";

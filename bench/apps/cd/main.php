<?php
// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

// CD in PHP: main.dovy says what it is. Trees, vectors and motions are
// objects that hold references to each other.

declare(strict_types=1);

const AIRCRAFT = 500, FRAMES = 200;
const MAX_X = 1000.0, MAX_Y = 1000.0, MAX_Z = 10.0, RADIUS = 1.0, VOXEL = 2.0;

final class Vec3 {
    public function __construct(public readonly float $x, public readonly float $y, public readonly float $z) {}
    public function plus(Vec3 $o): Vec3 { return new Vec3($this->x + $o->x, $this->y + $o->y, $this->z + $o->z); }
    public function minus(Vec3 $o): Vec3 { return new Vec3($this->x - $o->x, $this->y - $o->y, $this->z - $o->z); }
    public function times(float $k): Vec3 { return new Vec3($this->x * $k, $this->y * $k, $this->z * $k); }
    public function dot(Vec3 $o): float { return $this->x * $o->x + $this->y * $o->y + $this->z * $o->z; }
}

final class Motion {
    public function __construct(public readonly int $sign, public readonly Vec3 $from, public readonly Vec3 $to) {}
}

final class Node {
    public mixed $value = null;
    public ?Node $left = null, $right = null;
    public bool $red = true;
    public function __construct(public readonly float $x, public readonly float $y, public ?Node $parent) {}
}

/** A red-black tree, whose keys are points. */
final class Tree {
    public ?Node $root = null;

    private function replace(Node $x, Node $y): void {
        $p = $x->parent;
        $y->parent = $p;
        if ($p === null) $this->root = $y;
        elseif ($p->left === $x) $p->left = $y;
        else $p->right = $y;
        $x->parent = $y;
    }

    private function rotateLeft(Node $x): void {
        $y = $x->right;
        $inner = $y->left;
        $x->right = $inner;
        if ($inner !== null) $inner->parent = $x;
        $this->replace($x, $y);
        $y->left = $x;
    }

    private function rotateRight(Node $x): void {
        $y = $x->left;
        $inner = $y->right;
        $x->left = $inner;
        if ($inner !== null) $inner->parent = $x;
        $this->replace($x, $y);
        $y->right = $x;
    }

    /** The node of a key. The value of a new one is null. */
    public function insert(float $x, float $y): Node {
        $parent = null;
        $before = false;
        $at = $this->root;
        while ($at !== null) {
            if ($x === $at->x && $y === $at->y) return $at;
            $parent = $at;
            $before = $x < $at->x || ($x === $at->x && $y < $at->y);
            $at = $before ? $at->left : $at->right;
        }
        $made = new Node($x, $y, $parent);
        if ($parent === null) $this->root = $made;
        elseif ($before) $parent->left = $made;
        else $parent->right = $made;
        $this->balance($made);
        return $made;
    }

    private function balance(Node $x): void {
        while ($x !== $this->root && $x->parent->red) {
            $p = $x->parent;
            $g = $p->parent;
            $onLeft = $p === $g->left;
            $uncle = $onLeft ? $g->right : $g->left;
            if ($uncle !== null && $uncle->red) {
                $p->red = false;
                $uncle->red = false;
                $g->red = true;
                $x = $g;
                continue;
            }
            if ($onLeft) {
                if ($x === $p->right) {
                    $x = $p;
                    $this->rotateLeft($x);
                }
            } elseif ($x === $p->left) {
                $x = $p;
                $this->rotateRight($x);
            }
            $x->parent->red = false;
            $g->red = true;
            if ($onLeft) $this->rotateRight($g);
            else $this->rotateLeft($g);
        }
        $this->root->red = false;
    }
}

/** Whether a motion is near a voxel, on both axes in the same moment. */
function inVoxel(float $x, float $y, Motion $m): bool {
    if ($x > MAX_X || $x < 0.0 || $y > MAX_Y || $y < 0.0) return false;
    $r = RADIUS / 2.0;
    $from = $m->from;
    $to = $m->to;
    $lowX = $lowY = -INF;
    $highX = $highY = INF;
    $start = $from->x;
    $speed = $to->x - $start;
    if ($speed === 0.0) {
        if ($x > $start + $r || $start - $r > $x + VOXEL) return false;
    } else {
        $lowX = ($x - $r - $start) / $speed;
        $highX = ($x + VOXEL + $r - $start) / $speed;
        if ($speed < 0.0) [$lowX, $highX] = [$highX, $lowX];
        if ($lowX > 1.0 || $highX < 0.0) return false;
    }
    $start = $from->y;
    $speed = $to->y - $start;
    if ($speed === 0.0) {
        if ($y > $start + $r || $start - $r > $y + VOXEL) return false;
    } else {
        $lowY = ($y - $r - $start) / $speed;
        $highY = ($y + VOXEL + $r - $start) / $speed;
        if ($speed < 0.0) [$lowY, $highY] = [$highY, $lowY];
        if ($lowY > 1.0 || $highY < 0.0) return false;
    }
    return $lowX <= $highY && $lowY <= $highX;
}

function voxelOf(float $x): float {
    $v = VOXEL * (int)($x / VOXEL);
    return $x < 0.0 ? $v - VOXEL : $v;
}

/** Goes from a voxel to those around it, as long as the motion is in them. */
function draw(Tree $voxels, Tree $seen, float $x, float $y, Motion $m): void {
    if (!inVoxel($x, $y, $m)) return;
    $mark = $seen->insert($x, $y);
    if ($mark->value !== null) return;
    $mark->value = true;
    $voxels->insert($x, $y)->value[] = $m;
    draw($voxels, $seen, $x - VOXEL, $y, $m);
    draw($voxels, $seen, $x + VOXEL, $y, $m);
    draw($voxels, $seen, $x, $y - VOXEL, $m);
    draw($voxels, $seen, $x, $y + VOXEL, $m);
    draw($voxels, $seen, $x - VOXEL, $y - VOXEL, $m);
    draw($voxels, $seen, $x - VOXEL, $y + VOXEL, $m);
    draw($voxels, $seen, $x + VOXEL, $y - VOXEL, $m);
    draw($voxels, $seen, $x + VOXEL, $y + VOXEL, $m);
}

/** Where two aircraft come within RADIUS of each other in a frame, or null. */
function meeting(Motion $a, Motion $b): ?Vec3 {
    $va = $a->to->minus($a->from);
    $vb = $b->to->minus($b->from);
    $apart = $a->from->minus($b->from);
    $speed = $va->minus($vb);
    $qa = $speed->dot($speed);
    if ($qa === 0.0) return sqrt($apart->dot($apart)) <= RADIUS ? $a->from->plus($b->from)->times(0.5) : null;
    $qb = 2.0 * $apart->dot($speed);
    $qc = $apart->dot($apart) - RADIUS * RADIUS;
    $d = $qb * $qb - 4.0 * $qa * $qc;
    if ($d < 0.0) return null;
    $v1 = (-$qb - sqrt($d)) / (2.0 * $qa);
    $v2 = (-$qb + sqrt($d)) / (2.0 * $qa);
    if ($v1 > 1.0 || $v2 < 0.0) return null;
    $v = $v1 <= 0.0 ? 0.0 : $v1;
    $w = $a->from->plus($va->times($v))->plus($b->from->plus($vb->times($v)))->times(0.5);
    return $w->x >= 0.0 && $w->x <= MAX_X && $w->y >= 0.0 && $w->y <= MAX_Y && $w->z >= 0.0 && $w->z <= MAX_Z ? $w : null;
}

final class Found {
    public int $count = 0, $check = 0;
    public float $sum = 0.0;

    /** The meetings of a voxel, after those of the voxels before it. */
    private function collide(?Node $node): void {
        if ($node === null) return;
        $this->collide($node->left);
        $here = $node->value;
        $n = count($here);
        for ($i = 0; $i < $n; $i++) {
            for ($j = $i + 1; $j < $n; $j++) {
                $a = $here[$i];
                $b = $here[$j];
                $w = meeting($a, $b);
                if ($w === null) continue;
                $this->count++;
                $this->check = (($this->check * 31 + $a->sign) * 31 + $b->sign) % 1000000007;
                $this->sum += $w->x + $w->y + $w->z;
            }
        }
        $this->collide($node->right);
    }

    public function simulate(): void {
        $state = new Tree();
        for ($frame = 0; $frame < FRAMES; $frame++) {
            $time = $frame / 10.0;
            $even = cos($time) * 2.0;
            $odd = sin($time) * 2.0;
            $motions = [];
            for ($i = 0; $i < AIRCRAFT; $i++) {
                $now = new Vec3($time, ($i % 2 === 0 ? $even : $odd) + ($i - $i % 2) * 3, 10.0);
                $node = $state->insert((float)$i, 0.0);
                $motions[] = new Motion($i, $node->value ?? $now, $now);
                $node->value = $now;
            }
            $voxels = new Tree();
            foreach ($motions as $m) draw($voxels, new Tree(), voxelOf($m->from->x), voxelOf($m->from->y), $m);
            $this->collide($voxels->root);
        }
    }
}

$size = (int)($argv[1] ?? 1);
$found = new Found();
for ($i = 0; $i < $size; $i++) $found->simulate();
echo "$found->count $found->check ", (int)($found->sum * 1000.0), "\n";

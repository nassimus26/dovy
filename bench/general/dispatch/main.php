<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in PHP, written as main.dovy is: an interface.

interface Shape { public function area(): float; }
final class Circle implements Shape { public function __construct(private float $r) {} public function area(): float { return 3.141592653589793 * $this->r * $this->r; } }
final class Square implements Shape { public function __construct(private float $side) {} public function area(): float { return $this->side * $this->side; } }
final class Rect implements Shape { public function __construct(private float $w, private float $h) {} public function area(): float { return $this->w * $this->h; } }

function total(array $shapes): float {
    $sum = 0.0;
    foreach ($shapes as $s) $sum += $s->area();
    return $sum;
}

ini_set('precision', '17');
$size = $argc > 1 ? (int)$argv[1] : 1000;
$x = 1;
$shapes = [];
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $d = ($x % 100) / 10.0;
    $k = $x % 3;
    $shapes[] = $k === 0 ? new Circle($d) : ($k === 1 ? new Square($d) : new Rect($d, $d / 2.0));
}
$sum = 0.0;
for ($k = 0; $k < 10; $k++) $sum += total($shapes);
echo $sum, "\n";

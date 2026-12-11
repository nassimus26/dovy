<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in PHP, written as main.dovy is, with two arrays of rows.

$n = $argc > 1 ? (int)$argv[1] : 20;
$grid = [];
$next = [];
for ($i = 0; $i < $n; $i++) {
    $row = [];
    $blank = [];
    for ($j = 0; $j < $n; $j++) {
        $row[] = (float)(($i * 31 + $j * 17) % 10);
        $blank[] = 0.0;
    }
    $grid[] = $row;
    $next[] = $blank;
}
for ($step = 0; $step < 20; $step++) {
    for ($i = 1; $i < $n - 1; $i++) {
        for ($j = 1; $j < $n - 1; $j++) {
            $next[$i][$j] = ($grid[$i - 1][$j] + $grid[$i + 1][$j] + $grid[$i][$j - 1] + $grid[$i][$j + 1] + $grid[$i][$j]) * 0.2;
        }
    }
    $t = $grid;
    $grid = $next;
    $next = $t;
}
$sum = 0.0;
foreach ($grid as $row) {
    foreach ($row as $v) {
        $sum += $v;
    }
}
echo $sum, "\n", $grid[intdiv($n, 2)][intdiv($n, 2)], "\n";

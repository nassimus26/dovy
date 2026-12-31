<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// y = a * x + y over an array of numbers, 200 times over, in PHP. It has no
// vectors; its floats have 64 bits.

function saxpy(float $a, array $x, array &$y): void {
    foreach ($x as $i => $v) $y[$i] += $a * $v;
}

$n = $argc > 1 ? (int)$argv[1] : 1000;
$x = $y = [];
for ($i = 0; $i < $n; $i++) {
    $x[] = ($i % 13) * 0.25;
    $y[] = (float)($i % 7);
}
for ($k = 0; $k < 200; $k++) saxpy($k % 2 === 0 ? 0.5 : -0.5, $x, $y);
echo (int)array_sum($y), "\n";

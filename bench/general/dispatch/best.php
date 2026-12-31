<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in PHP at its best: the shapes are three arrays, the kind and the
// two numbers, and the kinds are told apart where the areas are added.

const CIRCLE = 0;
const SQUARE = 1;

function total(array $kinds, array $as, array $bs): float {
    $sum = 0.0;
    foreach ($kinds as $i => $kind) {
        $a = $as[$i];
        if ($kind === CIRCLE) $sum += 3.141592653589793 * $a * $a;
        elseif ($kind === SQUARE) $sum += $a * $a;
        else $sum += $a * $bs[$i];
    }
    return $sum;
}

ini_set('precision', '17');
$size = $argc > 1 ? (int)$argv[1] : 1000;
$x = 1;
$kinds = $as = $bs = [];
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $d = ($x % 100) / 10.0;
    $kinds[] = $x % 3;
    $as[] = $d;
    $bs[] = $d / 2.0;
}
$sum = 0.0;
for ($k = 0; $k < 10; $k++) $sum += total($kinds, $as, $bs);
echo $sum, "\n";

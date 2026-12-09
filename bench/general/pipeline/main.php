<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in PHP, written as main.dovy is, with array_map, array_filter
// and array_reduce.

$size = $argc > 1 ? (int)$argv[1] : 1000;
$x = 1;
$xs = [];
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $xs[] = $x % 100000;
}
$result = 0;
for ($round = 1; $round <= 10; $round++) {
    $a = array_map(fn($v) => $v * $round + 1, $xs);
    $b = array_filter($a, fn($v) => $v % 2 === 0);
    $c = array_map(fn($v) => intdiv($v, 2), $b);
    $r = array_reduce($c, fn($acc, $v) => ($acc + $v) % 1000000007, 0);
    $result = ($result + $r) % 1000000007;
}
echo $result, "\n";

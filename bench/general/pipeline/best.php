<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in PHP at its best: the same steps in one loop, without the calls of
// array_map, array_filter and array_reduce.

function pass(array $xs, int $round): int {
    $r = 0;
    foreach ($xs as $x) {
        $v = $x * $round + 1;
        if ($v % 2 === 0) $r = ($r + intdiv($v, 2)) % 1000000007;
    }
    return $r;
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$x = 1;
$xs = [];
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $xs[] = $x % 100000;
}
$result = 0;
for ($round = 1; $round <= 10; $round++) {
    $result = ($result + pass($xs, $round)) % 1000000007;
}
echo $result, "\n";

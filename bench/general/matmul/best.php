<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in PHP at its best: a list for each row, and four turns of the middle
// loop at once.

function addRows(array &$c, array $x, int $k, array $b0, array $b1, array $b2, array $b3): void {
    $x0 = $x[$k]; $x1 = $x[$k + 1]; $x2 = $x[$k + 2]; $x3 = $x[$k + 3];
    foreach ($b0 as $j => $y) $c[$j] += $x0 * $y + $x1 * $b1[$j] + $x2 * $b2[$j] + $x3 * $b3[$j];
}

$n = $argc > 1 ? (int)$argv[1] : 20;
$a = $b = $c = [];
for ($i = 0; $i < $n; $i++) {
    for ($j = 0; $j < $n; $j++) {
        $a[$i][] = (float)(($i * $n + $j) % 7 + 1);
        $b[$i][] = (float)(($i * $n + $j) % 5 - 1);
    }
    $c[] = array_fill(0, $n, 0.0);
}
for ($i = 0; $i < $n; $i++) {
    for ($k = 0; $k + 4 <= $n; $k += 4) addRows($c[$i], $a[$i], $k, $b[$k], $b[$k + 1], $b[$k + 2], $b[$k + 3]);
    for (; $k < $n; $k++) {
        $x = $a[$i][$k];
        foreach ($b[$k] as $j => $y) $c[$i][$j] += $x * $y;
    }
}
$sum = 0.0;
$trace = 0.0;
foreach ($c as $row) {
    foreach ($row as $v) $sum += $v;
}
for ($i = 0; $i < $n; $i++) $trace += $c[$i][$i];
echo (int)$sum, " ", (int)$trace, "\n";

<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in PHP, written as main.dovy is (not the built-in levenshtein()).

function distance(string $a, string $b): int {
    if (strlen($a) <= strlen($b)) { $s = $a; $t = $b; } else { $s = $b; $t = $a; }
    $m = strlen($s); $n = strlen($t);
    $prev = range(0, $m);
    $curr = array_fill(0, $m + 1, 0);
    for ($i = 1; $i <= $n; $i++) {
        $curr[0] = $i;
        $c = $t[$i - 1];
        for ($j = 1; $j <= $m; $j++) {
            $cost = $s[$j - 1] === $c ? 0 : 1;
            $curr[$j] = min($prev[$j] + 1, $curr[$j - 1] + 1, $prev[$j - 1] + $cost);
        }
        $tmp = $prev; $prev = $curr; $curr = $tmp;
    }
    return $prev[$m];
}

$size = $argc > 1 ? intval($argv[1]) : 60;
$letters = ["a", "b", "c", "d"];
$words = [];
$x = 1;
for ($k = 0; $k < $size; $k++) {
    $x = $x * 48271 % 2147483647;
    $len = 8 + $x % 57;
    $w = "";
    for ($q = 0; $q < $len; $q++) {
        $x = $x * 48271 % 2147483647;
        $w .= $letters[$x % 4];
    }
    $words[] = $w;
}
$sum = 0; $pairs = 0;
$count = count($words);
for ($i = 0; $i < $count; $i++)
    for ($j = $i + 1; $j < $count; $j++) {
        $sum += distance($words[$i], $words[$j]);
        $pairs++;
    }
echo "$pairs $sum\n";

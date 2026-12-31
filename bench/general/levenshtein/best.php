<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in PHP at its best: the standard library's own function, which
// fills the same two rows in C.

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
        $sum += levenshtein($words[$i], $words[$j]);
        $pairs++;
    }
echo "$pairs $sum\n";

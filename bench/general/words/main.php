<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in PHP, written as main.dovy is, with a string and an array.

$size = $argc > 1 ? (int)$argv[1] : 1000;
$syllables = ["ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu"];
$text = "";
$x = 1;
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $parts = 1 + $x % 3;
    $y = $x;
    for ($k = 0; $k < $parts; $k++) {
        $text .= $syllables[$y % 12];
        $y = intdiv($y, 12);
    }
    $text .= " ";
}
$words = explode(" ", trim($text));
$counts = [];
foreach ($words as $w) {
    $counts[$w] = ($counts[$w] ?? 0) + 1;
}
$best = 0;
$once = 0;
foreach ($counts as $word => $n) {
    if ($n > $best) {
        $best = $n;
    }
    if ($n == 1) {
        $once += strlen($word);
    }
}
$upper = 0;
foreach ($words as $w) {
    if (str_starts_with(strtoupper($w), "KA")) {
        $upper++;
    }
}
echo count($words), " ", count($counts), " ", $best, " ", $once, " ", $upper, "\n";

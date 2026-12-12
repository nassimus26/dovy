<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// montecarlo in PHP, the loop of main.dovy.

$size = $argc > 1 ? (int)$argv[1] : 1000;
$x = 1;
$inside = 0;
$under = 0;
$distance = 0.0;
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $u = $x / 2147483647.0;
    $x = $x * 48271 % 2147483647;
    $v = $x / 2147483647.0;
    $d2 = $u * $u + $v * $v;
    if ($d2 < 1.0) {
        $inside++;
        $distance += sqrt($d2);
    }
    if ($v < $u * $u) {
        $under++;
    }
}
$pi = 4.0 * $inside / $size;
printf("%d %.17g %.17g %d\n", $inside, $pi, $distance, $under);

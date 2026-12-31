<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The sum of an array of whole numbers, 500 times over, in PHP: the standard
// library's array_sum.

$n = $argc > 1 ? (int)$argv[1] : 1000;
$xs = [];
for ($i = 0; $i < $n; $i++) $xs[] = $i % 1000 - 500;
$all = 0;
for ($k = 0; $k < 500; $k++) $all += array_sum($xs) + $k;
echo $all, "\n";

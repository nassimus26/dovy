<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in PHP, written as main.dovy is: an interpolated string, explode,
// a cast.

$size = $argc > 1 ? (int)$argv[1] : 1000;
$total = 0;
$bytes = 0;
for ($i = 0; $i < $size; $i++) {
    $n = $i * 7 % 1000;
    $line = "item-$i:$n";
    $bytes += strlen($line);
    $fields = explode(":", $line);
    $total += (int)$fields[1];
}
echo $total, " ", $bytes, "\n";

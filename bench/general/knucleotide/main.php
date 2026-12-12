<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in PHP, written as main.dovy is, with an array as the map.

function count_kmers(array $seq, int $k): array {
    $counts = [];
    $mask = (1 << (2 * $k)) - 1;
    $key = 0;
    $n = count($seq);
    for ($i = 0; $i < $n; $i++) {
        $key = (($key << 2) | $seq[$i]) & $mask;
        if ($i >= $k - 1) {
            $counts[$key] = ($counts[$key] ?? 0) + 1;
        }
    }
    return $counts;
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$seq = [];
$x = 1;
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $seq[] = intdiv($x, 8) % 4;
}
$target = [2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3];
foreach ([1, 2, 3, 4, 6, 12, 18] as $k) {
    $counts = count_kmers($seq, $k);
    $best = max($counts);
    $key = 0;
    for ($j = 0; $j < $k; $j++) {
        $key = ($key << 2) | $target[$j];
    }
    echo $k, " ", count($counts), " ", $best, " ", $counts[$key] ?? 0, "\n";
}

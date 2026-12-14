<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in PHP, written as main.dovy is: an array of edge arrays, and
// Dijkstra's shortest paths from four sources with SplMinHeap, stale
// entries skipped.

$n = $argc > 1 ? (int)$argv[1] : 1000;
$adj = [];
$x = 1;
for ($u = 0; $u < $n; $u++) {
    $edges = [];
    for ($k = 0; $k < 4; $k++) {
        $x = $x * 48271 % 2147483647;
        $edges[] = [$x % $n, 1 + intdiv($x, 7) % 100];
    }
    $adj[] = $edges;
}
$totalReached = 0;
for ($k = 0; $k < 4; $k++) {
    $source = intdiv($k * $n, 4);
    $dist = array_fill(0, $n, -1);
    $dist[$source] = 0;
    $heap = new SplMinHeap();
    $heap->insert([0, $source]);
    while (!$heap->isEmpty()) {
        [$d, $u] = $heap->extract();
        if ($d > $dist[$u]) continue;
        foreach ($adj[$u] as [$v, $w]) {
            $nd = $d + $w;
            if ($dist[$v] < 0 || $nd < $dist[$v]) {
                $dist[$v] = $nd;
                $heap->insert([$nd, $v]);
            }
        }
    }
    $reached = $total = $far = 0;
    foreach ($dist as $d) {
        if ($d >= 0) {
            $reached++;
            $total += $d;
            if ($d > $far) $far = $d;
        }
    }
    $totalReached += $reached;
    echo "$source $reached $total $far\n";
}
echo "$totalReached\n";

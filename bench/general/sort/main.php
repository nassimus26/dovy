<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in PHP, written as main.dovy is, with the standard sort, stable
// since PHP 8.

final class Record {
    public function __construct(public readonly int $id, public readonly int $score) {}
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$x = 1;
$records = [];
$numbers = [];
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $records[] = new Record($i, $x % 1000);
    $numbers[] = $x;
}
$byScore = $records;
usort($byScore, fn($a, $b) => $a->score <=> $b->score);
$check = 0;
foreach ($byScore as $r) $check = ($check * 31 + $r->id) % 1000000007;
$sorted = $numbers;
sort($sorted);
echo $check, " ", $sorted[0], " ", $sorted[intdiv($size, 2)], " ", $sorted[$size - 1], "\n";

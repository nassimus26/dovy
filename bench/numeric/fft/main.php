<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in PHP, written as main.dovy is, over two arrays of floats.

const ROUNDS = 5;

function fft(array &$re, array &$im, array $wr, array $wi, bool $inverse): void {
    $n = count($re);
    $j = 0;
    for ($i = 1; $i < $n; $i++) {
        $bit = $n >> 1;
        while ($j & $bit) { $j ^= $bit; $bit >>= 1; }
        $j |= $bit;
        if ($i < $j) {
            $t = $re[$i]; $re[$i] = $re[$j]; $re[$j] = $t;
            $t = $im[$i]; $im[$i] = $im[$j]; $im[$j] = $t;
        }
    }
    $sign = $inverse ? -1.0 : 1.0;
    for ($size = 2; $size <= $n; $size *= 2) {
        $half = $size >> 1;
        $step = intdiv($n, $size);
        for ($start = 0; $start < $n; $start += $size) {
            for ($k = 0; $k < $half; $k++) {
                $a = $start + $k;
                $b = $a + $half;
                $c = $wr[$k * $step];
                $s = $sign * $wi[$k * $step];
                $tr = $re[$b] * $c - $im[$b] * $s;
                $ti = $re[$b] * $s + $im[$b] * $c;
                $re[$b] = $re[$a] - $tr;
                $im[$b] = $im[$a] - $ti;
                $re[$a] = $re[$a] + $tr;
                $im[$a] = $im[$a] + $ti;
            }
        }
    }
}

$n = $argc > 1 ? (int)$argv[1] : 1024;
$re = [];
$im = [];
$x = 1;
for ($k = 0; $k < $n; $k++) {
    $x = $x * 48271 % 2147483647;
    $re[] = ($x % 2001 - 1000) / 1000.0;
    $im[] = 0.0;
}
$c = -1.0;
$s = 0.0;
for ($m = 2; $m < $n; $m *= 2) {
    $half = sqrt((1.0 + $c) / 2.0);
    $s = $m == 2 ? 1.0 : $s / (2.0 * $half);
    $c = $half;
}
$wr = [];
$wi = [];
$r = 1.0;
$i = 0.0;
for ($k = 0; $k < intdiv($n, 2); $k++) {
    $wr[] = $r;
    $wi[] = $i;
    $next = $r * $c + $i * $s;
    $i = $i * $c - $r * $s;
    $r = $next;
}
$scale = 1.0 / $n;
for ($round = 0; $round < ROUNDS; $round++) {
    fft($re, $im, $wr, $wi, false);
    fft($re, $im, $wr, $wi, true);
    for ($k = 0; $k < $n; $k++) {
        $re[$k] *= $scale;
        $im[$k] *= $scale;
    }
}
fft($re, $im, $wr, $wi, false);
$energy = 0.0;
for ($k = 0; $k < $n; $k++) {
    $energy += $re[$k] * $re[$k] + $im[$k] * $im[$k];
}
printf("%.17g %.17g %.17g\n", $energy, $re[1], $im[1]);

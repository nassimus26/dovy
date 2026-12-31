<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in PHP at its best: each row in one loop over the numbers,
// without a function call for each.

function times(array $v, array &$out): void {
    $n = count($v);
    for ($i = 0; $i < $n; $i++) {
        $sum = 0.0;
        $d = $i;
        foreach ($v as $x) {
            $sum += $x / ((($d * ($d + 1)) >> 1) + $i + 1);
            $d++;
        }
        $out[$i] = $sum;
    }
}

function timesTransposed(array $v, array &$out): void {
    $n = count($v);
    for ($i = 0; $i < $n; $i++) {
        $sum = 0.0;
        $d = $i;
        foreach ($v as $j => $x) {
            $sum += $x / ((($d * ($d + 1)) >> 1) + $j + 1);
            $d++;
        }
        $out[$i] = $sum;
    }
}

function timesAtA(array $v, array &$out, array &$tmp): void {
    times($v, $tmp);
    timesTransposed($tmp, $out);
}

ini_set('precision', '17');
$n = $argc > 1 ? (int)$argv[1] : 100;
$u = array_fill(0, $n, 1.0);
$v = array_fill(0, $n, 0.0);
$tmp = array_fill(0, $n, 0.0);
for ($k = 0; $k < 10; $k++) {
    timesAtA($u, $v, $tmp);
    timesAtA($v, $u, $tmp);
}
$vbv = 0.0; $vv = 0.0;
for ($i = 0; $i < $n; $i++) {
    $vbv += $u[$i] * $v[$i];
    $vv += $v[$i] * $v[$i];
}
echo sqrt($vbv / $vv), "\n";

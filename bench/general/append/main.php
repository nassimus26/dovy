<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in PHP, written as main.dovy is: a string grown with .=

$size = $argc > 1 ? (int)$argv[1] : 1000;
$text = '';
for ($i = 0; $i < $size; $i++) {
    $text .= "x$i,";
}
$sevens = 0;
$n = strlen($text);
for ($i = 0; $i < $n; $i++) {
    if ($text[$i] === '7') $sevens++;
}
echo $n, ' ', $sevens, "\n";

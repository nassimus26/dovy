<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in PHP at its best: the sevens counted by the standard library.

$size = $argc > 1 ? (int)$argv[1] : 1000;
$text = '';
for ($i = 0; $i < $size; $i++) {
    $text .= "x$i,";
}
echo strlen($text), ' ', substr_count($text, '7'), "\n";

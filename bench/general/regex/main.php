<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// regex in PHP, written as main.dovy is, with preg_match_all.

$size = $argc > 1 ? intval($argv[1]) : 1000;
$pieces = [];
$x = 1;
for ($i = 0; $i < $size; $i++) {
    $x = $x * 48271 % 2147483647;
    $k = $x % 7;
    if ($k == 0) {
        $pieces[] = "user" . ($x % 1000) . "@mail" . ($x % 50) . ".example.com ";
    } elseif ($k == 1) {
        $pieces[] = "2026-12-" . (10 + $x % 20) . " ";
    } elseif ($k == 2) {
        $pieces[] = "call +33 6 " . (1000 + $x % 9000) . " now ";
    } else {
        $pieces[] = "lorem ipsum dolor " . ($x % 100000) . " sit amet ";
    }
}
$text = implode("", $pieces);
$mails = preg_match_all('/[a-z0-9]+@[a-z0-9]+\.[a-z.]+/', $text, $m);
$mailBytes = 0;
foreach ($m[0] as $found) {
    $mailBytes += strlen($found);
}
preg_match_all('/([0-9]{4})-([0-9]{2})-([0-9]{2})/', $text, $m);
$days = 0;
foreach ($m[3] as $day) {
    $days += intval($day);
}
$words = preg_match_all('/(lorem|dolor|amet) ([0-9]+)/', $text, $m);
$digits = 0;
foreach ($m[2] as $number) {
    $digits += strlen($number);
}
echo strlen($text), " $mails $mailBytes $days $words $digits\n";

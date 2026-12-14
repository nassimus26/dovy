<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// inventory in PHP, written as main.dovy is: an order book over PHP's
// arrays, which are its maps, lists and sets. The shelf maps a product
// name to its price and stock; SIZE orders from a Lehmer generator look
// their product up by name, sell from its stock or reject the order and
// take the product off the shelf, which the next order for it puts back.
// Sales go to an array of revenue per name, an array from customer to the
// list of their order totals, and an array used as a set of (customer,
// product) pairs.

const PRODUCTS = 1000;

$size = $argc > 1 ? (int)$argv[1] : 1000;
$customers = intdiv($size, 10) + 1;
$shelf = [];
for ($k = 0; $k < PRODUCTS; $k++) $shelf["sku-$k"] = [1 + $k % 97, 50 + $k % 50];
$revenue = [];
$orders = [];
$pairs = [];
$rejected = $removed = $restocks = 0;
$x = 1;
for ($n = 0; $n < $size; $n++) {
    $x = $x * 48271 % 2147483647;
    $c = $x % $customers;
    $k = intdiv($x, 13) % PRODUCTS;
    $qty = 1 + intdiv($x, 7) % 5;
    $name = "sku-$k";
    if (!isset($shelf[$name])) {
        $shelf[$name] = [1 + $k % 97, 100];
        $restocks++;
        continue;
    }
    $p = &$shelf[$name];
    if ($p[1] < $qty) {
        unset($p);
        $rejected++;
        unset($shelf[$name]);
        $removed++;
        continue;
    }
    $p[1] -= $qty;
    $total = $qty * $p[0];
    unset($p);
    $revenue[$name] = ($revenue[$name] ?? 0) + $total;
    $orders[$c][] = $total;
    $pairs[$c * PRODUCTS + $k] = true;
}
$ranked = [];
foreach ($revenue as $name => $r) $ranked[] = [(string)$name, $r];
usort($ranked, fn($a, $b) => $b[1] <=> $a[1] ?: strcmp($a[0], $b[0]));
foreach (array_slice($ranked, 0, 3) as [$name, $r]) echo "$name $r\n";
$best = -1;
$bestSpent = -1;
foreach ($orders as $c => $totals) {
    $spent = array_sum($totals);
    if ($spent > $bestSpent || ($spent == $bestSpent && $c < $best)) {
        $best = $c;
        $bestSpent = $spent;
    }
}
$mine = $orders[$best];
sort($mine);
$stockLeft = 0;
foreach ($shelf as $p) $stockLeft += $p[1];
echo count($orders), " $best $bestSpent ", $mine[intdiv(count($mine), 2)], "\n";
echo count($pairs), " $rejected $removed $restocks $stockLeft\n";

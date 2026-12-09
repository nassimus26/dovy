<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in PHP, written as main.dovy is.

final class Node {
    public function __construct(public ?Node $left, public ?Node $right) {}
}

function make(int $depth): Node {
    return $depth === 0 ? new Node(null, null) : new Node(make($depth - 1), make($depth - 1));
}

function check(Node $node): int {
    $n = 1;
    if ($node->left !== null) $n += check($node->left);
    if ($node->right !== null) $n += check($node->right);
    return $n;
}

$size = $argc > 1 ? (int)$argv[1] : 10;
$maxDepth = max($size, 6);
echo "stretch tree of depth ", $maxDepth + 1, "\t check: ", check(make($maxDepth + 1)), "\n";
$longLived = make($maxDepth);
for ($depth = 4; $depth <= $maxDepth; $depth += 2) {
    $iterations = 1 << ($maxDepth - $depth + 4);
    $total = 0;
    for ($i = 0; $i < $iterations; $i++) $total += check(make($depth));
    echo $iterations, "\t trees of depth ", $depth, "\t check: ", $total, "\n";
}
echo "long lived tree of depth ", $maxDepth, "\t check: ", check($longLived), "\n";

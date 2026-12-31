<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in PHP at its best: a process for each of the four ranges, since
// it has no threads; each sends its counts through a pipe.

const WORKERS = 4;
const BUCKETS = 5000;

function is_prime(int $v): bool {
    if ($v < 2) return false;
    if ($v % 2 == 0) return $v == 2;
    for ($d = 3; $d * $d <= $v; $d += 2) if ($v % $d == 0) return false;
    return true;
}

function work(int $lo, int $hi): array {
    $counts = [];
    for ($i = $lo; $i < $hi; $i++) {
        $x = ($i + 1) * 2654435761 % 4294967291;
        if (is_prime($x % 100000000)) {
            $key = $x % BUCKETS;
            $counts[$key] = ($counts[$key] ?? 0) + 1;
        }
    }
    return $counts;
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$parts = [];
$pipes = [];
for ($w = 0; $w < WORKERS; $w++) {
    [$here, $there] = stream_socket_pair(STREAM_PF_UNIX, STREAM_SOCK_STREAM, 0);
    if (pcntl_fork() === 0) {
        fclose($here);
        fwrite($there, serialize(work(intdiv($w * $size, WORKERS), intdiv(($w + 1) * $size, WORKERS))));
        exit;
    }
    fclose($there);
    $pipes[] = $here;
}
foreach ($pipes as $pipe) $parts[] = unserialize(stream_get_contents($pipe));
while (pcntl_wait($status) > 0);
$merged = [];
foreach ($parts as $part) foreach ($part as $key => $n) $merged[$key] = ($merged[$key] ?? 0) + $n;
$primes = array_sum($merged);
$best = $merged ? max($merged) : 0;
ksort($merged);
$check = 0;
foreach ($merged as $key => $n) $check = ($check * 31 + $key * $n) % 1000000007;
echo count($merged), " ", $primes, " ", $best, " ", $check, "\n";

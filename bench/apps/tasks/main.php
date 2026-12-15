<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tasks in PHP, written as main.dovy is: SIZE fibers, one per job, each
// computing the Collatz length of its number and sending it on a bounded
// channel of 1024, while the main loop receives every result. PHP's
// fibers need a scheduler of their own, which is the loop below: a fiber
// that finds the channel full suspends, and is resumed once there is room.

function collatz(int $n): int {
    $steps = 0;
    while ($n != 1) {
        $n = $n % 2 == 0 ? intdiv($n, 2) : 3 * $n + 1;
        $steps++;
    }
    return $steps;
}

final class Channel {
    public array $items = [];
    public int $head = 0;
    public array $waiting = [];

    public function __construct(private int $capacity) {}

    public function send(int $v): void {
        while (count($this->items) - $this->head >= $this->capacity) {
            $this->waiting[] = Fiber::getCurrent();
            Fiber::suspend();
        }
        $this->items[] = $v;
    }

    public function tryRecv(?int &$v): bool {
        if ($this->head == count($this->items)) return false;
        $v = $this->items[$this->head++];
        if ($this->head > 4096) {
            $this->items = array_slice($this->items, $this->head);
            $this->head = 0;
        }
        return true;
    }
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$results = new Channel(1024);
$total = $longest = 0;
$received = 0;
$started = 0;
while ($received < $size) {
    // Start fibers while the channel has room, then drain it and wake the
    // fibers that waited for room.
    while ($started < $size && count($results->items) - $results->head < 1024) {
        $n = $started + 1;
        $fiber = new Fiber(function () use ($n, $results) {
            $results->send(collatz($n));
        });
        $fiber->start();
        $started++;
    }
    while ($results->tryRecv($steps)) {
        $received++;
        $total += $steps;
        if ($steps > $longest) $longest = $steps;
    }
    $waiting = $results->waiting;
    $results->waiting = [];
    foreach ($waiting as $f) $f->resume();
}
echo "$total $longest\n";

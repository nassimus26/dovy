<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in PHP, written as main.dovy is: fibers on one thread, joined
// by bounded channels, run by a small round-robin scheduler.

final class Channel {
    public array $items = [];
    public bool $closed = false;
    public function __construct(public int $capacity) {}
    public function send(int $v): void {
        while (count($this->items) >= $this->capacity) Fiber::suspend();
        $this->items[] = $v;
    }
    public function receive(): ?int {
        while (!$this->items && !$this->closed) Fiber::suspend();
        return $this->items ? array_shift($this->items) : null;
    }
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$first = new Channel(64);
$last = $first;
$fibers = [];
for ($s = 0; $s < 4; $s++) {
    $next = new Channel(64);
    $in = $last;
    $fibers[] = new Fiber(function () use ($in, $next) {
        while (($v = $in->receive()) !== null) $next->send($v + 1);
        $next->closed = true;
    });
    $last = $next;
}
$fibers[] = new Fiber(function () use ($first, $size) {
    for ($i = 0; $i < $size; $i++) $first->send($i);
    $first->closed = true;
});
$sum = 0;
$fibers[] = new Fiber(function () use ($last, &$sum) {
    while (($v = $last->receive()) !== null) $sum += $v;
});
foreach ($fibers as $f) $f->start();
while ($fibers) {
    foreach ($fibers as $i => $f) {
        if ($f->isTerminated()) unset($fibers[$i]);
        elseif ($f->isSuspended()) $f->resume();
    }
}
echo $sum, "\n";

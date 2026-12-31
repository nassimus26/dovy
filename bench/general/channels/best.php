<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in PHP at its best: a fiber for each stage, a queue of the standard
// library, and nobody woken before the queue is full, empty or closed.

final class Channel extends SplQueue {
    public bool $closed = false;
}

function send(Channel $c, int $v): void {
    while (count($c) >= 64) Fiber::suspend();
    $c->enqueue($v);
}

function stage(Channel $in, Channel $out): void {
    for (;;) {
        while (!$in->isEmpty()) send($out, $in->dequeue() + 1);
        if ($in->closed) break;
        Fiber::suspend();
    }
    $out->closed = true;
}

$size = $argc > 1 ? (int)$argv[1] : 1000;
$chans = [];
for ($i = 0; $i < 5; $i++) $chans[] = new Channel();
$fibers = [];
$fibers[] = new Fiber(function () use ($chans, $size) {
    for ($i = 0; $i < $size; $i++) send($chans[0], $i);
    $chans[0]->closed = true;
});
for ($i = 0; $i < 4; $i++) $fibers[] = new Fiber(fn() => stage($chans[$i], $chans[$i + 1]));
$sum = 0;
$fibers[] = new Fiber(function () use ($chans, &$sum) {
    $in = $chans[4];
    for (;;) {
        while (!$in->isEmpty()) $sum += $in->dequeue();
        if ($in->closed) break;
        Fiber::suspend();
    }
});
foreach ($fibers as $f) $f->start();
while ($fibers) {
    foreach ($fibers as $i => $f) {
        if ($f->isTerminated()) unset($fibers[$i]);
        else $f->resume();
    }
}
echo $sum, "\n";

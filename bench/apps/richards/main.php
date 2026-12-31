<?php
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Richards in PHP: main.dovy says what it is. Each kind of task is a class
// with its own `run`, and packets link to one another.

declare(strict_types=1);

const IDLER = 0, WORKER = 1, HANDLER_A = 2, HANDLER_B = 3, DEVICE_A = 4, DEVICE_B = 5;
const DATA = 4;

final class Packet {
    public int $datum = 0;
    public array $data = [0, 0, 0, 0];
    public function __construct(public ?Packet $link, public int $identity, public readonly bool $isWork) {}

    public static function chain(int $n, int $identity, bool $isWork): ?Packet {
        $first = null;
        while ($n-- > 0) $first = new Packet($first, $identity, $isWork);
        return $first;
    }

    public function appendTo(?Packet $queue): Packet {
        $this->link = null;
        if ($queue === null) return $this;
        $last = $queue;
        while ($last->link !== null) $last = $last->link;
        $last->link = $this;
        return $queue;
    }
}

abstract class Task {
    public readonly int $priority;
    public bool $pending, $waiting, $holding = false;

    public function __construct(public readonly ?Task $link, public readonly int $identity, public ?Packet $input) {
        $this->priority = $identity * 1000;
        $this->pending = $input !== null;
        $this->waiting = $identity !== IDLER;
    }

    /** What it does when it runs, with the packet it was given if it was
     *  waiting for one. The result is the task to go on with. */
    abstract public function run(Kernel $k, ?Packet $packet): ?Task;
}

final class Kernel {
    public array $tasks = [];
    public ?Task $current = null;
    public int $queued = 0, $held = 0;

    public function wait(): Task {
        $this->current->waiting = true;
        return $this->current;
    }

    public function hold(): ?Task {
        $this->held++;
        $this->current->holding = true;
        return $this->current->link;
    }

    public function release(int $identity): Task {
        $t = $this->tasks[$identity];
        $t->holding = false;
        return $t->priority > $this->current->priority ? $t : $this->current;
    }

    public function queue(Packet $packet): Task {
        $t = $this->tasks[$packet->identity];
        $this->queued++;
        $packet->link = null;
        $packet->identity = $this->current->identity;
        if ($t->input !== null) {
            $packet->appendTo($t->input);
            return $this->current;
        }
        $t->input = $packet;
        $t->pending = true;
        return $t->priority > $this->current->priority ? $t : $this->current;
    }

    public function run(): void {
        $t = $this->tasks[DEVICE_B];
        while ($t !== null) {
            if ($t->holding || ($t->waiting && !$t->pending)) {
                $t = $t->link;
                continue;
            }
            $packet = null;
            if ($t->waiting) {
                $packet = $t->input;
                $t->input = $packet->link;
                $packet->link = null;
                $t->pending = $t->input !== null;
                $t->waiting = false;
            }
            $this->current = $t;
            $t = $t->run($this, $packet);
        }
    }
}

final class Idler extends Task {
    private int $count = 10000, $control = 1;

    public function run(Kernel $k, ?Packet $packet): ?Task {
        if (--$this->count === 0) return $k->hold();
        if (($this->control & 1) === 0) {
            $this->control >>= 1;
            return $k->release(DEVICE_A);
        }
        $this->control = $this->control >> 1 ^ 53256;
        return $k->release(DEVICE_B);
    }
}

final class Worker extends Task {
    private int $to = HANDLER_A;
    public int $letter = 0;

    public function run(Kernel $k, ?Packet $packet): ?Task {
        if ($packet === null) return $k->wait();
        $this->to = $this->to === HANDLER_A ? HANDLER_B : HANDLER_A;
        $packet->identity = $this->to;
        $packet->datum = 0;
        for ($i = 0; $i < DATA; $i++) {
            $this->letter = $this->letter === 26 ? 1 : $this->letter + 1;
            $packet->data[$i] = 64 + $this->letter;
        }
        return $k->queue($packet);
    }
}

final class Handler extends Task {
    private ?Packet $works = null, $devices = null;

    public function run(Kernel $k, ?Packet $packet): ?Task {
        if ($packet !== null) {
            if ($packet->isWork) $this->works = $packet->appendTo($this->works);
            else $this->devices = $packet->appendTo($this->devices);
        }
        $first = $this->works;
        if ($first === null) return $k->wait();
        $at = $first->datum;
        if ($at >= DATA) {
            $this->works = $first->link;
            return $k->queue($first);
        }
        $device = $this->devices;
        if ($device === null) return $k->wait();
        $this->devices = $device->link;
        $device->datum = $first->data[$at];
        $first->datum = $at + 1;
        return $k->queue($device);
    }
}

final class Device extends Task {
    private ?Packet $kept = null;
    public int $check = 0;

    public function run(Kernel $k, ?Packet $packet): ?Task {
        if ($packet !== null) {
            $this->check = ($this->check * 31 + $packet->datum) % 1000003;
            $this->kept = $packet;
            return $k->hold();
        }
        $mine = $this->kept;
        if ($mine === null) return $k->wait();
        $this->kept = null;
        return $k->queue($mine);
    }
}

function main(int $size): void {
    $queued = $held = $check = 0;
    for ($n = 0; $n < $size; $n++) {
        $k = new Kernel();
        $idler = new Idler(null, IDLER, null);
        $worker = new Worker($idler, WORKER, Packet::chain(2, WORKER, true));
        $handlerA = new Handler($worker, HANDLER_A, Packet::chain(3, DEVICE_A, false));
        $handlerB = new Handler($handlerA, HANDLER_B, Packet::chain(3, DEVICE_B, false));
        $a = new Device($handlerB, DEVICE_A, null);
        $b = new Device($a, DEVICE_B, null);
        $k->tasks = [$idler, $worker, $handlerA, $handlerB, $a, $b];
        $k->run();
        $queued += $k->queued;
        $held += $k->held;
        $check = ($check * 31 + $a->check * 1000 + $b->check + $worker->letter) % 1000000007;
    }
    echo "$queued $held $check\n";
}

main((int)($argv[1] ?? 100));

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Richards in JavaScript: main.dovy says what it is. What a task does is an
// object with its own `run`, and packets link to one another.
"use strict";

const IDLER = 0, WORKER = 1, HANDLER_A = 2, HANDLER_B = 3, DEVICE_A = 4, DEVICE_B = 5;
const DATA = 4;

class Packet {
    constructor(link, identity, isWork) {
        this.link = link;
        this.identity = identity;
        this.isWork = isWork;
        this.datum = 0;
        this.data = [0, 0, 0, 0];
    }
}

function packets(n, identity, isWork) {
    let first = null;
    while (n-- > 0) first = new Packet(first, identity, isWork);
    return first;
}

function append(packet, queue) {
    packet.link = null;
    if (queue === null) return packet;
    let last = queue;
    while (last.link !== null) last = last.link;
    last.link = packet;
    return queue;
}

class Task {
    constructor(link, identity, input, work) {
        this.link = link;
        this.identity = identity;
        this.priority = identity * 1000;
        this.input = input;
        this.work = work;
        this.pending = input !== null;
        this.waiting = identity !== IDLER;
        this.holding = false;
    }
}

class Kernel {
    constructor() {
        this.tasks = [];
        this.current = null;
        this.queued = 0;
        this.held = 0;
    }

    add(input, work) {
        const n = this.tasks.length;
        this.tasks.push(new Task(n > 0 ? this.tasks[n - 1] : null, n, input, work));
    }

    wait() {
        this.current.waiting = true;
        return this.current;
    }

    hold() {
        this.held++;
        this.current.holding = true;
        return this.current.link;
    }

    release(identity) {
        const t = this.tasks[identity];
        t.holding = false;
        return t.priority > this.current.priority ? t : this.current;
    }

    queue(packet) {
        const t = this.tasks[packet.identity];
        this.queued++;
        packet.link = null;
        packet.identity = this.current.identity;
        if (t.input !== null) {
            append(packet, t.input);
            return this.current;
        }
        t.input = packet;
        t.pending = true;
        return t.priority > this.current.priority ? t : this.current;
    }

    run() {
        this.current = this.tasks[DEVICE_B];
        while (this.current !== null) {
            const t = this.current;
            if (t.holding || (t.waiting && !t.pending)) {
                this.current = t.link;
                continue;
            }
            let packet = null;
            if (t.waiting) {
                packet = t.input;
                t.input = packet.link;
                packet.link = null;
                t.pending = t.input !== null;
                t.waiting = false;
            }
            this.current = t.work.run(this, packet);
        }
    }
}

// Each `run` is what a task does with the packet it was given, if it was
// waiting for one. The result is the task to go on with.
class Idler {
    count = 10000;
    control = 1;

    run(k, _) {
        if (--this.count === 0) return k.hold();
        if ((this.control & 1) === 0) {
            this.control >>= 1;
            return k.release(DEVICE_A);
        }
        this.control = (this.control >> 1) ^ 53256;
        return k.release(DEVICE_B);
    }
}

class Worker {
    to = HANDLER_A;
    letter = 0;

    run(k, packet) {
        if (packet === null) return k.wait();
        this.to = this.to === HANDLER_A ? HANDLER_B : HANDLER_A;
        packet.identity = this.to;
        packet.datum = 0;
        for (let i = 0; i < DATA; i++) {
            this.letter = this.letter === 26 ? 1 : this.letter + 1;
            packet.data[i] = 64 + this.letter;
        }
        return k.queue(packet);
    }
}

class Handler {
    works = null;
    devices = null;

    run(k, packet) {
        if (packet !== null) {
            if (packet.isWork) this.works = append(packet, this.works);
            else this.devices = append(packet, this.devices);
        }
        const first = this.works;
        if (first === null) return k.wait();
        const at = first.datum;
        if (at >= DATA) {
            this.works = first.link;
            return k.queue(first);
        }
        const device = this.devices;
        if (device === null) return k.wait();
        this.devices = device.link;
        device.datum = first.data[at];
        first.datum = at + 1;
        return k.queue(device);
    }
}

class Device {
    kept = null;
    check = 0;

    run(k, packet) {
        if (packet !== null) {
            this.check = (this.check * 31 + packet.datum) % 1000003;
            this.kept = packet;
            return k.hold();
        }
        const mine = this.kept;
        if (mine === null) return k.wait();
        this.kept = null;
        return k.queue(mine);
    }
}

const size = Number(process.argv[2] ?? 100);
let queued = 0, held = 0, check = 0;
for (let n = 0; n < size; n++) {
    const k = new Kernel(), worker = new Worker(), a = new Device(), b = new Device();
    k.add(null, new Idler());
    k.add(packets(2, WORKER, true), worker);
    k.add(packets(3, DEVICE_A, false), new Handler());
    k.add(packets(3, DEVICE_B, false), new Handler());
    k.add(null, a);
    k.add(null, b);
    k.run();
    queued += k.queued;
    held += k.held;
    check = (check * 31 + a.check * 1000 + b.check + worker.letter) % 1000000007;
}
console.log(`${queued} ${held} ${check}`);

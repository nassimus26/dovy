// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Richards in Mk: main.dovy says what it is. Tasks and packets are known by
// their number, and what a task does is a value behind an interface.

import std.dyn
import std.math

const Idler = 0
const Worker = 1
const HandlerA = 2
const HandlerB = 3
const DeviceA = 4
const DeviceB = 5
const None = -1

struct Packet {
    link: int
    identity: int
    is_work: bool
    datum: int
    data: [4]int
}

struct Task {
    input: int
    pending: bool
    waiting: bool
    holding: bool
}

struct Kernel {
    packets: [8]Packet
    count: int
    tasks: [6]Task
    current: int
    queued: int
    held: int
}

Kernel.AddPackets(mut self, n: int, identity: int, is_work: bool): int {
    var link := None
    for _ in 0..n {
        self.packets[self.count] = Packet(link, identity, is_work, datum: 0, data: [0; 4])
        link = self.count
        self.count += 1
    }
    return link
}

Kernel.Append(mut self, packet: int, queue: int): int {
    self.packets[packet].link = None
    if queue == None { return packet }
    var last := queue
    for self.packets[last].link != None { last = self.packets[last].link }
    self.packets[last].link = packet
    return queue
}

Kernel.Wait(mut self): int {
    self.tasks[self.current].waiting = true
    return self.current
}

Kernel.Hold(mut self): int {
    self.held += 1
    self.tasks[self.current].holding = true
    return self.current - 1
}

// A task's priority grows with its number.
Kernel.Release(mut self, task: int): int {
    self.tasks[task].holding = false
    return math.Max(task, self.current)
}

Kernel.Queue(mut self, packet: int): int {
    p := mut self.packets[packet]
    to := p.identity
    p.link = None
    p.identity = self.current
    self.queued += 1
    input := self.tasks[to].input
    if input != None {
        _ = self.Append(packet, input)
        return self.current
    }
    self.tasks[to].input = packet
    self.tasks[to].pending = true
    return math.Max(to, self.current)
}

// What a task does when it runs, with the packet it was given if it was
// waiting for one. The result is the task to go on with. `Seen` is a number
// that tells what it has seen.
interface Work {
    Run(mut self, k: mut Kernel, packet: int): int
    Seen(&self): int
}

gen dyn.Of(Work)

struct IdleWork {
    count: int
    control: int
}

impl Work for IdleWork {
    Seen(&self): int { return 0 }

    Run(mut self, k: mut Kernel, packet: int): int {
        self.count -= 1
        if self.count == 0 { return k.Hold() }
        if self.control & 1 == 0 {
            self.control /= 2
            return k.Release(DeviceA)
        }
        self.control = (self.control / 2) ^ 53256
        return k.Release(DeviceB)
    }
}

struct WorkerWork {
    to: int
    letter: int
}

impl Work for WorkerWork {
    Seen(&self): int { return self.letter }

    Run(mut self, k: mut Kernel, packet: int): int {
        if packet == None { return k.Wait() }
        self.to = if self.to == HandlerA { HandlerB } else { HandlerA }
        p := mut k.packets[packet]
        p.identity = self.to
        p.datum = 0
        for d in mut p.data {
            self.letter = if self.letter == 26 { 1 } else { self.letter + 1 }
            *d = 64 + self.letter
        }
        return k.Queue(packet)
    }
}

struct HandlerWork {
    works: int
    devices: int
}

impl Work for HandlerWork {
    Seen(&self): int { return 0 }

    Run(mut self, k: mut Kernel, packet: int): int {
        if packet != None {
            if k.packets[packet].is_work {
                self.works = k.Append(packet, self.works)
            } else {
                self.devices = k.Append(packet, self.devices)
            }
        }
        first := self.works
        if first == None { return k.Wait() }
        at := k.packets[first].datum
        if at >= 4 {
            self.works = k.packets[first].link
            return k.Queue(first)
        }
        device := self.devices
        if device == None { return k.Wait() }
        self.devices = k.packets[device].link
        k.packets[device].datum = k.packets[first].data[at]
        k.packets[first].datum = at + 1
        return k.Queue(device)
    }
}

struct DeviceWork {
    kept: int
    check: int
}

impl Work for DeviceWork {
    Seen(&self): int { return self.check }

    Run(mut self, k: mut Kernel, packet: int): int {
        if packet != None {
            self.check = (self.check * 31 + k.packets[packet].datum) % 1000003
            self.kept = packet
            return k.Hold()
        }
        mine := self.kept
        if mine == None { return k.Wait() }
        self.kept = None
        return k.Queue(mine)
    }
}

RunAll(k: mut Kernel, works: mut []WorkDyn) {
    var next := DeviceB
    for next >= 0 {
        t := mut k.tasks[next]
        if t.holding || (t.waiting && !t.pending) {
            next -= 1
            continue
        }
        var packet := None
        if t.waiting {
            packet = t.input
            link := k.packets[packet].link
            k.packets[packet].link = None
            t.input = link
            t.pending = link != None
            t.waiting = false
        }
        k.current = next
        next = works[next].Run(k, packet)
    }
}

export Main(sys: &System): ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 100 }
    var queued := 0
    var held := 0
    var check := 0
    for _ in 0..size {
        var k := Kernel(
            packets: [Packet(link: None, identity: 0, is_work: false, datum: 0, data: [0; 4]); 8],
            count: 0,
            tasks: [Task(input: None, pending: false, waiting: true, holding: false); 6],
            current: 0, queued: 0, held: 0,
        )
        k.tasks[Idler].waiting = false
        k.tasks[Worker].input = k.AddPackets(2, Worker, true)
        k.tasks[HandlerA].input = k.AddPackets(3, DeviceA, false)
        k.tasks[HandlerB].input = k.AddPackets(3, DeviceB, false)
        for t in mut k.tasks {
            t.pending = t.input != None
        }
        var idler := IdleWork(count: 10000, control: 1)
        var worker := WorkerWork(to: HandlerA, letter: 0)
        var first := HandlerWork(works: None, devices: None)
        var second := HandlerWork(works: None, devices: None)
        var third := DeviceWork(kept: None, check: 0)
        var fourth := DeviceWork(kept: None, check: 0)
        var works := [
            WorkDyn.Of(mut idler), WorkDyn.Of(mut worker), WorkDyn.Of(mut first),
            WorkDyn.Of(mut second), WorkDyn.Of(mut third), WorkDyn.Of(mut fourth),
        ]
        RunAll(mut k, mut works[..])
        queued += k.queued
        held += k.held
        seen := works[DeviceA].Seen() * 1000 + works[DeviceB].Seen() + works[Worker].Seen()
        check = (check * 31 + seen) % 1000000007
    }
    try sys.Print("{queued} {held} {check}\n")
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Richards in Rust: main.dovy says what it is. Tasks and packets are known
// by their number, and what a task does is a trait object.

const IDLER: usize = 0;
const WORKER: usize = 1;
const HANDLER_A: usize = 2;
const HANDLER_B: usize = 3;
const DEVICE_A: usize = 4;
const DEVICE_B: usize = 5;
const TASKS: usize = 6;
const DATA: usize = 4;

type Next = Option<usize>;

struct Packet {
    link: Next,
    identity: usize,
    is_work: bool,
    datum: i64,
    data: [i64; DATA],
}

#[derive(Default)]
struct Task {
    input: Next,
    pending: bool,
    waiting: bool,
    holding: bool,
}

struct Kernel {
    packets: Vec<Packet>,
    tasks: [Task; TASKS],
    current: usize,
    queued: i64,
    held: i64,
}

impl Kernel {
    fn add_packets(&mut self, n: usize, identity: usize, is_work: bool) -> Next {
        let mut link = None;
        for _ in 0..n {
            self.packets.push(Packet { link, identity, is_work, datum: 0, data: [0; DATA] });
            link = Some(self.packets.len() - 1);
        }
        link
    }

    fn append(&mut self, packet: usize, queue: Next) -> Next {
        self.packets[packet].link = None;
        let Some(mut last) = queue else { return Some(packet) };
        while let Some(next) = self.packets[last].link {
            last = next;
        }
        self.packets[last].link = Some(packet);
        queue
    }

    fn wait(&mut self) -> Next {
        self.tasks[self.current].waiting = true;
        Some(self.current)
    }

    fn hold(&mut self) -> Next {
        self.held += 1;
        self.tasks[self.current].holding = true;
        self.current.checked_sub(1)
    }

    // A task's priority grows with its number.
    fn release(&mut self, task: usize) -> Next {
        self.tasks[task].holding = false;
        Some(task.max(self.current))
    }

    fn queue(&mut self, packet: usize) -> Next {
        let p = &mut self.packets[packet];
        let to = p.identity;
        self.queued += 1;
        p.link = None;
        p.identity = self.current;
        let input = self.tasks[to].input;
        if input.is_some() {
            self.append(packet, input);
            return Some(self.current);
        }
        let task = &mut self.tasks[to];
        task.input = Some(packet);
        task.pending = true;
        Some(to.max(self.current))
    }

    fn run(&mut self, works: &mut [Box<dyn Work>; TASKS]) {
        let mut next = Some(DEVICE_B);
        while let Some(current) = next {
            let task = &mut self.tasks[current];
            if task.holding || (task.waiting && !task.pending) {
                next = current.checked_sub(1);
                continue;
            }
            let mut packet = None;
            if task.waiting {
                packet = task.input;
                let packets = &mut self.packets;
                task.input = packet.and_then(|p| packets[p].link.take());
                task.pending = task.input.is_some();
                task.waiting = false;
            }
            self.current = current;
            next = works[current].run(self, packet);
        }
    }
}

// What a task does when it runs, with the packet it was given if it was
// waiting for one. The result is the task to go on with.
trait Work {
    fn run(&mut self, k: &mut Kernel, packet: Next) -> Next;

    // A number that tells what the task has seen.
    fn seen(&self) -> i64 {
        0
    }
}

struct Idler {
    count: i64,
    control: i64,
}

impl Work for Idler {
    fn run(&mut self, k: &mut Kernel, _: Next) -> Next {
        self.count -= 1;
        if self.count == 0 {
            return k.hold();
        }
        if self.control & 1 == 0 {
            self.control /= 2;
            return k.release(DEVICE_A);
        }
        self.control = self.control / 2 ^ 53256;
        k.release(DEVICE_B)
    }
}

struct Worker {
    to: usize,
    letter: i64,
}

impl Work for Worker {
    fn run(&mut self, k: &mut Kernel, packet: Next) -> Next {
        let Some(packet) = packet else { return k.wait() };
        let p = &mut k.packets[packet];
        self.to = if self.to == HANDLER_A { HANDLER_B } else { HANDLER_A };
        p.identity = self.to;
        p.datum = 0;
        for d in &mut p.data {
            self.letter = if self.letter == 26 { 1 } else { self.letter + 1 };
            *d = 64 + self.letter;
        }
        k.queue(packet)
    }

    fn seen(&self) -> i64 {
        self.letter
    }
}

#[derive(Default)]
struct Handler {
    works: Next,
    devices: Next,
}

impl Work for Handler {
    fn run(&mut self, k: &mut Kernel, packet: Next) -> Next {
        if let Some(packet) = packet {
            if k.packets[packet].is_work {
                self.works = k.append(packet, self.works);
            } else {
                self.devices = k.append(packet, self.devices);
            }
        }
        let Some(first) = self.works else { return k.wait() };
        let at = k.packets[first].datum as usize;
        if at >= DATA {
            self.works = k.packets[first].link;
            return k.queue(first);
        }
        let Some(device) = self.devices else { return k.wait() };
        self.devices = k.packets[device].link;
        k.packets[device].datum = k.packets[first].data[at];
        k.packets[first].datum = at as i64 + 1;
        k.queue(device)
    }
}

#[derive(Default)]
struct Device {
    kept: Next,
    check: i64,
}

impl Work for Device {
    fn run(&mut self, k: &mut Kernel, packet: Next) -> Next {
        if let Some(packet) = packet {
            self.check = (self.check * 31 + k.packets[packet].datum) % 1000003;
            self.kept = Some(packet);
            return k.hold();
        }
        match self.kept.take() {
            Some(packet) => k.queue(packet),
            None => k.wait(),
        }
    }

    fn seen(&self) -> i64 {
        self.check
    }
}

fn main() {
    let size: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(100);
    let (mut queued, mut held, mut check) = (0, 0, 0);
    for _ in 0..size {
        let mut k = Kernel { packets: Vec::with_capacity(8), tasks: Default::default(), current: IDLER, queued: 0, held: 0 };
        let inputs = [None, k.add_packets(2, WORKER, true), k.add_packets(3, DEVICE_A, false), k.add_packets(3, DEVICE_B, false), None, None];
        for (i, (task, input)) in k.tasks.iter_mut().zip(inputs).enumerate() {
            *task = Task { input, pending: input.is_some(), waiting: i != IDLER, holding: false };
        }
        let mut works: [Box<dyn Work>; TASKS] = [
            Box::new(Idler { count: 10000, control: 1 }),
            Box::new(Worker { to: HANDLER_A, letter: 0 }),
            Box::new(Handler::default()),
            Box::new(Handler::default()),
            Box::new(Device::default()),
            Box::new(Device::default()),
        ];
        k.run(&mut works);
        queued += k.queued;
        held += k.held;
        check = (check * 31 + works[DEVICE_A].seen() * 1000 + works[DEVICE_B].seen() + works[WORKER].seen()) % 1000000007;
    }
    println!("{queued} {held} {check}");
}

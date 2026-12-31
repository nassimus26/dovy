# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Richards in Python: main.dovy says what it is. Each kind of task is a
class with its own `run`, and packets link to one another."""

import sys

IDLER, WORKER, HANDLER_A, HANDLER_B, DEVICE_A, DEVICE_B = range(6)
DATA = 4


class Packet:
    __slots__ = "link", "identity", "is_work", "datum", "data"

    def __init__(self, link, identity, is_work):
        self.link = link
        self.identity = identity
        self.is_work = is_work
        self.datum = 0
        self.data = [0] * DATA


def packets(n, identity, is_work):
    first = None
    for _ in range(n):
        first = Packet(first, identity, is_work)
    return first


def append(packet, queue):
    packet.link = None
    if queue is None:
        return packet
    last = queue
    while (link := last.link) is not None:
        last = link
    last.link = packet
    return queue


class Task:
    __slots__ = "link", "identity", "input", "pending", "waiting", "holding"
    seen = 0

    def __init__(self, link, identity, input):
        self.link = link
        self.identity = identity  # and its priority, which grows with it
        self.input = input
        self.pending = input is not None
        self.waiting = identity != IDLER
        self.holding = False


class Kernel:
    __slots__ = "tasks", "current", "queued", "held"

    def __init__(self):
        self.tasks = []
        self.current = None
        self.queued = self.held = 0

    def wait(self):
        task = self.current
        task.waiting = True
        return task

    def hold(self):
        self.held += 1
        task = self.current
        task.holding = True
        return task.link

    def release(self, identity):
        task = self.tasks[identity]
        task.holding = False
        current = self.current
        return task if identity > current.identity else current

    def queue(self, packet):
        to = packet.identity
        task = self.tasks[to]
        self.queued += 1
        packet.link = None
        current = self.current
        packet.identity = current.identity
        if task.input is not None:
            append(packet, task.input)
            return current
        task.input = packet
        task.pending = True
        return task if to > current.identity else current

    def run(self):
        task = self.tasks[DEVICE_B]
        while task is not None:
            if task.holding or (task.waiting and not task.pending):
                task = task.link
                continue
            packet = None
            if task.waiting:
                packet = task.input
                link = task.input = packet.link
                packet.link = None
                task.pending = link is not None
                task.waiting = False
            self.current = task
            task = task.run(self, packet)


# Each `run` is what a task does with the packet it was given, if it was
# waiting for one. The result is the task to go on with.
class Idler(Task):
    __slots__ = "count", "control"

    def __init__(self):
        super().__init__(None, IDLER, None)
        self.count = 10000
        self.control = 1

    def run(self, k, packet):
        self.count -= 1
        if self.count == 0:
            return k.hold()
        control = self.control
        if control & 1 == 0:
            self.control = control >> 1
            return k.release(DEVICE_A)
        self.control = control >> 1 ^ 53256
        return k.release(DEVICE_B)


class Worker(Task):
    __slots__ = "to", "seen"

    def __init__(self, link):
        super().__init__(link, WORKER, packets(2, WORKER, True))
        self.to = HANDLER_A
        self.seen = 0

    def run(self, k, packet):
        if packet is None:
            return k.wait()
        self.to = packet.identity = HANDLER_B if self.to == HANDLER_A else HANDLER_A
        packet.datum = 0
        letter = self.seen
        for i in range(DATA):
            letter = 1 if letter == 26 else letter + 1
            packet.data[i] = 64 + letter
        self.seen = letter
        return k.queue(packet)


class Handler(Task):
    __slots__ = "works", "devices"

    def __init__(self, link, identity, device):
        super().__init__(link, identity, packets(3, device, False))
        self.works = self.devices = None

    def run(self, k, packet):
        if packet is not None:
            if packet.is_work:
                self.works = append(packet, self.works)
            else:
                self.devices = append(packet, self.devices)
        first = self.works
        if first is None:
            return k.wait()
        at = first.datum
        if at >= DATA:
            self.works = first.link
            return k.queue(first)
        device = self.devices
        if device is None:
            return k.wait()
        self.devices = device.link
        device.datum = first.data[at]
        first.datum = at + 1
        return k.queue(device)


class Device(Task):
    __slots__ = "kept", "seen"

    def __init__(self, link, identity):
        super().__init__(link, identity, None)
        self.kept = None
        self.seen = 0

    def run(self, k, packet):
        if packet is not None:
            self.seen = (self.seen * 31 + packet.datum) % 1000003
            self.kept = packet
            return k.hold()
        packet = self.kept
        if packet is None:
            return k.wait()
        self.kept = None
        return k.queue(packet)


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 100
    queued = held = check = 0
    for _ in range(size):
        k = Kernel()
        idler = Idler()
        worker = Worker(idler)
        handler_a = Handler(worker, HANDLER_A, DEVICE_A)
        handler_b = Handler(handler_a, HANDLER_B, DEVICE_B)
        a = Device(handler_b, DEVICE_A)
        b = Device(a, DEVICE_B)
        k.tasks = [idler, worker, handler_a, handler_b, a, b]
        k.run()
        queued += k.queued
        held += k.held
        check = (check * 31 + a.seen * 1000 + b.seen + worker.seen) % 1000000007
    print(queued, held, check)


main()

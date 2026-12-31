// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Richards in Java: main.dovy says what it is. Each kind of task is a class
// with its own `run`, and packets link to one another.

public final class Main {
    static final int IDLER = 0, WORKER = 1, HANDLER_A = 2, HANDLER_B = 3, DEVICE_A = 4, DEVICE_B = 5;
    static final int DATA = 4;

    static final class Packet {
        Packet link;
        int identity, datum;
        final boolean isWork;
        final int[] data = new int[DATA];

        Packet(Packet link, int identity, boolean isWork) {
            this.link = link;
            this.identity = identity;
            this.isWork = isWork;
        }

        static Packet chain(int n, int identity, boolean isWork) {
            Packet first = null;
            for (int i = 0; i < n; i++) first = new Packet(first, identity, isWork);
            return first;
        }

        Packet appendTo(Packet queue) {
            link = null;
            if (queue == null) return this;
            Packet last = queue;
            while (last.link != null) last = last.link;
            last.link = this;
            return queue;
        }
    }

    static abstract sealed class Task permits Idler, Worker, Handler, Device {
        final Task link;
        final int identity, priority;
        Packet input;
        boolean pending, waiting, holding;

        Task(Task link, int identity, Packet input) {
            this.link = link;
            this.identity = identity;
            this.priority = identity * 1000;
            this.input = input;
            pending = input != null;
            waiting = identity != IDLER;
        }

        /** What it does when it runs, with the packet it was given if it was
         *  waiting for one. The result is the task to go on with. */
        abstract Task run(Kernel k, Packet packet);

        /** A number that tells what the task has seen. */
        int seen() { return 0; }
    }

    static final class Kernel {
        final Task[] tasks = new Task[6];
        Task current;
        int queued, held;

        Task await() {
            current.waiting = true;
            return current;
        }

        Task hold() {
            held++;
            current.holding = true;
            return current.link;
        }

        Task release(int identity) {
            Task t = tasks[identity];
            t.holding = false;
            return t.priority > current.priority ? t : current;
        }

        Task queue(Packet packet) {
            Task t = tasks[packet.identity];
            queued++;
            packet.link = null;
            packet.identity = current.identity;
            if (t.input != null) {
                packet.appendTo(t.input);
                return current;
            }
            t.input = packet;
            t.pending = true;
            return t.priority > current.priority ? t : current;
        }

        void run() {
            current = tasks[DEVICE_B];
            while (current != null) {
                Task t = current;
                if (t.holding || (t.waiting && !t.pending)) {
                    current = t.link;
                    continue;
                }
                Packet packet = null;
                if (t.waiting) {
                    packet = t.input;
                    t.input = packet.link;
                    packet.link = null;
                    t.pending = t.input != null;
                    t.waiting = false;
                }
                current = t.run(this, packet);
            }
        }
    }

    static final class Idler extends Task {
        int count = 10000, control = 1;

        Idler() { super(null, IDLER, null); }

        @Override Task run(Kernel k, Packet packet) {
            if (--count == 0) return k.hold();
            if ((control & 1) == 0) {
                control /= 2;
                return k.release(DEVICE_A);
            }
            control = control / 2 ^ 53256;
            return k.release(DEVICE_B);
        }
    }

    static final class Worker extends Task {
        int to = HANDLER_A, letter;

        Worker(Task link) { super(link, WORKER, Packet.chain(2, WORKER, true)); }

        @Override int seen() { return letter; }

        @Override Task run(Kernel k, Packet packet) {
            if (packet == null) return k.await();
            to = to == HANDLER_A ? HANDLER_B : HANDLER_A;
            packet.identity = to;
            packet.datum = 0;
            for (int i = 0; i < DATA; i++) {
                letter = letter == 26 ? 1 : letter + 1;
                packet.data[i] = 64 + letter;
            }
            return k.queue(packet);
        }
    }

    static final class Handler extends Task {
        Packet works, devices;

        Handler(Task link, int identity, int device) { super(link, identity, Packet.chain(3, device, false)); }

        @Override Task run(Kernel k, Packet packet) {
            if (packet != null) {
                if (packet.isWork) works = packet.appendTo(works);
                else devices = packet.appendTo(devices);
            }
            Packet first = works;
            if (first == null) return k.await();
            int at = first.datum;
            if (at >= DATA) {
                works = first.link;
                return k.queue(first);
            }
            Packet device = devices;
            if (device == null) return k.await();
            devices = device.link;
            device.datum = first.data[at];
            first.datum = at + 1;
            return k.queue(device);
        }
    }

    static final class Device extends Task {
        Packet kept;
        int check;

        Device(Task link, int identity) { super(link, identity, null); }

        @Override int seen() { return check; }

        @Override Task run(Kernel k, Packet packet) {
            if (packet != null) {
                check = (check * 31 + packet.datum) % 1000003;
                kept = packet;
                return k.hold();
            }
            packet = kept;
            if (packet == null) return k.await();
            kept = null;
            return k.queue(packet);
        }
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 100;
        long queued = 0, held = 0, check = 0;
        for (int n = 0; n < size; n++) {
            Kernel k = new Kernel();
            Task[] t = k.tasks;
            t[IDLER] = new Idler();
            t[WORKER] = new Worker(t[IDLER]);
            t[HANDLER_A] = new Handler(t[WORKER], HANDLER_A, DEVICE_A);
            t[HANDLER_B] = new Handler(t[HANDLER_A], HANDLER_B, DEVICE_B);
            t[DEVICE_A] = new Device(t[HANDLER_B], DEVICE_A);
            t[DEVICE_B] = new Device(t[DEVICE_A], DEVICE_B);
            k.run();
            queued += k.queued;
            held += k.held;
            check = (check * 31 + t[DEVICE_A].seen() * 1000L + t[DEVICE_B].seen() + t[WORKER].seen()) % 1000000007;
        }
        System.out.println(queued + " " + held + " " + check);
    }
}

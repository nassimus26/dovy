// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Richards in C: main.dovy says what it is. A task holds a pointer to the
// function that runs it, as in Martin Richards' own version.

#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

enum { IDLER, WORKER, HANDLER_A, HANDLER_B, DEVICE_A, DEVICE_B, TASKS };
enum { DEVICE_PACKET, WORK_PACKET };
enum { DATA = 4 };

typedef struct Packet {
    struct Packet *link;
    int identity, kind, datum;
    int data[DATA];
} Packet;

typedef struct Task Task;
typedef struct Scheduler Scheduler;
struct Task {
    Task *link;
    Task *(*run)(Scheduler *s, Task *self, Packet *work);
    int identity, priority;
    bool pending, waiting, holding;
    Packet *input;
    // What each kind of task keeps.
    Packet *work, *device;
    int count, control;
};

struct Scheduler {
    Task tasks[TASKS];
    Task *current;
    long queued, held;
};

static Packet *append(Packet *packet, Packet *queue) {
    packet->link = NULL;
    if (!queue) return packet;
    Packet *p = queue;
    while (p->link) p = p->link;
    p->link = packet;
    return queue;
}

static Task *wait(Scheduler *s) {
    s->current->waiting = true;
    return s->current;
}

static Task *hold(Scheduler *s) {
    s->held++;
    s->current->holding = true;
    return s->current->link;
}

static Task *release(Scheduler *s, int identity) {
    Task *t = &s->tasks[identity];
    t->holding = false;
    return t->priority > s->current->priority ? t : s->current;
}

static Task *queue(Scheduler *s, Packet *packet) {
    Task *t = &s->tasks[packet->identity];
    s->queued++;
    packet->link = NULL;
    packet->identity = s->current->identity;
    if (t->input) {
        t->input = append(packet, t->input);
        return s->current;
    }
    t->input = packet;
    t->pending = true;
    return t->priority > s->current->priority ? t : s->current;
}

static Task *run_idler(Scheduler *s, Task *t, Packet *work) {
    (void)work;
    if (--t->count == 0) return hold(s);
    if ((t->control & 1) == 0) {
        t->control /= 2;
        return release(s, DEVICE_A);
    }
    t->control = t->control / 2 ^ 53256;
    return release(s, DEVICE_B);
}

static Task *run_worker(Scheduler *s, Task *t, Packet *work) {
    if (!work) return wait(s);
    t->control = t->control == HANDLER_A ? HANDLER_B : HANDLER_A;
    work->identity = t->control;
    work->datum = 0;
    for (int i = 0; i < DATA; i++) {
        t->count = t->count == 26 ? 1 : t->count + 1;
        work->data[i] = 'A' + t->count - 1;
    }
    return queue(s, work);
}

static Task *run_handler(Scheduler *s, Task *t, Packet *work) {
    if (work) {
        if (work->kind == WORK_PACKET) t->work = append(work, t->work);
        else t->device = append(work, t->device);
    }
    Packet *first = t->work;
    if (!first) return wait(s);
    int at = first->datum;
    if (at >= DATA) {
        t->work = first->link;
        return queue(s, first);
    }
    Packet *device = t->device;
    if (!device) return wait(s);
    t->device = device->link;
    device->datum = first->data[at];
    first->datum = at + 1;
    return queue(s, device);
}

static Task *run_device(Scheduler *s, Task *t, Packet *work) {
    if (work) {
        t->control = (t->control * 31 + work->datum) % 1000003;
        t->work = work;
        return hold(s);
    }
    work = t->work;
    if (!work) return wait(s);
    t->work = NULL;
    return queue(s, work);
}

static Packet *packets(int n, int identity, int kind) {
    Packet *link = NULL;
    while (n-- > 0) {
        Packet *p = calloc(1, sizeof(Packet));
        if (!p) exit(1);
        p->link = link;
        p->identity = identity;
        p->kind = kind;
        link = p;
    }
    return link;
}

static void drop(Packet *p) {
    while (p) {
        Packet *next = p->link;
        free(p);
        p = next;
    }
}

int main(int argc, char **argv) {
    long size = argc > 1 ? atol(argv[1]) : 100, queued = 0, held = 0, check = 0;
    for (long n = 0; n < size; n++) {
        Scheduler s = {.tasks = {
            {.run = run_idler, .control = 1, .count = 10000},
            {.run = run_worker, .control = HANDLER_A, .input = packets(2, WORKER, WORK_PACKET)},
            {.run = run_handler, .input = packets(3, DEVICE_A, DEVICE_PACKET)},
            {.run = run_handler, .input = packets(3, DEVICE_B, DEVICE_PACKET)},
            {.run = run_device},
            {.run = run_device},
        }};
        for (int i = 0; i < TASKS; i++) {
            Task *t = &s.tasks[i];
            t->link = i > 0 ? t - 1 : NULL;
            t->identity = i;
            t->priority = i * 1000;
            t->pending = t->input != NULL;
            t->waiting = i != IDLER;
        }
        s.current = &s.tasks[DEVICE_B];
        while (s.current) {
            Task *t = s.current;
            if (t->holding || (!t->pending && t->waiting)) {
                s.current = t->link;
                continue;
            }
            Packet *work = NULL;
            if (t->waiting) {
                work = t->input;
                t->input = work->link;
                work->link = NULL;
                t->pending = t->input != NULL;
                t->waiting = false;
            }
            s.current = t->run(&s, t, work);
        }
        queued += s.queued;
        held += s.held;
        check = (check * 31 + s.tasks[DEVICE_A].control * 1000L + s.tasks[DEVICE_B].control + s.tasks[WORKER].count) % 1000000007;
        for (int i = 0; i < TASKS; i++) {
            drop(s.tasks[i].input);
            drop(s.tasks[i].work);
            drop(s.tasks[i].device);
        }
    }
    printf("%ld %ld %ld\n", queued, held, check);
}

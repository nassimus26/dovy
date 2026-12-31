// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Richards in Go: main.dovy says what it is. What a task does is behind an
// interface, and packets link to one another by pointers.

package main

import (
	"fmt"
	"os"
	"strconv"
)

const (
	idler = iota
	worker
	handlerA
	handlerB
	deviceA
	deviceB
	tasks
)
const dataSize = 4

type packet struct {
	link     *packet
	identity int
	isWork   bool
	datum    int
	data     [dataSize]int
}

func appendTo(p, queue *packet) *packet {
	p.link = nil
	if queue == nil {
		return p
	}
	last := queue
	for last.link != nil {
		last = last.link
	}
	last.link = p
	return queue
}

// What a task does when it runs, with the packet it was given if it was
// waiting for one. The result is the task to go on with.
type work interface {
	run(k *kernel, p *packet) *task
	// A number that tells what the task has seen.
	seen() int
}

type task struct {
	link                      *task
	input                     *packet
	work                      work
	identity, priority        int
	pending, waiting, holding bool
}

type kernel struct {
	tasks        [tasks]task
	current      *task
	queued, held int
}

func (k *kernel) wait() *task {
	k.current.waiting = true
	return k.current
}

func (k *kernel) hold() *task {
	k.held++
	k.current.holding = true
	return k.current.link
}

func (k *kernel) release(identity int) *task {
	t := &k.tasks[identity]
	t.holding = false
	if t.priority > k.current.priority {
		return t
	}
	return k.current
}

func (k *kernel) queue(p *packet) *task {
	t := &k.tasks[p.identity]
	k.queued++
	p.link = nil
	p.identity = k.current.identity
	if t.input != nil {
		appendTo(p, t.input)
		return k.current
	}
	t.input = p
	t.pending = true
	if t.priority > k.current.priority {
		return t
	}
	return k.current
}

func (k *kernel) run() {
	k.current = &k.tasks[deviceB]
	for k.current != nil {
		t := k.current
		if t.holding || (t.waiting && !t.pending) {
			k.current = t.link
			continue
		}
		var p *packet
		if t.waiting {
			p = t.input
			t.input = p.link
			p.link = nil
			t.pending = t.input != nil
			t.waiting = false
		}
		k.current = t.work.run(k, p)
	}
}

type idlerWork struct{ count, control int }

func (w *idlerWork) seen() int { return 0 }

func (w *idlerWork) run(k *kernel, _ *packet) *task {
	w.count--
	if w.count == 0 {
		return k.hold()
	}
	if w.control&1 == 0 {
		w.control /= 2
		return k.release(deviceA)
	}
	w.control = w.control/2 ^ 53256
	return k.release(deviceB)
}

type workerWork struct{ to, letter int }

func (w *workerWork) seen() int { return w.letter }

func (w *workerWork) run(k *kernel, p *packet) *task {
	if p == nil {
		return k.wait()
	}
	if w.to == handlerA {
		w.to = handlerB
	} else {
		w.to = handlerA
	}
	p.identity = w.to
	p.datum = 0
	for i := range p.data {
		if w.letter == 26 {
			w.letter = 0
		}
		w.letter++
		p.data[i] = 64 + w.letter
	}
	return k.queue(p)
}

type handlerWork struct{ works, devices *packet }

func (w *handlerWork) seen() int { return 0 }

func (w *handlerWork) run(k *kernel, p *packet) *task {
	if p != nil {
		if p.isWork {
			w.works = appendTo(p, w.works)
		} else {
			w.devices = appendTo(p, w.devices)
		}
	}
	first := w.works
	if first == nil {
		return k.wait()
	}
	at := first.datum
	if at >= dataSize {
		w.works = first.link
		return k.queue(first)
	}
	device := w.devices
	if device == nil {
		return k.wait()
	}
	w.devices = device.link
	device.datum = first.data[at]
	first.datum = at + 1
	return k.queue(device)
}

type deviceWork struct {
	kept  *packet
	check int
}

func (w *deviceWork) seen() int { return w.check }

func (w *deviceWork) run(k *kernel, p *packet) *task {
	if p != nil {
		w.check = (w.check*31 + p.datum) % 1000003
		w.kept = p
		return k.hold()
	}
	if p = w.kept; p == nil {
		return k.wait()
	}
	w.kept = nil
	return k.queue(p)
}

func packets(n, identity int, isWork bool) *packet {
	var first *packet
	for range n {
		first = &packet{link: first, identity: identity, isWork: isWork}
	}
	return first
}

func main() {
	size := 100
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	queued, held, check := 0, 0, 0
	for range size {
		k := &kernel{}
		works := [tasks]work{&idlerWork{10000, 1}, &workerWork{to: handlerA}, &handlerWork{}, &handlerWork{}, &deviceWork{}, &deviceWork{}}
		inputs := [tasks]*packet{nil, packets(2, worker, true), packets(3, deviceA, false), packets(3, deviceB, false), nil, nil}
		for i := range k.tasks {
			t := &k.tasks[i]
			*t = task{input: inputs[i], work: works[i], identity: i, priority: i * 1000, pending: inputs[i] != nil, waiting: i != idler}
			if i > 0 {
				t.link = &k.tasks[i-1]
			}
		}
		k.run()
		queued += k.queued
		held += k.held
		check = (check*31 + works[deviceA].seen()*1000 + works[deviceB].seen() + works[worker].seen()) % 1000000007
	}
	fmt.Println(queued, held, check)
}

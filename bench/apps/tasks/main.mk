// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tasks in Mk, written as main.dovy is: SIZE tasks, one per job, each
// computing the Collatz length of its number and sending it on a bounded
// channel of 1024, while the main task receives every result. A spawner
// task starts the jobs in a scope of its own.

Collatz(start: int): int {
    var n := start
    var steps := 0
    for n != 1 {
        n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 }
        steps += 1
    }
    return steps
}

Job(io: Io, results: &Chan[int], n: int) {
    results.Send(io, Collatz(n)) else {
        return
    }
}

Spawn(io: Io, results: &Chan[int], size: int) {
    scope s := io.Scope() {
        for i in 0..size {
            s.go Job(io, results, i + 1)
        }
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.heap.Alloc()
    results := try Chan[int].New(a, 1024)
    defer results.Free(a)
    var total := 0
    var longest := 0
    scope s := sys.io.Scope() {
        s.go Spawn(sys.io, &results, size)
        for _ in 0..size {
            steps := results.Recv(sys.io) else {
                break
            }
            total += steps
            if steps > longest {
                longest = steps
            }
        }
    }
    try sys.Print("{total} {longest}\n", (total, longest))
}

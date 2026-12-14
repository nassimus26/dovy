// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Channels in Mk: a producer, four stages and the main task joined by
// bounded channels of 64, each stage a task of one scope, as main.go
// joins goroutines.

Stage(io: Io, input: &Chan[int], output: &Chan[int]) {
    for {
        v := input.Recv(io) else {
            break
        }
        output.Send(io, v + 1) else {
            break
        }
    }
    output.Close()
}

Produce(io: Io, out: &Chan[int], n: int) {
    for i in 0..n {
        out.Send(io, i) else {
            return
        }
    }
    out.Close()
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.heap.Alloc()
    c0 := try Chan[int].New(a, 64)
    defer c0.Free(a)
    c1 := try Chan[int].New(a, 64)
    defer c1.Free(a)
    c2 := try Chan[int].New(a, 64)
    defer c2.Free(a)
    c3 := try Chan[int].New(a, 64)
    defer c3.Free(a)
    c4 := try Chan[int].New(a, 64)
    defer c4.Free(a)
    var sum := 0
    scope s := sys.io.Scope() {
        s.go Stage(sys.io, &c0, &c1)
        s.go Stage(sys.io, &c1, &c2)
        s.go Stage(sys.io, &c2, &c3)
        s.go Stage(sys.io, &c3, &c4)
        s.go Produce(sys.io, &c0, size)
        for {
            v := c4.Recv(sys.io) else {
                break
            }
            sum += v
        }
    }
    try sys.Print("{sum}\n", (sum))
}

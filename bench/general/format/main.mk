// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Format in Mk, written as reference.c is: format a line, find its field,
// parse it back.

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    var scratch := try Arena.New(sys.heap)
    defer scratch.Free()
    var total := 0
    var bytes := 0
    for i in 0..size {
        line := try scratch.Fmt("item-{i}:{v}", (i, v: i * 7 % 1000))
        bytes += line.Len()
        if p := line.SplitOnce(":") {
            total += Cast[int](try p.after.ParseInt())
        }
        scratch.Reset()
    }
    try sys.Print("{total} {bytes}\n", (total, bytes))
}

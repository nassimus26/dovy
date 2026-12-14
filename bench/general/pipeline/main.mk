// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Pipeline in Mk: Mk has no map/filter/fold chains, so the same steps
// are a loop, as the language guide writes them.

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    xs := try sys.arena.Slice[int](size)
    var x := 1
    for i in 0..size {
        x = x * 48271 % 2147483647
        xs[i] = x % 100000
    }
    var result := 0
    for round in 1..11 {
        var r := 0
        for v0 in xs {
            v := v0 * round + 1
            if v % 2 == 0 {
                r = (r + v / 2) % 1000000007
            }
        }
        result = (result + r) % 1000000007
    }
    try sys.Print("{result}\n", (result))
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The sum of a slice of i64 in Mk: additions that wrap (`+%`), as those of C
// do, so that the loop is compiled to vectors.

Total(xs: []i64): i64 {
    var sum: i64 = 0
    for x in xs {
        sum +%= x
    }
    return sum
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    xs := try sys.arena.Slice[i64](n)
    for i in 0..n {
        xs[i] = Cast[i64](i % 1000 - 500)
    }
    var all: i64 = 0
    for k in 0..500 {
        all += Total(xs[..]) + Cast[i64](k)
    }
    try sys.Print("{all}\n", (all,))
}

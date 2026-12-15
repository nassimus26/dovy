// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Dot product in Mk, written as reference.c is.

Dot(a: []f64, b: []f64): f64 {
    var sum := 0.0
    for i in 0..a.Len() {
        sum += a[i] * b[i]
    }
    return sum
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := try sys.arena.Slice[f64](n)
    b := try sys.arena.Slice[f64](n)
    for i in 0..n {
        a[i] = Cast[f64](i % 7) * 0.5
        b[i] = Cast[f64](i % 5) * 0.25
    }
    var total := 0.0
    for _ in 0..200 {
        total += Dot(a[..], b[..])
    }
    try sys.Print("{total}\n", (total))
}

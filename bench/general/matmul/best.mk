// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in Mk at its best: four turns of the middle loop at once, four
// columns at a time.
import std.simd

type V = simd.Vec[f64, 4]

// Four rows of `b` at a time, so that a row of `c` is read and written once
// for the four.
AddRows(c: mut []f64, x: [4]f64, b: []f64) {
    n := c.Len()
    x0 := V.Splat(x[0])
    x1 := V.Splat(x[1])
    x2 := V.Splat(x[2])
    x3 := V.Splat(x[3])
    b0 := b[0..n]
    b1 := b[n..2 * n]
    b2 := b[2 * n..3 * n]
    b3 := b[3 * n..4 * n]
    var j := 0
    for j + 4 <= n {
        two := V.FromSlice(c[..], j) + x0 * V.FromSlice(b0, j) + x1 * V.FromSlice(b1, j)
        (two + x2 * V.FromSlice(b2, j) + x3 * V.FromSlice(b3, j)).CopyTo(c, j)
        j += 4
    }
    for j < n {
        c[j] = c[j] + x[0] * b0[j] + x[1] * b1[j] + x[2] * b2[j] + x[3] * b3[j]
        j += 1
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 20 }
    a := try sys.arena.Slice[f64](n * n)
    b := try sys.arena.Slice[f64](n * n)
    c := try sys.arena.Slice[f64](n * n)
    for i in 0..n * n {
        a[i] = Cast[f64](i % 7 + 1)
        b[i] = Cast[f64](i % 5 - 1)
    }
    for i in 0..n {
        var k := 0
        for k + 4 <= n {
            at := i * n + k
            AddRows(mut c[i * n..(i + 1) * n], [a[at], a[at + 1], a[at + 2], a[at + 3]], b[k * n..(k + 4) * n])
            k += 4
        }
        for k < n {
            x := a[i * n + k]
            for j in 0..n {
                c[i * n + j] = c[i * n + j] + x * b[k * n + j]
            }
            k += 1
        }
    }
    var sum := 0.0
    var trace := 0.0
    for i in 0..n * n {
        sum += c[i]
    }
    for i in 0..n {
        trace += c[i * n + i]
    }
    try sys.Print("{s} {t}\n", (s: Cast[i64](sum), t: Cast[i64](trace)))
}

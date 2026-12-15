// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Matrix product in Mk, written as reference.c is: one flat array per
// matrix, the i-k-j loop order.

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
        for k in 0..n {
            x := a[i * n + k]
            for j in 0..n {
                c[i * n + j] = c[i * n + j] + x * b[k * n + j]
            }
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

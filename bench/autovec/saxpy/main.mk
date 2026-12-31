// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// y = a * x + y over f32, 200 times over, in Mk: a plain loop over two slices
// of the same length.

Saxpy(a: f32, x: []f32, y: mut []f32) {
    n := y.Len()
    xs := x[0..n]
    for i in 0..n {
        y[i] = a * xs[i] + y[i]
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    x := try sys.arena.Slice[f32](n)
    y := try sys.arena.Slice[f32](n)
    for i in 0..n {
        x[i] = Cast[f32](i % 13) * 0.25
        y[i] = Cast[f32](i % 7)
    }
    for k in 0..200 {
        Saxpy(if k % 2 == 0 { 0.5 } else { -0.5 }, x[..], y)
    }
    var sum := 0.0
    for v in y {
        sum += f64(v)
    }
    try sys.Print("{sum}\n", (sum,))
}

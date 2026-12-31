// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// simd-clamp in Mk at its best: a plain loop over the slice, 200 times over,
// which the compiler turns into vectors.

ClampAll(xs: mut []f32, lo: f32, hi: f32) {
    for i in 0..xs.Len() {
        x := xs[i]
        low := if x < lo { lo } else { x }
        xs[i] = if low > hi { hi } else { low }
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    xs := try sys.arena.Slice[f32](n)
    for i in 0..n {
        xs[i] = Cast[f32](i % 23) - 11.0
    }
    var total := 0.0
    for k in 0..200 {
        bound := Cast[f32](10 - k % 10)
        ClampAll(xs, -bound, bound)
        total += f64(xs[k % n])
    }
    var sum := 0.0
    for x in xs {
        sum += f64(x)
    }
    try sys.Print("{total}\n{sum}\n", (total, sum))
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in Mk at its best: four columns of a row at a time.
import std.math
import std.simd

type V = simd.Vec[f64, 4]

Multiply[const transposed: bool](v: []f64, out: mut []f64) {
    one := V.Splat(1.0)
    half := V.Splat(0.5)
    four := V.Splat(4.0)
    n := v.Len()
    for i in 0..n {
        row := V.Splat(Cast[f64](i))
        var column := V.FromArray([0.0, 1.0, 2.0, 3.0])
        var sum := V.Zero()
        var j := 0
        for j + 4 <= n {
            d := row + column
            a := d * (d + one) * half + (if transposed { column } else { row }) + one
            sum = sum + V.FromSlice(v, j) / a
            column = column + four
            j += 4
        }
        var total := sum.ReduceSum()
        for j < n {
            total += v[j] / Cast[f64]((i + j) * (i + j + 1) / 2 + (if transposed { j } else { i }) + 1)
            j += 1
        }
        out[i] = total
    }
}

TimesAtA(v: []f64, out: mut []f64, tmp: mut []f64) {
    Multiply[false](v, tmp)
    Multiply[true](tmp[..], out)
}

export Main(sys: &System): OutOfMemory|WriteError!void {
    var n := 100
    if sys.args.Len() > 1 {
        n = int(sys.args[1].ParseInt() else { 100 })
    }
    u := try sys.arena.Slice[f64](n)
    v := try sys.arena.Slice[f64](n)
    tmp := try sys.arena.Slice[f64](n)
    for i in 0..n {
        u[i] = 1.0
    }
    for _ in 0..10 {
        TimesAtA(u[..], v, tmp)
        TimesAtA(v[..], u, tmp)
    }
    var vbv := 0.0
    var vv := 0.0
    for i in 0..n {
        vbv = vbv + u[i] * v[i]
        vv = vv + v[i] * v[i]
    }
    norm := math.Sqrt(vbv / vv)
    try sys.Print("{norm}\n", (norm,))
}

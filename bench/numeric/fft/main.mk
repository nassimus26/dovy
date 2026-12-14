// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Radix-2 FFT in Mk, written as reference.c is: the same twiddles, built
// by halving angles, and the same rounds.
import std.math

const Rounds = 5

Fft(re: mut []f64, im: mut []f64, wr: []f64, wi: []f64, inverse: bool) {
    n := re.Len()
    var j := 0
    for i in 1..n {
        var bit := n / 2
        for j & bit != 0 {
            j ^= bit
            bit /= 2
        }
        j |= bit
        if i < j {
            tr := re[i]
            re[i] = re[j]
            re[j] = tr
            ti := im[i]
            im[i] = im[j]
            im[j] = ti
        }
    }
    sign := if inverse { -1.0 } else { 1.0 }
    var size := 2
    for size <= n {
        half := size / 2
        step := n / size
        var start := 0
        for start < n {
            for k in 0..half {
                a := start + k
                b := a + half
                c := wr[k * step]
                s := sign * wi[k * step]
                tr := re[b] * c - im[b] * s
                ti := re[b] * s + im[b] * c
                re[b] = re[a] - tr
                im[b] = im[a] - ti
                re[a] = re[a] + tr
                im[a] = im[a] + ti
            }
            start += size
        }
        size *= 2
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1024 }
    re := try sys.arena.Slice[f64](n)
    im := try sys.arena.Slice[f64](n)
    var x := 1
    for k in 0..n {
        x = x * 48271 % 2147483647
        re[k] = Cast[f64](x % 2001 - 1000) / 1000.0
    }
    var c := -1.0
    var s := 0.0
    var m := 2
    for m < n {
        half := math.Sqrt((1.0 + c) / 2.0)
        s = if m == 2 { 1.0 } else { s / (2.0 * half) }
        c = half
        m *= 2
    }
    wr := try sys.arena.Slice[f64](n / 2)
    wi := try sys.arena.Slice[f64](n / 2)
    var r := 1.0
    var i := 0.0
    for k in 0..n / 2 {
        wr[k] = r
        wi[k] = i
        next := r * c + i * s
        i = i * c - r * s
        r = next
    }
    scale := 1.0 / Cast[f64](n)
    for _ in 0..Rounds {
        Fft(re, im, wr[..], wi[..], false)
        Fft(re, im, wr[..], wi[..], true)
        for k in 0..n {
            re[k] *= scale
            im[k] *= scale
        }
    }
    Fft(re, im, wr[..], wi[..], false)
    var energy := 0.0
    for k in 0..n {
        energy += re[k] * re[k] + im[k] * im[k]
    }
    try sys.Print("{energy} {a} {b}\n", (energy, a: re[1], b: im[1]))
}

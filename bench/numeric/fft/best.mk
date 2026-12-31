// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in Mk at its best: the same radix-2 passes, the factors of each pass
// side by side, so that four butterflies are done at a time.
import std.math
import std.simd

const Rounds = 5

type V = simd.Vec[f64, 4]

Butterflies(ra: mut []f64, ia: mut []f64, rb: mut []f64, ib: mut []f64, wr: []f64, wi: []f64, sign: f64) {
    half := ra.Len()
    signs := V.Splat(sign)
    var k := 0
    for k + 4 <= half {
        c := V.FromSlice(wr, k)
        s := signs * V.FromSlice(wi, k)
        r := V.FromSlice(rb[..], k)
        i := V.FromSlice(ib[..], k)
        tr := r * c - i * s
        ti := r * s + i * c
        pr := V.FromSlice(ra[..], k)
        pi := V.FromSlice(ia[..], k)
        (pr - tr).CopyTo(rb, k)
        (pi - ti).CopyTo(ib, k)
        (pr + tr).CopyTo(ra, k)
        (pi + ti).CopyTo(ia, k)
        k += 4
    }
    for k < half {
        c := wr[k]
        s := sign * wi[k]
        tr := rb[k] * c - ib[k] * s
        ti := rb[k] * s + ib[k] * c
        rb[k] = ra[k] - tr
        ib[k] = ia[k] - ti
        ra[k] += tr
        ia[k] += ti
        k += 1
    }
}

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
    var half := 1
    for half < n {
        var start := 0
        for start < n {
            (left: ra, right: rb) := (mut re[start..start + 2 * half]).SplitAt(half)
            (left: ia, right: ib) := (mut im[start..start + 2 * half]).SplitAt(half)
            Butterflies(ra, ia, rb, ib, wr[half..2 * half], wi[half..2 * half], sign)
            start += 2 * half
        }
        half *= 2
    }
}

// The factors of the pass over `half` places, at `half` and after it.
Passes(a: &Arena, w: []f64, n: int): OutOfMemory!mut []f64 {
    out := try a.Slice[f64](n)
    var half := n / 2
    for half >= 1 {
        for k in 0..half {
            out[half + k] = w[k * (n / 2 / half)]
        }
        half /= 2
    }
    return out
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
    pr := try Passes(sys.arena, wr[..], n)
    pi := try Passes(sys.arena, wi[..], n)
    scale := 1.0 / Cast[f64](n)
    for _ in 0..Rounds {
        Fft(re, im, pr[..], pi[..], false)
        Fft(re, im, pr[..], pi[..], true)
        for k in 0..n {
            re[k] *= scale
            im[k] *= scale
        }
    }
    Fft(re, im, pr[..], pi[..], false)
    var energy := 0.0
    for k in 0..n {
        energy += re[k] * re[k] + im[k] * im[k]
    }
    try sys.Print("{energy} {a} {b}\n", (energy, a: re[1], b: im[1]))
}

// spectral-norm in Mk, written as main.dovy and reference.c are.
import std.math

A(i: int, j: int): f64 {
    return 1.0 / Cast[f64]((i + j) * (i + j + 1) / 2 + i + 1)
}

Times(v: []f64, out: mut []f64) {
    n := v.Len()
    for i in 0..n {
        var sum := 0.0
        for j in 0..n {
            sum = sum + A(i, j) * v[j]
        }
        out[i] = sum
    }
}

TimesTransposed(v: []f64, out: mut []f64) {
    n := v.Len()
    for i in 0..n {
        var sum := 0.0
        for j in 0..n {
            sum = sum + A(j, i) * v[j]
        }
        out[i] = sum
    }
}

TimesAtA(v: []f64, out: mut []f64, tmp: mut []f64) {
    Times(v, tmp)
    TimesTransposed(tmp[..], out)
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

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Monte Carlo estimate of pi in Mk, written as reference.c is: the same
// Lehmer generator.
import std.math

export Main(sys: &System): ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    var x := 1
    var inside := 0
    var under := 0
    var distance := 0.0
    for _ in 0..size {
        x = x * 48271 % 2147483647
        u := Cast[f64](x) / 2147483647.0
        x = x * 48271 % 2147483647
        v := Cast[f64](x) / 2147483647.0
        d2 := u * u + v * v
        if d2 < 1.0 {
            inside += 1
            distance += math.Sqrt(d2)
        }
        if v < u * u {
            under += 1
        }
    }
    pi := 4.0 * Cast[f64](inside) / Cast[f64](size)
    try sys.Print("{inside} {pi} {distance} {under}\n", (inside, pi, distance, under))
}

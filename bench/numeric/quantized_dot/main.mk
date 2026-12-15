// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Dot product of quantized bytes in Mk, written as reference.c is: i8
// values multiplied into an i32 sum.

Dot(a: []i8, b: []i8): i64 {
    var sum: i32 = 0
    for i in 0..a.Len() {
        sum +%= i32(a[i]) * i32(b[i])
    }
    return i64(sum)
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := try sys.arena.Slice[i8](n)
    b := try sys.arena.Slice[i8](n)
    for i in 0..n {
        a[i] = Cast[i8](i % 251 - 125)
        b[i] = Cast[i8](i % 241 - 120)
    }
    var total: i64 = 0
    for _ in 0..1000 {
        total += Dot(a[..], b[..])
    }
    try sys.Print("{total}\n", (total))
}

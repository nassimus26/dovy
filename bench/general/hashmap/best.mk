// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in Mk at its best: the standard library's Map, made large enough
// for every key of the range, which is known.

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    range := size / 2 + 1
    var m := try Map[int, int].WithCapacity(sys.arena, range)
    var x := 1
    for _ in 0..size {
        x = x * 48271 % 2147483647
        n := try m.Ensure(x % range, 0)
        *n += 1
    }
    var hits := 0
    var total := 0
    for k in 0..range {
        if c := m.Get(&k) {
            hits += 1
            total += *c * k % 1000
        }
    }
    try sys.Print("{len} {hits} {total}\n", (len: m.Len(), hits, total))
}

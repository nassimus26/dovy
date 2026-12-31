// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in Mk at its best: a base in a byte, and the standard
// library's Map made large enough from the start: there are no more k-mers
// than places in the sequence, nor than 4^k.
import std.math

const Wanted: [18]int = [2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3]
const Ks: [7]int = [1, 2, 3, 4, 6, 12, 18]

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    seq := try sys.arena.Slice[u8](size)
    var x := 1
    for i in 0..size {
        x = x * 48271 % 2147483647
        seq[i] = Cast[u8](x / 8 % 4)
    }
    for k in Ks {
        var scratch := try Arena.New(sys.heap)
        defer scratch.Free()
        var m := try Map[int, int].WithCapacity(&scratch, math.Min(size, 1 << (2 * k)))
        mask := (1 << (2 * k)) - 1
        var key := 0
        for i in 0..size {
            key = ((key << 2) | int(seq[i])) & mask
            if i >= k - 1 {
                n := try m.Ensure(key, 0)
                *n += 1
            }
        }
        var best := 0
        for (key: _, value) in m.Iter() {
            if *value > best {
                best = *value
            }
        }
        var t := 0
        for j in 0..k {
            t = (t << 2) | Wanted[j]
        }
        found := if c := m.Get(&t) { *c } else { 0 }
        try sys.Print("{k} {len} {best} {found}\n", (k, len: m.Len(), best, found))
    }
}

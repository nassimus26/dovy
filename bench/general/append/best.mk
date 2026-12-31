// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in Mk at its best: the pieces written straight into one growing text,
// and the sevens counted by the library's vectorized count.
import std.simd

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    var text := Text.New(sys.arena)
    var w := text.Writer()
    for i in 0..size {
        try Print(mut w, "x{i},", (i))
    }
    s := text.Str()
    sevens := simd.Count(s.AsBytes(), b'7')
    try sys.Print("{len} {sevens}\n", (len: s.Len(), sevens))
}

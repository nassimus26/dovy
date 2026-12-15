// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Append in Mk, written as reference.c is: a text grown piece by piece,
// then scanned byte by byte.

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    var text := Text.New(sys.arena)
    var w := text.Writer()
    for i in 0..size {
        try Print(mut w, "x{i},", (i))
    }
    s := text.Str()
    var sevens := 0
    for b in s.AsBytes() {
        if b == b'7' {
            sevens += 1
        }
    }
    try sys.Print("{len} {sevens}\n", (len: s.Len(), sevens))
}

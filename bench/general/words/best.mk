// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in Mk at its best: every word a view of the text, in the list and in
// the map, and the upper-case copy of a word on the stack.
import std.simd

const Syllables: [12]str = ["ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu"]

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    var text := Text.New(a)
    var x := 1
    for _ in 0..size {
        x = x * 48271 % 2147483647
        parts := 1 + x % 3
        var y := x
        for _ in 0..parts {
            try text.Push(Syllables[y % 12])
            y /= 12
        }
        try text.PushChar(' ')
    }
    all := text.Done()
    trimmed := all[0..all.Len() - 1]
    var words := List[str].New(a)
    for w in trimmed.Split(" ") {
        try words.Push(w)
    }
    var counts := Map[str, int].New(a)
    for w in &words {
        n := try counts.Ensure(*w, 0)
        *n += 1
    }
    var best := 0
    var once := 0
    for (key, value) in counts.Iter() {
        if *value > best {
            best = *value
        }
        if *value == 1 {
            once += key.Len()
        }
    }
    // No word is longer than 6 letters.
    var small: [8]u8 = [0; 8]
    var upper := 0
    for w in &words {
        n := simd.AsciiCasePrefix[true](mut small[..], w.AsBytes())
        if n >= 2 && small[0] == b'K' && small[1] == b'A' {
            upper += 1
        }
    }
    try sys.Print("{wn} {ml} {best} {once} {upper}\n", (wn: words.Len(), ml: counts.Len(), best, once, upper))
}

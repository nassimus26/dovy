// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Words in Mk, written as reference.c is: a text built from syllables,
// split into words of their own, counted in a map, then upper-cased.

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
    all := text.Str()
    trimmed := all[0..all.Len() - 1]
    var words := List[str].New(a)
    for w in trimmed.Split(" ") {
        try words.Push(try a.Dup(w))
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
    var scratch := try Arena.New(sys.heap)
    defer scratch.Free()
    var upper := 0
    for w in &words {
        u := try w.ToUpper(&scratch)
        if u.StartsWith("KA") {
            upper += 1
        }
        scratch.Reset()
    }
    try sys.Print("{wn} {ml} {best} {once} {upper}\n", (wn: words.Len(), ml: counts.Len(), best, once, upper))
}

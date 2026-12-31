// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in Mk at its best: an enum with its numbers inside, the shapes
// themselves in one list, and a match.

enum Shape {
    Circle(r: f64)
    Square(side: f64)
    Rect(w: f64, h: f64)
}

Area(s: &Shape): f64 {
    return match s {
        .Circle(r) { 3.141592653589793 * *r * *r }
        .Square(side) { *side * *side }
        .Rect(w, h) { *w * *h }
    }
}

Total(shapes: []Shape): f64 {
    var sum := 0.0
    for s in &shapes {
        sum += Area(s)
    }
    return sum
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    var shapes := List[Shape].New(a)
    var x := 1
    for _ in 0..size {
        x = x * 48271 % 2147483647
        d := Cast[f64](x % 100) / 10.0
        match x % 3 {
            0 { try shapes.Push(Shape.Circle(r: d)) }
            1 { try shapes.Push(Shape.Square(side: d)) }
            _ { try shapes.Push(Shape.Rect(w: d, h: d / 2.0)) }
        }
    }
    var sum := 0.0
    for _ in 0..10 {
        sum += Total(shapes[..])
    }
    try sys.Print("{sum}\n", (sum))
}

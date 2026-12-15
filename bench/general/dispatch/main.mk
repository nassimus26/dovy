// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Dynamic dispatch in Mk: shapes of three types behind one interface,
// boxed with dyn.Of, as main.rs boxes them behind a trait.
import std.dyn

interface Shape {
    Area(&self): f64
}

gen dyn.Of(Shape)

struct Circle {
    r: f64
}

struct Square {
    side: f64
}

struct Rect {
    w: f64
    h: f64
}

impl Shape for Circle {
    Area(&self): f64 {
        return 3.141592653589793 * self.r * self.r
    }
}

impl Shape for Square {
    Area(&self): f64 {
        return self.side * self.side
    }
}

impl Shape for Rect {
    Area(&self): f64 {
        return self.w * self.h
    }
}

Total(shapes: []ShapeDyn): f64 {
    var sum := 0.0
    for s in &shapes {
        sum += s.Area()
    }
    return sum
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    var shapes := List[ShapeDyn].New(a)
    var x := 1
    for _ in 0..size {
        x = x * 48271 % 2147483647
        d := Cast[f64](x % 100) / 10.0
        match x % 3 {
            0 { try shapes.Push(ShapeDyn.Of(try a.Put(Circle(r: d)))) }
            1 { try shapes.Push(ShapeDyn.Of(try a.Put(Square(side: d)))) }
            _ { try shapes.Push(ShapeDyn.Of(try a.Put(Rect(w: d, h: d / 2.0)))) }
        }
    }
    var sum := 0.0
    for _ in 0..10 {
        sum += Total(shapes[..])
    }
    try sys.Print("{sum}\n", (sum))
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in Rust at its best: the kinds of shape are the cases of an enum,
// so the Vec holds the shapes themselves.

#[derive(Clone, Copy)]
enum Shape {
    Circle(f64),
    Square(f64),
    Rect(f64, f64),
}

impl Shape {
    fn area(self) -> f64 {
        match self {
            Shape::Circle(r) => 3.141592653589793 * r * r,
            Shape::Square(side) => side * side,
            Shape::Rect(w, h) => w * h,
        }
    }
}

fn total(shapes: &[Shape]) -> f64 {
    shapes.iter().map(|s| s.area()).sum()
}

fn main() {
    let size: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut x: i64 = 1;
    let mut shapes = Vec::with_capacity(size);
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        let d = (x % 100) as f64 / 10.0;
        shapes.push(match x % 3 {
            0 => Shape::Circle(d),
            1 => Shape::Square(d),
            _ => Shape::Rect(d, d / 2.0),
        });
    }
    let mut sum = 0.0;
    for _ in 0..10 {
        sum += total(&shapes);
    }
    println!("{}", sum);
}

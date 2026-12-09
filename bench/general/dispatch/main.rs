// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in Rust, written as main.dovy is: boxed trait objects.

trait Shape {
    fn area(&self) -> f64;
}

struct Circle(f64);
struct Square(f64);
struct Rect(f64, f64);

impl Shape for Circle {
    fn area(&self) -> f64 { 3.141592653589793 * self.0 * self.0 }
}
impl Shape for Square {
    fn area(&self) -> f64 { self.0 * self.0 }
}
impl Shape for Rect {
    fn area(&self) -> f64 { self.0 * self.1 }
}

fn total(shapes: &[Box<dyn Shape>]) -> f64 {
    let mut sum = 0.0;
    for s in shapes {
        sum += s.area();
    }
    sum
}

fn main() {
    let size: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mut x: i64 = 1;
    let mut shapes: Vec<Box<dyn Shape>> = Vec::new();
    for _ in 0..size {
        x = x * 48271 % 2147483647;
        let d = (x % 100) as f64 / 10.0;
        shapes.push(match x % 3 {
            0 => Box::new(Circle(d)),
            1 => Box::new(Square(d)),
            _ => Box::new(Rect(d, d / 2.0)),
        });
    }
    let mut sum = 0.0;
    for _ in 0..10 {
        sum += total(&shapes);
    }
    println!("{}", sum);
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in JavaScript, written as main.dovy is: classes with one
// method.

class Circle { constructor(r) { this.r = r; } area() { return 3.141592653589793 * this.r * this.r; } }
class Square { constructor(side) { this.side = side; } area() { return this.side * this.side; } }
class Rect { constructor(w, h) { this.w = w; this.h = h; } area() { return this.w * this.h; } }

function total(shapes) {
  let sum = 0;
  for (const s of shapes) sum += s.area();
  return sum;
}

const size = process.argv.length > 2 ? Number(process.argv[2]) : 1000;
let x = 1;
const shapes = [];
for (let i = 0; i < size; i++) {
  x = (x * 48271) % 2147483647;
  const d = (x % 100) / 10.0;
  const k = x % 3;
  shapes.push(k === 0 ? new Circle(d) : k === 1 ? new Square(d) : new Rect(d, d / 2.0));
}
let sum = 0;
for (let k = 0; k < 10; k++) sum += total(shapes);
console.log(String(sum));

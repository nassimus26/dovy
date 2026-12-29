// A module with declarations beside it (`shapes.d.ts`).
import { round } from "./lib/round.js";

export const UNIT = "cm";
export const COUNTS = [1, 2, 3];

export function area(width, height = 1) {
  return round(width * height);
}

export function label(shape, options) {
  return `${shape.name}${options?.suffix ?? ""}${options?.bold ? "!" : ""}`;
}

export function total(...sizes) {
  return sizes.reduce((a, b) => a + b, 0);
}

export function each(items, f) {
  return Promise.all(items.map(f)).then((all) => all.join(","));
}

export function later(ms, ok) {
  return new Promise((go, stop) => setTimeout(() => (ok ? go({ ms, tags: ["a"] }) : stop(new Error("too late"))), ms));
}

export function find(name) {
  return name === "box" ? new Shape("box", [1, 2]) : null;
}

export function wrong() {
  return "text";
}

export function broken() {
  throw new TypeError("broken");
}

export function big(n) {
  return n * 2n;
}

export default class Shape {
  static made = 0;
  #sides;
  constructor(name, sides = []) {
    this.name = name;
    this.#sides = sides;
    this.onresize = null;
    Shape.made++;
  }
  static square(side) {
    return new Shape("square", [side, side]);
  }
  get sides() {
    return this.#sides;
  }
  resize(by) {
    this.#sides = this.#sides.map((s) => s * by);
    return this;
  }
  async measure() {
    await this.onresize?.(this.#sides.length, "sides");
    return this.#sides.reduce((a, b) => a * b, 1);
  }
}

export class Cube extends Shape {
  constructor(side) { super("cube", [side, side, side]); }
  volume() { return this.sides[0] * this.sides[1] * this.sides[2]; }
  show() { return this.volume() > 1; }
}
export const twice = (x) => (typeof x === "number" ? x * 2 : x + x);
export const print = (first, ...rest) => [first, ...rest].join("|");

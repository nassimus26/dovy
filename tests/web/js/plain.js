// A module without declarations.
export const VERSION = "1.2";
export const twice = (n) => n * 2;
export function join(sep, ...parts) {
  return parts.join(sep);
}
class Counter {
  constructor(start) {
    this.n = start;
  }
  next() {
    return ++this.n;
  }
}
export { Counter, twice as double };

import type { Options as Opts, Named } from "./types";

/** The unit of every size. */
export declare const UNIT: "cm";
export declare const COUNTS: readonly number[];
/**
 * The area of a rectangle.
 * @param width its width
 */
export declare function area(width: number, height?: number): number;
export declare function label(shape: Named, options?: Opts | null): string;
export declare function total(...sizes: number[]): number;
export declare function each(items: string[], f: (item: string, index: number) => string): Promise<string>;
export declare function later(ms: number, ok: boolean): Promise<{ ms: number } & { tags: string[] }>;
export declare function find(name: string): Shape | null;
export declare function wrong(): number;
export declare function broken(): void;
export declare function big(n: bigint): bigint;
/** A shape with sides. */
export default class Shape implements Named {
  static made: number;
  static square(side: number): Shape;
  constructor(name: string, sides?: number[]);
  name: string;
  readonly sides: number[];
  onresize: ((count: number, what: string) => void) | null;
  /** Makes it larger. */
  resize(by: number): this;
  measure(): Promise<number>;
  private secret: string;
}
export declare class Cube<T = unknown> extends Shape {
  constructor(side: number);
  volume(): number;
  show(): boolean;
}
export declare function twice(x: number): number;
export declare function twice(x: string, y?: boolean): string;
export declare function print(first: string, ...rest: string[]): string;

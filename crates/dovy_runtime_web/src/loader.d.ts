// Written by `dovy build --target wasm32-web`.

/** The functions the program exports (`@Export`). */
export interface Exports {
  // __DOVY_EXPORTS__
}

export interface Options {
  source?: string | URL | Response | BufferSource | WebAssembly.Module;
  imports?: Record<string, Function> | ((program: Program) => Record<string, Function>);
  write?: (fd: 1 | 2, line: string) => void;
  parks?: boolean;
}

export interface Program {
  status: number | null;
  readonly parks: boolean;
  readonly memory: Uint8Array;
  onexit?: (status: number) => void;
  /** Call an exported function, which may wait. */
  call<K extends keyof Exports>(name: K, ...args: Parameters<Exports[K]>): Promise<ReturnType<Exports[K]>>;
  /** Call one with a text, which it gets as a C string. */
  callText(name: keyof Exports, text: string): Promise<unknown>;
  /** The text at an address, which ends in a zero byte. */
  text(at: number): string;
}

export class DovyExit extends Error {
  status: number;
}

export function load(options?: Options): Promise<Program>;
export function start(options?: Options): Promise<Program>;

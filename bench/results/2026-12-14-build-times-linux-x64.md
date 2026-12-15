# Build times: the Dovy compiler against the Rust compiler, 2026-12-14

Shared cloud machine, 4 cores, Linux x86-64. `dovy` is the Rust-written compiler built with `cargo build --release`; `dovyc` is the Dovy-written compiler built by itself with `--release`. Times are wall-clock milliseconds of one cold `build` each (no build cache for either compiler), the same source, both linking with the same runtime library. Dev builds: `dovy` uses Cranelift, `dovyc` its own x86-64 code generator (no clang). Release builds: `dovy` runs LLVM through its C API, `dovyc` writes LLVM IR and runs `clang -O3` on it (the same objects byte for byte).

The compiler itself (`build compiler`, dev): `dovyc` 7.4 to 7.6 s, then 5.0 to 5.2 s on 2026-12-15 once import lookups were indexed by file and byte buffers copied with `memcpy` (9.1 s on the first run, with a cold file cache); `dovy` 8.9 to 9.1 s from cold, 3.3 to 3.9 s with its build cache (`compiler/target`). On 2026-12-15, with the checker's diagnostics added to `dovyc build` and its own build cache: 6.1 to 6.5 s with no cache, 0.9 s when nothing changed. The compiler `dovyc` builds builds itself again to the same bytes.

The 31 benchmark programs: dev builds 3.45 s in all with `dovyc` against 4.16 s with `dovy` (17% less); release builds 10.61 s against 10.69 s.

| program | dovy dev | dovyc dev | dovy release | dovyc release |
|---|---:|---:|---:|---:|
| interpreter | 176 | 145 | 627 | 616 |
| logs | 139 | 115 | 1154 | 880 |
| raytracer | 149 | 113 | 288 | 337 |
| int_sum | 126 | 107 | 213 | 225 |
| saxpy | 123 | 101 | 234 | 223 |
| matmul_fiber | 116 | 98 | 257 | 263 |
| matmul_helper | 122 | 98 | 242 | 241 |
| matmul_value | 118 | 100 | 285 | 270 |
| matmul_while | 120 | 99 | 233 | 233 |
| append | 120 | 97 | 216 | 221 |
| binary_trees | 142 | 100 | 219 | 233 |
| channels | 133 | 105 | 359 | 365 |
| dispatch | 142 | 117 | 243 | 270 |
| fannkuch | 123 | 104 | 324 | 276 |
| format | 121 | 124 | 251 | 242 |
| hashmap | 121 | 101 | 311 | 319 |
| knucleotide | 125 | 112 | 475 | 468 |
| matmul | 151 | 156 | 374 | 310 |
| nbody | 172 | 114 | 257 | 283 |
| pipeline | 177 | 159 | 292 | 290 |
| regex | 222 | 135 | 946 | 1198 |
| sort | 128 | 103 | 398 | 405 |
| spectral_norm | 119 | 102 | 257 | 265 |
| stencil | 122 | 112 | 274 | 285 |
| words | 124 | 105 | 468 | 468 |
| dot | 115 | 104 | 199 | 202 |
| fft | 126 | 117 | 342 | 348 |
| montecarlo | 123 | 106 | 191 | 188 |
| quantized_dot | 118 | 103 | 304 | 241 |
| simd_clamp | 130 | 100 | 235 | 226 |
| simd_dot | 118 | 98 | 223 | 216 |

## The build cache and Arm64 dev builds, macOS Arm64, later the same day

An M-series Mac with 18 cores, shared with other jobs (load average 30 to 50, so times vary by a factor of two between runs). `dovyc` now keeps a build cache (`target/dev/dovyc-cache`): an unchanged unit relinks the objects of its last build without checking or compiling, and after an edit only the parts whose functions changed are compiled again. Dev builds on macOS Arm64 use `dovyc`'s own Arm64 code generator (every function of the compiler native, no clang).

| `build compiler`, dev | time |
|---|---:|
| `dovyc` (release-built), unchanged sources, cache warm | 1.5 s (0.4 s on a quiet machine) |
| `dovyc` (dev-built by itself), unchanged sources, cache warm | 5.9 s |
| `dovyc` (dev-built by itself), no cache, native Arm64 | 12.8 to 15.2 s |
| `dovyc` (dev-built by itself), no cache, clang `-O0` parts (`DOVY_NATIVE=0`) | 39.9 s |
| `dovy`, cold | 19.1 s |
| `dovy`, warm (its own cache) | 11.0 to 21.4 s (6.8 s on a quiet machine) |

After a one-line edit of one function, the clang dev path compiles one part and its trace table again (8 s of CPU against 45 s for all of them). The compiler `dovyc` builds builds itself again to the same bytes (when both are written to a file of the same name: the macOS linker writes the name into the executable's UUID and signature).

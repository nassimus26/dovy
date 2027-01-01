# zlib in Dovy beside the others

`src/std/compress` writes and reads DEFLATE, zlib and gzip in Dovy, with no `unsafe`. This folder times it beside the libraries in C and Rust. Results: [30 December 2026](../results/2026-12-30-zlib-linux-x64.md).

## What is compared

| Library | Version | Builds |
|---|---|---|
| Dovy, `compress.zlib` and `unzlib` | this repository | `--release --cpu native`, with and without a profile |
| [libdeflate](https://github.com/ebiggers/libdeflate) | 1.26 | GCC and Clang, `-O3 -march=native`, link-time optimization, a profile |
| [ISA-L](https://github.com/intel/isa-l), with its assembly | 2.32.1 | the same |
| [zlib](https://zlib.net) | 1.4 | the same |
| [zlib-ng](https://github.com/zlib-ng/zlib-ng) | 2.3.3 | the same, and one without link-time optimization |
| [zlib-rs](https://github.com/trifectatechfoundation/zlib-rs) | 0.6.8 | rustc, `opt-level=3`, `target-cpu=native`, a profile |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide) | 0.9.1 | the same |

Where a library has several builds, the faster one counts.

- **One core, one program at a time**, in an order that changes with each repeat. A file's time is the best of the repeats.
- **Every output is checked**: what is compressed is read back by another zlib, what is decompressed is compared with the file.
- **Dovy is called as a program calls it**: each call allocates its tables and its result. The others get their memory before the clock starts, which favours them.

The builds of the others and their drivers come from the benchmark of Rattle's zlib (Apache-2.0), which also has the files.

## Run it

```sh
bench/zlib/build.sh dovy TRAINING dovy-zlib       # Dovy's program, with a profile
bench/zlib/compare.py --others PROGRAMS --dovy dovy-zlib --streams STREAMS --out times.csv FOLDER..
bench/zlib/report.py times.csv
```

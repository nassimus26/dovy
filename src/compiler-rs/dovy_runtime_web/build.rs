// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Says which processor a microcontroller has, as `cfg(cortex)`: the start of
//! a program and the change of task are written for each (`board.rs`).

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(cortex, values(\"v6m\", \"v7m\", \"v8m\"))");
    let target = std::env::var("TARGET").unwrap();
    println!("cargo::rustc-env=DOVY_TARGET={target}");
    for (start, core) in [("thumbv6m", "v6m"), ("thumbv7", "v7m"), ("thumbv8m.main", "v8m")] {
        if target.starts_with(start) {
            println!("cargo::rustc-cfg=cortex=\"{core}\"");
        }
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Packs the standard library for the worker. `dovy` holds its text as it
//! is (6 MB); the worker, which goes to hosts with little room, holds each
//! file deflated (1.6 MB) and unpacks the few a script imports.
//!
//! The list of files stays the one of `dovy` (`dovy_cli/src/stdlib.rs`):
//! this writes that source again with a packed text for each file.

use std::io::Write;
use std::path::Path;

fn main() {
    let source = Path::new("../dovy_cli/src/stdlib.rs");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", source.display());
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let text = std::fs::read_to_string(source).expect("the list of the standard library's files");
    // The comments at the top of a file are not allowed inside `include!`.
    let text = text.lines().map(|l| if l.starts_with("//!") { "" } else { l }).collect::<Vec<_>>().join("\n");
    let list = "const FILES: &[(&str, &str, &str)] = &[";
    assert!(text.contains(list), "{} no longer declares `{list}`", source.display());
    let open = "include_str!(\"../../../std/";
    let files = text.matches(open).count();
    let text = text.replace(
        list,
        &format!(
            "static FILES: &[(&str, &str, crate::packed::Packed)] = &PACKED;\n\
             static PACKED: [(&str, &str, crate::packed::Packed); {files}] = ["
        ),
    );
    let mut parts = text.split(open);
    let mut written = parts.next().unwrap_or_default().to_string();
    for (count, part) in parts.enumerate() {
        let (name, rest) = part.split_once("\")").expect("the end of `include_str!`");
        let file = Path::new("../../std").join(name);
        println!("cargo::rerun-if-changed={}", file.display());
        let content = std::fs::read(&file).unwrap_or_else(|e| panic!("cannot read {}: {e}", file.display()));
        let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        packed.write_all(&content).expect("a write to memory");
        let packed = packed.finish().expect("a write to memory");
        std::fs::write(Path::new(&out).join(format!("std{count}")), packed).expect("OUT_DIR is writable");
        written.push_str(&format!(
            "crate::packed::Packed::new(include_bytes!(concat!(env!(\"OUT_DIR\"), \"/std{count}\")), {})",
            content.len()
        ));
        written.push_str(rest);
    }
    assert!(files > 0, "{} names no file of the standard library", source.display());
    std::fs::write(Path::new(&out).join("stdlib.rs"), written).expect("OUT_DIR is writable");
}

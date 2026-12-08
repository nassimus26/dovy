// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The whole front end on any text: parse, check, and when the program is
//! accepted, lower it with the MIR verifier on. A program is either
//! rejected with a reason or lowered to verified MIR; nothing panics.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let parse = dovy_syntax::parse(text);
    let (hir, diags) = dovy_hir::check_package(std::slice::from_ref(&parse));
    if let Some(d) = diags.iter().find(|d| d.message.starts_with("internal compiler error")) {
        panic!("{} at {:?}", d.message, d.range);
    }
    if diags.is_empty() {
        // SAFETY: set before any other thread of this process reads the environment.
        unsafe { std::env::set_var("DOVY_VERIFY_MIR", "1") };
        let files = vec![dovy_mir::SourceFile { display: "fuzz.dovy".into(), path: "fuzz.dovy".into() }];
        let locate = |_: dovy_hir::Span| dovy_mir::Loc { file: 0, line: 1, col: 1 };
        dovy_mir::lower::lower(&hir, &["fuzz"], 8, files, &locate);
    }
});

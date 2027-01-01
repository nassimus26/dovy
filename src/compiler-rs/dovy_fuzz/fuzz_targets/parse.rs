// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The parser on any text: no panic, no hang, a tree that reproduces the
//! text, and a bounded number of errors.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let parse = dovy_syntax::parse(text);
    assert_eq!(parse.syntax().text().to_string(), text);
    assert!(parse.errors().len() <= dovy_syntax::MAX_ERRORS + 1);
});

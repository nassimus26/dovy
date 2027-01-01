// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A text kept deflated in the program and unpacked at its first use.

use std::io::Read;
use std::ops::Deref;
use std::sync::OnceLock;

pub struct Packed {
    bytes: &'static [u8],
    /// The length of the text.
    len: usize,
    text: OnceLock<String>,
}

impl Packed {
    pub const fn new(bytes: &'static [u8], len: usize) -> Packed {
        Packed { bytes, len, text: OnceLock::new() }
    }
}

impl Deref for Packed {
    type Target = str;

    fn deref(&self) -> &str {
        self.text.get_or_init(|| {
            let mut text = String::with_capacity(self.len);
            flate2::read::DeflateDecoder::new(self.bytes)
                .read_to_string(&mut text)
                .expect("the program's own copy of the standard library");
            text
        })
    }
}

impl std::fmt::Display for Packed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self)
    }
}

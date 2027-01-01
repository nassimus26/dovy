// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `embed("path")` and `embedBytes("path")` (chapter 13.4): the contents
//! of a file inside the project, read by the `dovy` command before the
//! check and placed in the program as a literal.

use std::collections::HashMap;
use std::sync::Mutex;

/// Each file's embedded paths, by the file's index and the path as
/// written: the bytes read, or why they could not be.
type Embeds = HashMap<(usize, String), Result<Vec<u8>, String>>;

static EMBEDS: Mutex<Option<Embeds>> = Mutex::new(None);

/// The files the program about to be checked embeds.
pub fn set_embeds(embeds: HashMap<(usize, String), Result<Vec<u8>, String>>) {
    *EMBEDS.lock().unwrap_or_else(|e| e.into_inner()) = Some(embeds);
}

/// What `file` embeds as `path`; `None` when nothing read it.
pub fn embedded(file: usize, path: &str) -> Option<Result<Vec<u8>, String>> {
    EMBEDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&(file, path.to_string())).cloned()
}

/// The paths a source text embeds: the string literals given to `embed(`
/// and `embedBytes(`, and the `schema` of a `@GraphQLClient` (24.5), as
/// written between the quotes.
pub fn embed_paths(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in ["embed(\"", "embedBytes(\"", "GraphQLClient(schema = \""] {
        let mut rest = text;
        while let Some(at) = rest.find(word) {
            let before = rest[..at].chars().next_back();
            rest = &rest[at + word.len()..];
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                continue;
            }
            if let Some(end) = rest.find('"') {
                let path = &rest[..end];
                if !path.contains('\\') && !path.contains('$') && !out.iter().any(|p| p == path) {
                    out.push(path.to_string());
                }
            }
        }
    }
    out
}

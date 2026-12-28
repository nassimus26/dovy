// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --facts --json` (chapter 32.12): the conditions of the
//! listing as data, for tools.

use dovy_hir::facts_report::Condition;
use serde_json::{Value, json};

use crate::diag::Lines;

/// The conditions, in the order of the listing. `files` are the names and
/// the texts of the program's files, by number.
pub fn text(found: &[Condition], files: &[(&str, &str)]) -> String {
    let lines: Vec<Lines> = files.iter().map(|f| Lines::new(f.1)).collect();
    let conditions: Vec<Value> = found
        .iter()
        .map(|c| {
            let (name, source) = files[c.file];
            let position = |offset: usize| {
                let (line, column) = lines[c.file].line_col(source, offset);
                json!({ "line": line, "column": column })
            };
            let outcome = if c.proved { "proved" } else { "checked" };
            json!({
                "file": name,
                "function": c.function,
                "start": position(c.range.start().into()),
                "end": position(c.range.end().into()),
                "kind": c.kind,
                "value": &source[c.range],
                "type": if c.name.is_empty() { None } else { Some(&c.name) },
                "needs": c.needs,
                "outcome": outcome,
                "evidence": if c.given.is_some() { "given" } else { outcome },
                "package": c.given,
                "facts": c.facts.iter().map(|(text, at)| {
                    json!({ "text": text, "line": position(*at).get("line") })
                }).collect::<Vec<_>>(),
                "limit": if c.limit.is_empty() { None } else { Some(c.limit) },
            })
        })
        .collect();
    json!({ "conditions": conditions }).to_string()
}

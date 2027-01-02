// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The parts of a text an editor folds, and those it selects as a
//! selection grows: read from the tree alone.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, SyntaxNode, TextRange, TextSize};

/// Lines that fold into the first one.
pub struct Fold {
    pub start: usize,
    pub end: usize,
    /// `comment` or `imports`.
    pub kind: Option<&'static str>,
}

/// What folds in `text`, in order, one for each line it starts at.
pub fn folding(text: &str) -> Vec<Fold> {
    let root = dovy_syntax::parse(text).syntax();
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let line = |at: TextSize| starts.partition_point(|s| *s <= usize::from(at)) - 1;
    let mut out: Vec<Fold> = Vec::new();
    let mut add = |start: usize, end: usize, kind| {
        if end > start {
            out.push(Fold { start, end, kind });
        }
    };
    // Lines of comments, and of imports, that follow each other.
    let mut comments: Option<(usize, usize)> = None;
    let mut imports: Option<(usize, usize)> = None;
    let mut blank = true;
    let mut ends = Vec::new();
    for t in root.descendants_with_tokens().filter_map(NodeOrToken::into_token) {
        let at = line(t.text_range().start());
        match t.kind() {
            NEWLINE => blank = true,
            WHITESPACE => {}
            COMMENT | DOC_COMMENT if blank => {
                let last = line(t.text_range().end());
                comments = match comments {
                    Some((s, e)) if e + 1 == at => Some((s, last)),
                    old => {
                        ends.extend(old);
                        Some((at, last))
                    }
                };
                blank = false;
            }
            _ => blank = false,
        }
    }
    ends.extend(comments);
    for (s, e) in ends {
        add(s, e, Some("comment"));
    }
    for n in root.children().filter(|n| n.kind() == IMPORT) {
        let (s, e) = (line(n.text_range().start()), line(n.text_range().end()));
        imports = match imports {
            Some((from, to)) if to + 1 >= s => Some((from, e)),
            old => {
                old.into_iter().for_each(|(s, e)| add(s, e, Some("imports")));
                Some((s, e))
            }
        };
    }
    imports.into_iter().for_each(|(s, e)| add(s, e, Some("imports")));
    for n in root.descendants() {
        let open = n.children_with_tokens().find(|e| matches!(e.kind(), L_BRACE | L_PAREN | L_BRACK | STR_OPEN));
        let close =
            n.children_with_tokens().filter(|e| matches!(e.kind(), R_BRACE | R_PAREN | R_BRACK | STR_CLOSE)).last();
        if let (Some(open), Some(close)) = (open, close) {
            // The line that closes it stays shown.
            add(line(open.text_range().start()), line(close.text_range().start()).saturating_sub(1), None);
        }
    }
    out.sort_by_key(|f| (f.start, std::cmp::Reverse(f.end)));
    out.dedup_by_key(|f| f.start);
    out
}

/// The ranges around `offset`, the smallest first.
pub fn around(root: &SyntaxNode, offset: usize) -> Vec<TextRange> {
    let at = TextSize::from((offset as u32).min(root.text_range().end().into()));
    let near = root.token_at_offset(at);
    let token = near.clone().right_biased().filter(|t| !t.kind().is_trivia()).or(near.left_biased());
    let Some(token) = token else { return vec![root.text_range()] };
    let mut out = vec![token.text_range()];
    for n in token.parent_ancestors() {
        let r = n.text_range();
        if out.last().is_some_and(|last| r != *last && r.contains_range(*last)) {
            out.push(r);
        }
    }
    out
}

/// How much of a text is written from the start of each line to its end, not
/// counting what formatting adds and removes: blanks and commas.
fn written(text: &str) -> (Vec<usize>, Vec<usize>) {
    let mut starts = vec![0];
    starts.extend(text.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i + 1));
    starts.push(text.len());
    let mut left = vec![0; starts.len()];
    for i in (0..starts.len() - 1).rev() {
        let line = &text.as_bytes()[starts[i]..starts[i + 1]];
        left[i] = left[i + 1] + line.iter().filter(|b| !b" \t\r\n,".contains(b)).count();
    }
    (starts, left)
}

/// The lines `first` to `last` of `text` as they are in `out`, the whole text
/// formatted: the bytes to replace, and by what. Blank lines at either end
/// stay. None when the formatted text does not break where the lines do.
pub fn formatted(text: &str, out: &str, first: usize, last: usize) -> Option<(usize, usize, String)> {
    let (starts, left) = written(text);
    let (mut first, mut end) = (first, (last + 1).min(starts.len() - 1));
    while first < end && left[first] == left[first + 1] {
        first += 1;
    }
    while first < end && left[end - 1] == left[end] {
        end -= 1;
    }
    if first >= end {
        return None;
    }
    let (new, rest) = written(out);
    let from = (0..new.len() - 1).find(|&i| rest[i] == left[first] && rest[i + 1] != rest[i])?;
    let to = (from + 1..new.len()).find(|&i| rest[i] == left[end])?;
    let text = out[new[from]..new[to]].to_string();
    Some((starts[first], starts[end], text))
}

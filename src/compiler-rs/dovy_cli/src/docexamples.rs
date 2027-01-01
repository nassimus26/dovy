// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Documentation examples (chapter 18.6): each ` ```dovy ` block in a `///`
//! comment is a test that `dovy test` compiles and runs.
//!
//! The examples of a file are written as one generated file of the same
//! package, in which each line of an example is on the line it has in the
//! source and at the same column, so a failure names the source's line.
//! An example sees what its file sees: the names of the package, and what
//! the file imports.

/// The start of a line's `///` comment: the bytes before it, and its
/// text after the slashes.
fn doc_line(line: &str) -> Option<(usize, &str)> {
    let t = line.trim_start();
    let rest = t.strip_prefix("///")?;
    Some((line.len() - t.len(), rest))
}

/// The words after a fence's backticks, or none when the line is not a
/// fence.
fn fence(doc: &str) -> Option<&str> {
    doc.trim().strip_prefix("```")
}

/// The name of the declaration whose header is `line`: what follows its
/// keyword, up to its parameters, type or body.
fn declared(line: &str) -> String {
    const KEYWORDS: [&str; 16] = [
        "fun",
        "class",
        "value",
        "enum",
        "trait",
        "const",
        "let",
        "var",
        "type",
        "extend",
        "annotation",
        "fact",
        "get",
        "set",
        "init",
        "test",
    ];
    let end = line.find(['(', '{', '=', ':']).unwrap_or(line.len());
    let words: Vec<&str> = line[..end].split_whitespace().collect();
    let from = words.iter().rposition(|w| KEYWORDS.contains(w)).map_or(0, |k| k + 1);
    let name =
        if from < words.len() { words[from..].join(" ") } else { words.last().copied().unwrap_or("").to_string() };
    if name.is_empty() { "example".to_string() } else { name }
}

/// The tests of the examples in `text`, as the text of a generated file,
/// or none when it has no example.
pub(crate) fn tests(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut out: Vec<String> = vec![String::new(); lines.len()];
    let mut names: Vec<String> = Vec::new();
    // Inside an example, inside a block in another language, and the
    // braces an import has open.
    let (mut example, mut other, mut importing) = (false, false, 0i32);
    let mut found = false;
    for (i, line) in lines.iter().enumerate() {
        let doc = doc_line(line);
        if example {
            match doc {
                Some((_, rest)) if fence(rest).is_some() => {
                    out[i] = "}".to_string();
                    example = false;
                }
                Some((indent, rest)) => out[i] = format!("{}{rest}", " ".repeat(indent + 3)),
                None => {
                    // The comment ended inside the example.
                    out[i - 1].push_str(" }");
                    example = false;
                }
            }
            if doc.is_some() {
                continue;
            }
        }
        let t = line.trim_start();
        if importing > 0 || t.starts_with("import ") || t.starts_with("pub import ") {
            out[i] = line.to_string();
            importing += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            importing = importing.max(0);
            continue;
        }
        let Some((_, rest)) = doc else {
            other = false;
            continue;
        };
        let Some(info) = fence(rest) else { continue };
        if other {
            // Only a bare fence ends a block.
            other = !info.trim().is_empty();
            continue;
        }
        let mut words = info.split_whitespace();
        if words.next() != Some("dovy") {
            other = true;
            continue;
        }
        // The declaration documented: the first line after the comment
        // that is not an annotation.
        let header = lines[i..]
            .iter()
            .map(|l| l.trim())
            .find(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with('@'))
            .unwrap_or("");
        let mut name = declared(header);
        let earlier = names.iter().filter(|n| **n == name).count();
        names.push(name.clone());
        if earlier > 0 {
            name = format!("{name} #{}", earlier + 1);
        }
        let name = name.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
        let ignore = if words.any(|w| w == "no-run") { "@Ignore(\"not run\") " } else { "" };
        out[i] = format!("{ignore}test \"doc: {name}\" {{");
        example = true;
        found = true;
    }
    if example {
        out.last_mut()?.push_str(" }");
    }
    found.then(|| out.join("\n"))
}

/// Whether the examples in the documentation of `text`, a file, use the
/// name a warning says is imported but never used: the file needs that
/// import for its documentation.
pub(crate) fn import_for_examples(text: &str, warning: &str) -> bool {
    warning.ends_with("` is imported but never used") && tests(text).is_some_and(|made| uses_import(&made, warning))
}

fn uses_import(made: &str, warning: &str) -> bool {
    let Some(name) = warning.strip_prefix('`').and_then(|w| w.strip_suffix("` is imported but never used")) else {
        return false;
    };
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut importing = 0i32;
    for line in made.split('\n') {
        let t = line.trim_start();
        if importing > 0 || t.starts_with("import ") || t.starts_with("pub import ") {
            importing += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            importing = importing.max(0);
            continue;
        }
        let bytes = line.as_bytes();
        let mut from = 0;
        while let Some(at) = line[from..].find(name).map(|k| k + from) {
            let end = at + name.len();
            if (at == 0 || !word(bytes[at - 1])) && (end == bytes.len() || !word(bytes[end])) {
                return true;
            }
            from = at + 1;
            while !line.is_char_boundary(from) {
                from += 1;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests_of_examples {
    #[test]
    fn examples_keep_their_lines_and_columns() {
        let text = "import util.{double}\n\n/// Twice `x`.\n///\n/// ```dovy\n/// assert double(2) == 4\n/// ```\n///\n/// ```text\n/// ```dovy is not read here\n/// ```\n@Inline\npub fun double(x: Int): Int = x * 2\n\nclass A {\n    /// ```dovy no-run\n    /// A().go()\n    /// ```\n    /// ```dovy\n    /// print(\"twice\")\n    fun go() {}\n}\n";
        let made = super::tests(text).unwrap();
        let lines: Vec<&str> = made.split('\n').collect();
        assert_eq!(lines[0], "import util.{double}");
        assert_eq!(lines[4], "test \"doc: double\" {");
        assert_eq!(lines[5], "    assert double(2) == 4");
        assert_eq!(lines[6], "}");
        assert_eq!(lines[9], "");
        assert_eq!(lines[15], "@Ignore(\"not run\") test \"doc: go\" {");
        assert_eq!(lines[16], "        A().go()");
        assert_eq!(lines[18], "test \"doc: go #2\" {");
        assert_eq!(lines[19], "        print(\"twice\") }");
        assert_eq!(lines.len(), text.split('\n').count());
        assert!(super::tests("/// ```\n/// x\n/// ```\nfun f() {}\n").is_none());
        assert!(super::uses_import(&made, "`double` is imported but never used"));
        assert!(!super::uses_import(&made, "`doubl` is imported but never used"));
        assert!(!super::uses_import(&made, "`util` is imported but never used"));
    }
}

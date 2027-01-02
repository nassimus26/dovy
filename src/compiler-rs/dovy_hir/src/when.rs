// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@When` (chapter 12.7): a declaration, an import or a member whose
//! condition does not hold in this build is left out before the first pass.
//! Its text is parsed with the rest, and its syntax errors are reported, so
//! it cannot rot; then it is blanked out (offsets kept) and the file parsed
//! again, so no later pass sees it.
//!
//! A condition is a list of arguments that must all hold. Each is named,
//! `os = "linux"`, `arch = "arm64"`, `profile = "release"`,
//! `feature = "tracing"`, or an expression over `os`, `arch`, `profile`
//! (text), `test` (a `Bool`: tests are compiled) and `feature("name")`, with
//! `==`, `!=`, `and`, `or`, `not` and parentheses.
//!
//! The compiler written in Dovy does the same in `src/compiler/src/hir/when.dovy`.

use dovy_syntax::{NodeOrToken, Parse, SyntaxKind::*, SyntaxNode, TextRange};

/// The operating systems a target may have (`Target.os()`).
const OSES: [&str; 8] = ["linux", "macos", "ios", "android", "windows", "wasi", "web", "none"];
/// The architectures a target may have (`Target.arch()`).
const ARCHES: [&str; 8] = ["x64", "arm64", "wasm32", "thumbv6m", "thumbv7m", "thumbv7em", "thumbv8m", "riscv32"];
/// The build profiles.
const PROFILES: [&str; 2] = ["dev", "release"];

/// What a build is for, as `@When` reads it.
#[derive(Clone)]
pub(crate) struct Build {
    pub os: String,
    pub arch: String,
    pub profile: String,
    pub test: bool,
    pub features: Vec<String>,
    /// The features the file's package declares; `None` when nothing says,
    /// as for a single file.
    pub known: Option<Vec<String>>,
}

impl Build {
    /// The build being compiled: the facts of [`crate::facts`], with tests
    /// when `tests` is set.
    pub(crate) fn current(tests: bool) -> Build {
        Build {
            os: crate::facts::os(),
            arch: crate::facts::arch(),
            profile: if crate::facts::release() { "release".into() } else { "dev".into() },
            test: tests,
            features: crate::facts::features(),
            known: None,
        }
    }
}

/// An error in a file, by its index.
pub(crate) type FileError = (usize, TextRange, String);

/// `files` without what `@When` leaves out in `build`, if anything is; and
/// the errors found reading the conditions, with the syntax errors of the
/// code left out.
pub(crate) fn without_excluded(files: &[Parse], build: &Build) -> (Option<Vec<Parse>>, Vec<FileError>) {
    let mut errors = Vec::new();
    let mut out: Option<Vec<Parse>> = None;
    for (file, parse) in files.iter().enumerate() {
        let root = parse.syntax();
        if !parse.text().contains("@When") {
            continue;
        }
        let mut cut: Vec<TextRange> = Vec::new();
        // A dependency's features are its own.
        let own = Build {
            features: crate::facts::features_in(file),
            known: crate::facts::known_features_in(file),
            ..build.clone()
        };
        let build = &own;
        visit(&root, file, build, &mut cut, &mut errors);
        if cut.is_empty() {
            continue;
        }
        for e in parse.errors() {
            if cut.iter().any(|r| r.contains_range(e.range)) {
                errors.push((file, e.range, e.message.clone()));
            }
        }
        let text = blanked(parse.text(), &cut);
        let files = out.get_or_insert_with(|| files.to_vec());
        files[file] = dovy_syntax::parse(&text);
    }
    (out, errors)
}

/// `text` without what `@When` leaves out of every build for the current
/// target with `features`: with tests or without, in either profile. It
/// is what the `dovy` command reads to find the packages and the foreign
/// libraries a file imports, before it knows more of the build, so that
/// an import for another system or of a feature left off brings nothing
/// (12.7). `None` when nothing is left out; a condition in error leaves
/// nothing out here, and is reported when the file is compiled.
pub fn settled(text: &str, features: &[String]) -> Option<String> {
    if !text.contains("@When") {
        return None;
    }
    let root = dovy_syntax::parse(text).syntax();
    let mut common: Option<Vec<TextRange>> = None;
    for (test, profile) in [(false, "dev"), (true, "dev"), (false, "release"), (true, "release")] {
        let build = Build {
            os: crate::facts::os(),
            arch: crate::facts::arch(),
            profile: profile.to_string(),
            test,
            features: features.to_vec(),
            known: None,
        };
        let (mut cut, mut errors) = (Vec::new(), Vec::new());
        visit(&root, 0, &build, &mut cut, &mut errors);
        if !errors.is_empty() {
            return None;
        }
        // What both leave out: a range of one inside a range of the other.
        common = Some(match common {
            None => cut,
            Some(before) => {
                let mut both: Vec<TextRange> =
                    before.iter().filter(|r| cut.iter().any(|c| c.contains_range(**r))).copied().collect();
                both.extend(cut.iter().filter(|c| before.iter().any(|r| r.contains_range(**c) && r != *c)));
                both
            }
        });
    }
    let cut = common.unwrap_or_default();
    if cut.is_empty() { None } else { Some(blanked(text, &cut)) }
}

/// The nodes under `node` that `@When` leaves out, outermost first.
fn visit(node: &SyntaxNode, file: usize, build: &Build, cut: &mut Vec<TextRange>, errors: &mut Vec<FileError>) {
    for n in node.children() {
        let mut keep = true;
        for a in n.children().filter(|a| a.kind() == ANNOTATION) {
            if annotation_name(&a).as_deref() == Some("When") && !holds(&a, file, build, errors) {
                keep = false;
            }
        }
        if keep {
            visit(&n, file, build, cut, errors);
        } else {
            cut.push(n.text_range());
        }
    }
}

/// The name of an annotation: `When` for `@When(...)`.
fn annotation_name(a: &SyntaxNode) -> Option<String> {
    a.children().find(|n| n.kind() == PATH).map(|p| p.text().to_string())
}

/// Whether the condition of the `@When` annotation `a` holds: every
/// argument does. An error counts as holding, so the declaration is kept
/// and checked.
fn holds(a: &SyntaxNode, file: usize, build: &Build, errors: &mut Vec<FileError>) -> bool {
    let args: Vec<SyntaxNode> = a
        .children()
        .find(|n| n.kind() == ARG_LIST)
        .map(|l| l.children().filter(|n| n.kind() == ARG).collect())
        .unwrap_or_default();
    if args.is_empty() {
        errors.push((
            file,
            a.text_range(),
            "`@When` needs a condition, such as `@When(os = \"linux\")` or `@When(feature(\"tracing\"))`".into(),
        ));
        return true;
    }
    let mut all = true;
    for arg in args {
        let value = arg.children().find(|n| n.kind() != NAME);
        let Some(value) = value else { continue };
        let got = match arg.children().find(|n| n.kind() == NAME) {
            Some(name) => named(&name, &value, file, build, errors),
            None => condition(&value, file, build, errors),
        };
        all &= got.unwrap_or(true);
    }
    all
}

/// `os = "linux"` and the like.
fn named(
    name: &SyntaxNode,
    value: &SyntaxNode,
    file: usize,
    build: &Build,
    errors: &mut Vec<FileError>,
) -> Option<bool> {
    let key = name.text().to_string();
    if !matches!(key.as_str(), "os" | "arch" | "profile" | "feature") {
        errors.push((
            file,
            name.text_range(),
            format!("`@When` has no condition `{key}`: it reads `os`, `arch`, `profile`, `feature` and `test`"),
        ));
        return None;
    }
    let text = text_of(value, file, errors)?;
    if key == "feature" {
        return feature(&text, value.text_range(), file, build, errors);
    }
    let fact = fact(&key, build)?;
    known(&key, &text, value.text_range(), file, errors)?;
    Some(fact == text)
}

/// Whether the feature `name` is enabled. One the package does not declare
/// is an error, as a misspelt target is.
fn feature(name: &String, range: TextRange, file: usize, build: &Build, errors: &mut Vec<FileError>) -> Option<bool> {
    if let Some(why) = build.known.as_ref().and_then(|known| crate::facts::unknown_feature(known, name)) {
        errors.push((file, range, why));
        return None;
    }
    Some(build.features.contains(name))
}

/// The value of `os`, `arch` or `profile` in `build`.
fn fact(key: &str, build: &Build) -> Option<String> {
    match key {
        "os" => Some(build.os.clone()),
        "arch" => Some(build.arch.clone()),
        "profile" => Some(build.profile.clone()),
        _ => None,
    }
}

/// Check that `text` is a value `key` can have, so a misspelt target is an
/// error rather than code that is never compiled.
fn known(key: &str, text: &str, range: TextRange, file: usize, errors: &mut Vec<FileError>) -> Option<()> {
    let (values, what): (&[&str], &str) = match key {
        "os" => (&OSES, "an operating system"),
        "arch" => (&ARCHES, "an architecture"),
        _ => (&PROFILES, "a profile"),
    };
    if values.contains(&text) {
        return Some(());
    }
    let list = values.iter().map(|v| format!("`{v}`")).collect::<Vec<_>>().join(", ");
    errors.push((file, range, format!("`{text}` is not {what}: it is one of {list}")));
    None
}

/// The text of a plain string literal, or an error.
fn text_of(node: &SyntaxNode, file: usize, errors: &mut Vec<FileError>) -> Option<String> {
    if node.kind() == LITERAL
        && let Some(s) = node.children().find(|n| n.kind() == STRING_LIT)
    {
        return text_of(&s, file, errors);
    }
    if node.kind() == STRING_LIT {
        let mut text = String::new();
        let mut plain = true;
        for t in node.children_with_tokens() {
            match t {
                NodeOrToken::Token(t) if t.kind() == STR_TEXT => text.push_str(t.text()),
                NodeOrToken::Token(t) if matches!(t.kind(), STR_OPEN | STR_CLOSE) => {}
                _ => plain = false,
            }
        }
        if plain && !text.contains('\\') {
            return Some(text);
        }
    }
    errors.push((
        file,
        node.text_range(),
        "a condition of `@When` compares with plain text, such as `\"linux\"`".into(),
    ));
    None
}

/// A value of a condition expression.
enum Value {
    Bool(bool),
    Text(String, Option<&'static str>),
}

/// A condition written as an expression.
fn condition(node: &SyntaxNode, file: usize, build: &Build, errors: &mut Vec<FileError>) -> Option<bool> {
    match value(node, file, build, errors)? {
        Value::Bool(b) => Some(b),
        Value::Text(..) => {
            errors.push((
                file,
                node.text_range(),
                "a condition of `@When` is true or false: compare it, `os == \"linux\"`".into(),
            ));
            None
        }
    }
}

fn value(node: &SyntaxNode, file: usize, build: &Build, errors: &mut Vec<FileError>) -> Option<Value> {
    let bad = |errors: &mut Vec<FileError>, node: &SyntaxNode| {
        errors.push((
            file,
            node.text_range(),
            "`@When` reads `os`, `arch`, `profile`, `test` and `feature(\"name\")`, with `==`, `!=`, `and`, `or` and `not`".into(),
        ));
        None
    };
    match node.kind() {
        PAREN_EXPR => {
            let inner = node.children().next()?;
            Some(Value::Bool(condition(&inner, file, build, errors)?))
        }
        LITERAL if node.children().any(|n| n.kind() == STRING_LIT) => {
            Some(Value::Text(text_of(node, file, errors)?, None))
        }
        LITERAL => match node.text().to_string().as_str() {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => bad(errors, node),
        },
        STRING_LIT => Some(Value::Text(text_of(node, file, errors)?, None)),
        PATH_EXPR => match node.text().to_string().as_str() {
            "test" => Some(Value::Bool(build.test)),
            key @ ("os" | "arch" | "profile") => Some(Value::Text(fact(key, build)?, Some(static_key(key)))),
            _ => bad(errors, node),
        },
        CALL_EXPR => {
            let callee = node.children().next()?;
            let args: Vec<SyntaxNode> = node
                .children()
                .find(|n| n.kind() == ARG_LIST)
                .map(|l| l.children().filter(|n| n.kind() == ARG).collect())
                .unwrap_or_default();
            if callee.kind() != PATH_EXPR || callee.text() != "feature" || args.len() != 1 {
                return bad(errors, node);
            }
            let inner = args[0].children().find(|n| n.kind() != NAME)?;
            let name = text_of(&inner, file, errors)?;
            Some(Value::Bool(feature(&name, inner.text_range(), file, build, errors)?))
        }
        PREFIX_EXPR if node.children_with_tokens().any(|t| t.kind() == NOT_KW) => {
            let inner = node.children().next()?;
            Some(Value::Bool(!condition(&inner, file, build, errors)?))
        }
        BIN_EXPR => {
            let sides: Vec<SyntaxNode> = node.children().collect();
            let op = node
                .children_with_tokens()
                .filter_map(|t| t.into_token())
                .find(|t| matches!(t.kind(), AND_KW | OR_KW | EQ2 | NEQ))
                .map(|t| t.kind());
            let (Some(op), [l, r]) = (op, sides.as_slice()) else { return bad(errors, node) };
            match op {
                AND_KW | OR_KW => {
                    let a = condition(l, file, build, errors);
                    let b = condition(r, file, build, errors);
                    let (a, b) = (a?, b?);
                    Some(Value::Bool(if op == AND_KW { a && b } else { a || b }))
                }
                _ => {
                    let a = value(l, file, build, errors)?;
                    let b = value(r, file, build, errors)?;
                    let same = match (&a, &b) {
                        (Value::Text(x, kx), Value::Text(y, ky)) => {
                            if let Some(k) = kx.or(*ky) {
                                let (shown, range) =
                                    if kx.is_some() { (y, r.text_range()) } else { (x, l.text_range()) };
                                known(k, shown, range, file, errors)?;
                            }
                            x == y
                        }
                        (Value::Bool(x), Value::Bool(y)) => x == y,
                        _ => return bad(errors, node),
                    };
                    Some(Value::Bool(if op == EQ2 { same } else { !same }))
                }
            }
        }
        _ => bad(errors, node),
    }
}

fn static_key(key: &str) -> &'static str {
    match key {
        "os" => "os",
        "arch" => "arch",
        _ => "profile",
    }
}

/// `text` with every byte of `cut` a space, line breaks kept, so offsets
/// and line numbers stay where they were.
fn blanked(text: &str, cut: &[TextRange]) -> String {
    let mut bytes = text.as_bytes().to_vec();
    for r in cut {
        for b in &mut bytes[usize::from(r.start())..usize::from(r.end())] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_default()
}

#[cfg(test)]
mod settled_tests {
    use super::settled;

    #[test]
    fn imports_left_out_of_every_build_are_blanked() {
        let other = if crate::facts::os() == "linux" { "windows" } else { "linux" };
        let text = format!(
            "@When(os = \"{other}\")\nimport c \"other.h\" as other\n\n@When(feature = \"tls\")\nimport net.tls\n\n\
             @When(test)\nimport time\n\n@When(profile = \"release\")\nimport fs\n\nimport os\n"
        );
        let without = settled(&text, &[]).expect("something is left out");
        assert_eq!(without.len(), text.len());
        assert!(!without.contains("other.h") && !without.contains("net.tls"));
        // What tests or a profile decide is kept: the scan runs before they are known.
        assert!(without.contains("import time") && without.contains("import fs") && without.contains("import os"));
        let with = settled(&text, &["tls".to_string()]).expect("the header is left out");
        assert!(with.contains("import net.tls") && !with.contains("other.h"));
        assert_eq!(settled("import os\n", &[]), None);
        // A condition in error leaves nothing out here.
        assert_eq!(settled("@When(os = \"linx\")\nimport os\n", &[]), None);
    }
}

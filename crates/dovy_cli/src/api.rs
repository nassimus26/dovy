// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A package's public API as text, for `dovy release` (chapter 12.4): every
//! `pub` and `protected` declaration of `src/`, with its signature, its
//! body left out. Two versions are compared by these signatures, so a
//! removed or changed declaration is a breaking change, and a new one is
//! not. The surface is read from the syntax alone: it needs no checking,
//! and a previous version is read from its tag as it was written.

use std::collections::BTreeMap;

use dovy_syntax::{NodeOrToken, SyntaxKind, SyntaxNode};

/// Each public declaration, by its path (`json/Parser.parse`), with its
/// signatures (several for overloads).
pub type Surface = BTreeMap<String, Vec<String>>;

/// The surface of a package's source files, given as paths relative to
/// `src/` with their text.
pub fn surface(files: &[(String, String)]) -> Surface {
    let mut out = Surface::new();
    for (path, text) in files {
        let package = path.rsplit_once('/').map_or("", |(d, _)| d);
        let prefix = if package.is_empty() { String::new() } else { format!("{package}/") };
        let parse = dovy_syntax::parse(text);
        walk(&parse.syntax(), &prefix, false, &mut out);
    }
    for sigs in out.values_mut() {
        sigs.sort();
    }
    out
}

fn kind_name(n: &SyntaxNode) -> String {
    format!("{:?}", n.kind())
}

fn is_decl(n: &SyntaxNode) -> bool {
    let k = kind_name(n);
    k.ends_with("_DECL") || k == "BODY_FIELD" || k == "TYPE_ALIAS" || k == "VARIANT"
}

fn is_public(n: &SyntaxNode) -> bool {
    n.children()
        .filter(|c| kind_name(c) == "VISIBILITY")
        .any(|v| v.children_with_tokens().any(|t| matches!(t.kind(), SyntaxKind::PUB_KW | SyntaxKind::PROTECTED_KW)))
}

fn name_of(n: &SyntaxNode) -> Option<String> {
    let direct = n.children().find(|c| kind_name(c) == "NAME");
    let name = direct
        .or_else(|| n.children().find(|c| kind_name(c) == "BIND_PAT")?.children().find(|c| kind_name(c) == "NAME"))?;
    Some(name.text().to_string())
}

/// The declaration's text without its body, its initial value, comments,
/// or runs of whitespace.
fn signature(n: &SyntaxNode) -> String {
    let kind = kind_name(n);
    let stop_at_eq = kind == "LET_DECL" || kind == "VAR_DECL" || kind == "BODY_FIELD";
    let mut parts: Vec<String> = Vec::new();
    for c in n.children_with_tokens() {
        let k = format!("{:?}", c.kind());
        if k == "FUN_BODY" || k == "BODY" || (stop_at_eq && k == "EQ") {
            break;
        }
        if c.kind().is_trivia() {
            continue;
        }
        match c {
            NodeOrToken::Token(t) => parts.push(t.text().to_string()),
            NodeOrToken::Node(node) => {
                let words: Vec<String> = node
                    .descendants_with_tokens()
                    .filter_map(|e| e.into_token())
                    .filter(|t| !t.kind().is_trivia())
                    .map(|t| t.text().to_string())
                    .collect();
                parts.push(words.join(" "));
            }
        }
    }
    parts.join(" ")
}

fn walk(node: &SyntaxNode, prefix: &str, all_public: bool, out: &mut Surface) {
    for c in node.children() {
        if !is_decl(&c) {
            // Variants sit in a list inside an enum's body.
            if kind_name(&c) == "VARIANT_LIST" {
                walk(&c, prefix, all_public, out);
            }
            continue;
        }
        if !(all_public || is_public(&c)) {
            continue;
        }
        let Some(name) = name_of(&c) else { continue };
        let kind = kind_name(&c);
        out.entry(format!("{prefix}{name}")).or_default().push(signature(&c));
        if let Some(body) = c.children().find(|b| kind_name(b) == "BODY") {
            // A trait's members and an enum's variants are as public as it is.
            let members_public = kind == "TRAIT_DECL" || kind == "ENUM_DECL";
            walk(&body, &format!("{prefix}{name}."), members_public, out);
        }
    }
}

/// What `new` breaks of `old`: each declaration removed, or whose
/// signature changed, as a line.
pub fn breaking(old: &Surface, new: &Surface) -> Vec<String> {
    let mut out = Vec::new();
    for (path, sigs) in old {
        match new.get(path) {
            None => out.push(format!("removed: {path}")),
            Some(now) => {
                for s in sigs.iter().filter(|s| !now.contains(s)) {
                    out.push(format!(
                        "changed: {path}: `{s}`{}",
                        if now.len() == 1 { format!(" is now `{}`", now[0]) } else { String::new() }
                    ));
                }
            }
        }
    }
    out
}

/// Whether going from `old` to `new` allows a breaking change: a new major
/// version, or before 1.0 a new minor one.
pub fn may_break(old: &dovy_pkg::version::Version, new: &dovy_pkg::version::Version) -> bool {
    if old.major == 0 { new.major > 0 || new.minor > old.minor } else { new.major > old.major }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: &str = "pub fun add(a: Int, b: Int): Int = a + b
fun hidden(): Int = 1
pub value Point(x: Int, y: Int)
pub class Box {
    pub var n: Int = 0
    fun secret() {}
    /// Gets it.
    pub fun get(): Int { return n }
}
pub enum Color { Red, Green }
pub trait Shape { fun area(): f64 }
pub let LIMIT: Int = 3
";

    fn of(text: &str) -> Surface {
        surface(&[("json/lib.dovy".to_string(), text.to_string())])
    }

    #[test]
    fn the_surface_holds_public_signatures_only() {
        let s = of(V1);
        let keys: Vec<&str> = s.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "json/Box",
                "json/Box.get",
                "json/Box.n",
                "json/Color",
                "json/Color.Green",
                "json/Color.Red",
                "json/LIMIT",
                "json/Point",
                "json/Shape",
                "json/Shape.area",
                "json/add"
            ]
        );
        assert_eq!(s["json/add"], ["pub fun add ( a : Int , b : Int ) : Int"]);
        assert_eq!(s["json/LIMIT"], ["pub let LIMIT : Int"]);
    }

    #[test]
    fn bodies_values_and_private_code_may_change() {
        let v2 = V1
            .replace("a + b", "b + a")
            .replace("{ return n }", "{\n        return n + 0\n    }")
            .replace("= 3", "= 4")
            .replace("fun hidden(): Int = 1", "fun hidden2(): Int = 2")
            .replace("/// Gets it.", "// reads n");
        let new = format!("{v2}pub fun extra() {{}}\n");
        assert!(breaking(&of(V1), &of(&new)).is_empty(), "{:?}", breaking(&of(V1), &of(&new)));
    }

    #[test]
    fn removed_and_changed_declarations_break() {
        let v2 = V1.replace("pub fun add(a: Int, b: Int)", "pub fun add(a: Int, b: Int, c: Int)").replace("Red, ", "");
        let b = breaking(&of(V1), &of(&v2));
        assert_eq!(b.len(), 2, "{b:?}");
        assert!(b[0].starts_with("removed: json/Color.Red"), "{b:?}");
        assert!(b[1].starts_with("changed: json/add"), "{b:?}");
        let v = |s: &str| dovy_pkg::version::Version::parse(s).unwrap();
        assert!(may_break(&v("1.4.0"), &v("2.0.0")) && !may_break(&v("1.4.0"), &v("1.5.0")));
        assert!(may_break(&v("0.4.2"), &v("0.5.0")) && !may_break(&v("0.4.2"), &v("0.4.3")));
    }
}

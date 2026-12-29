// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Typed views over the syntax tree.
//!
//! Each type wraps a node of one kind and offers accessors for its parts.
//! Accessors return `Option` because the tree may be incomplete.

use crate::SyntaxKind::{self, *};
use crate::{SyntaxNode, SyntaxToken};

pub trait AstNode: Sized {
    fn can_cast(kind: SyntaxKind) -> bool;
    fn cast(node: SyntaxNode) -> Option<Self>;
    fn syntax(&self) -> &SyntaxNode;
}

macro_rules! ast_nodes {
    ($($name:ident = $kind:ident),* $(,)?) => {$(
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name(SyntaxNode);

        impl AstNode for $name {
            fn can_cast(kind: SyntaxKind) -> bool {
                kind == $kind
            }
            fn cast(node: SyntaxNode) -> Option<Self> {
                Self::can_cast(node.kind()).then(|| $name(node))
            }
            fn syntax(&self) -> &SyntaxNode {
                &self.0
            }
        }
    )*};
}

ast_nodes! {
    SourceFile = SOURCE_FILE,
    FunDecl = FUN_DECL,
    ParamList = PARAM_LIST,
    Param = PARAM,
    RetType = RET_TYPE,
    FunBody = FUN_BODY,
    Name = NAME,
    NameRef = NAME_REF,
    Block = BLOCK,
    ExprStmt = EXPR_STMT,
    CallExpr = CALL_EXPR,
    ArgList = ARG_LIST,
    Arg = ARG,
    PathExpr = PATH_EXPR,
    StringLit = STRING_LIT,
    Literal = LITERAL,
    Interp = INTERP,
}

fn child<N: AstNode>(parent: &SyntaxNode) -> Option<N> {
    parent.children().find_map(N::cast)
}

fn children<N: AstNode>(parent: &SyntaxNode) -> impl Iterator<Item = N> {
    parent.children().filter_map(N::cast)
}

fn token(parent: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxToken> {
    parent.children_with_tokens().filter_map(|e| e.into_token()).find(|t| t.kind() == kind)
}

impl SourceFile {
    /// Every top-level declaration node, in order.
    pub fn decls(&self) -> impl Iterator<Item = SyntaxNode> {
        self.0.children().filter(|n| n.kind() != ERROR)
    }

    pub fn functions(&self) -> impl Iterator<Item = FunDecl> {
        children(&self.0)
    }
}

impl FunDecl {
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn param_list(&self) -> Option<ParamList> {
        child(&self.0)
    }
    pub fn ret_type(&self) -> Option<RetType> {
        child(&self.0)
    }
    pub fn body(&self) -> Option<FunBody> {
        child(&self.0)
    }
    pub fn has_receiver(&self) -> bool {
        self.0.children().any(|n| n.kind() == RECEIVER)
    }
    pub fn has_type_params(&self) -> bool {
        self.0.children().any(|n| n.kind() == TYPE_PARAMS)
    }
}

impl ParamList {
    pub fn params(&self) -> impl Iterator<Item = Param> {
        children(&self.0)
    }
}

impl FunBody {
    /// The block of `fun f() { ... }`.
    pub fn block(&self) -> Option<Block> {
        child(&self.0)
    }
    /// The expression of `fun f() = expr`.
    pub fn expr(&self) -> Option<SyntaxNode> {
        token(&self.0, EQ)?;
        self.0.children().next()
    }
}

impl Name {
    pub fn text(&self) -> String {
        self.0.text().to_string()
    }
}

impl NameRef {
    pub fn text(&self) -> String {
        self.0.text().to_string()
    }
}

impl Block {
    /// The statements, in order. A trailing expression statement is the
    /// block's value.
    pub fn stmts(&self) -> impl Iterator<Item = SyntaxNode> {
        self.0.children()
    }
}

impl ExprStmt {
    pub fn expr(&self) -> Option<SyntaxNode> {
        self.0.children().next()
    }
}

impl CallExpr {
    pub fn callee(&self) -> Option<SyntaxNode> {
        self.0.children().next()
    }
    pub fn arg_list(&self) -> Option<ArgList> {
        child(&self.0)
    }
    pub fn trailing_lambda(&self) -> Option<SyntaxNode> {
        self.0.children().skip(1).find(|n| n.kind() == LAMBDA)
    }
}

impl ArgList {
    pub fn args(&self) -> impl Iterator<Item = Arg> {
        children(&self.0)
    }
}

impl Arg {
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn is_spread(&self) -> bool {
        token(&self.0, DOT3).is_some()
    }
    pub fn expr(&self) -> Option<SyntaxNode> {
        self.0.children().find(|n| n.kind() != NAME)
    }
}

impl PathExpr {
    pub fn name_ref(&self) -> Option<NameRef> {
        child(&self.0)
    }
}

/// A piece of a string literal: text with escapes resolved, or an
/// interpolation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StringPart {
    Text(String),
    Interp(Interp),
}

/// A noncharacter that stands for an interpolation while multi-line
/// strings are dedented. It cannot appear in valid program text.
const HOLE: char = '\u{FFFF}';

impl StringLit {
    pub fn is_multiline(&self) -> bool {
        token(&self.0, STR_OPEN).is_some_and(|t| t.text() == "\"\"\"")
    }

    /// The literal's parts, with escapes resolved and, for `"""` strings,
    /// the common indentation and the first and last line breaks removed.
    pub fn parts(&self) -> Vec<StringPart> {
        let mut raw = String::new();
        let mut interps = Vec::new();
        for element in self.0.children_with_tokens() {
            match element {
                rowan::NodeOrToken::Token(t) if t.kind() == STR_TEXT => raw.push_str(t.text()),
                rowan::NodeOrToken::Node(n) => {
                    if let Some(i) = Interp::cast(n) {
                        raw.push(HOLE);
                        interps.push(i);
                    }
                }
                _ => {}
            }
        }
        if self.is_multiline() {
            raw = dedent(&raw);
        }
        let mut parts = Vec::new();
        let mut interps = interps.into_iter();
        for (i, text) in raw.split(HOLE).enumerate() {
            if i > 0 {
                parts.push(StringPart::Interp(interps.next().expect("one interpolation per hole")));
            }
            if !text.is_empty() {
                parts.push(StringPart::Text(unescape(text)));
            }
        }
        parts
    }

    /// The value of a literal without interpolations.
    pub fn value(&self) -> Option<String> {
        let mut out = String::new();
        for part in self.parts() {
            match part {
                StringPart::Text(t) => out.push_str(&t),
                StringPart::Interp(_) => return None,
            }
        }
        Some(out)
    }
}

impl Interp {
    /// The interpolated expression: `$name` or `${expr}`.
    pub fn expr(&self) -> Option<SyntaxNode> {
        self.0.children().find(|n| n.kind() != FORMAT)
    }
    /// The format specification after `:` in `${x:.2}`.
    pub fn format_spec(&self) -> Option<String> {
        let f = self.0.children().find(|n| n.kind() == FORMAT)?;
        token(&f, FORMAT_SPEC).map(|t| t.text().to_string())
    }
}

/// Remove the first and last line breaks and the common indentation.
fn dedent(raw: &str) -> String {
    let raw = raw.replace("\r\n", "\n");
    let mut lines: Vec<&str> = raw.split('\n').collect();
    let blank = |l: &str| l.chars().all(|c| c == ' ');
    if lines.len() > 1 && blank(lines[0]) {
        lines.remove(0);
    }
    if lines.len() > 1 && blank(lines[lines.len() - 1]) {
        lines.pop();
    }
    let indent =
        lines.iter().filter(|l| !blank(l)).map(|l| l.len() - l.trim_start_matches(' ').len()).min().unwrap_or(0);
    lines.iter().map(|l| if blank(l) { "" } else { &l[indent..] }).collect::<Vec<_>>().join("\n")
}

/// Resolve escapes. The lexer has already reported invalid ones, which are
/// kept as written.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some(c @ ('\\' | '"' | '\'' | '$')) => out.push(c),
            Some('u') => {
                let rest = chars.as_str();
                let decoded = rest.strip_prefix('{').and_then(|r| {
                    let end = r.find('}')?;
                    let c = char::from_u32(u32::from_str_radix(&r[..end], 16).ok()?)?;
                    Some((c, end + 2))
                });
                match decoded {
                    Some((c, len)) => {
                        out.push(c);
                        chars = rest[len..].chars();
                    }
                    None => out.push_str("\\u"),
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The name a Go import path is bound to, as Go names the package by
/// convention: its last element, without a major version (`/v2`, `.v3`)
/// and without a `go-` prefix or `-go` suffix: `uuid` for
/// `github.com/google/uuid`, `yaml` for `gopkg.in/yaml.v3`, `sqlite3`
/// for `github.com/mattn/go-sqlite3` (chapter 15.11).
pub fn go_name(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let mut last = parts.last().copied().unwrap_or(path);
    let major = |s: &str| s.len() > 1 && s.starts_with('v') && s[1..].bytes().all(|b| b.is_ascii_digit());
    if major(last) && parts.len() > 1 {
        last = parts[parts.len() - 2];
    }
    let last = last.split('.').next().unwrap_or(last);
    let last = last.strip_prefix("go-").unwrap_or(last);
    let last = last.strip_suffix("-go").unwrap_or(last);
    last.to_string()
}

/// `import c "sqlite3.h" as sqlite`: an import from another language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignImport {
    /// `c`, `py`, `java`, ...
    pub lang: String,
    /// The header, module or class named, as written.
    pub target: String,
    /// The name given with `as`.
    pub alias: Option<String>,
    /// The string literal's range.
    pub target_range: rowan::TextRange,
}

impl ForeignImport {
    /// The import declaration `decl` when it names another language.
    pub fn of(decl: &SyntaxNode) -> Option<ForeignImport> {
        if decl.kind() != IMPORT {
            return None;
        }
        let lang = token(decl, IDENT)?.text().to_string();
        let lit = decl.children().find_map(StringLit::cast)?;
        let target = lit.value()?;
        let alias = decl
            .children()
            .find(|n| n.kind() == IMPORT_ALIAS)
            .and_then(|a| a.children().find(|n| n.kind() == NAME))
            .map(|n| n.text().to_string());
        Some(ForeignImport { lang, target, alias, target_range: lit.syntax().text_range() })
    }

    /// The name of the package that holds the bindings: `__c_sqlite3_h`.
    /// A project's own packages cannot be named so: their names do not
    /// start with `__`.
    pub fn package(&self) -> String {
        let clean: String = self.target.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        format!("__{}_{clean}", self.lang)
    }

    /// The name the import binds when `as` gives none: the file's stem,
    /// `sqlite3` for `"sqlite3.h"` and `stat` for `"sys/stat.h"`.
    pub fn bind(&self) -> String {
        if let Some(a) = &self.alias {
            return a.clone();
        }
        if self.lang == "go" {
            return go_name(&self.target);
        }
        if self.lang == "rust" || (self.lang == "cpp" && self.target.contains("::")) {
            // `geo` for `"textkit::geo"`, `textkit` for `"textkit"`, and a
            // C++ header's namespace, `geo` for `"shapes.hpp::geo"`.
            return self.target.rsplit("::").next().unwrap_or(&self.target).to_string();
        }
        if self.lang == "java" {
            // `pdmodel` for `"org.apache.pdfbox.pdmodel"`.
            return self.target.rsplit('.').next().unwrap_or(&self.target).to_string();
        }
        let file = self.target.rsplit(['/', '\\']).next().unwrap_or(&self.target);
        if self.lang == "wit" {
            // `incomingHandler` for `"wasi:http/incoming-handler@0.2.0"`.
            let mut out = String::new();
            for (i, part) in file.split('@').next().unwrap_or(file).split('-').enumerate() {
                let mut letters = part.chars();
                match letters.next() {
                    Some(first) if i > 0 => out.push(first.to_ascii_uppercase()),
                    Some(first) => out.push(first.to_ascii_lowercase()),
                    None => {}
                }
                out.extend(letters);
            }
            return out;
        }
        file.split('.').next().unwrap_or(file).to_string()
    }
}

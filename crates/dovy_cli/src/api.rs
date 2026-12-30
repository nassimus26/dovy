// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A package's public API as text, for `dovy release` (chapter 12.4): every
//! `pub` and `protected` declaration of `src/`, with its signature, its
//! body left out. Two versions are compared by these signatures, so a
//! removed or changed declaration is a breaking change, and a new one is
//! not. The surface is read from the syntax alone: it needs no checking,
//! and a previous version is read from its tag as it was written.

use std::collections::{BTreeMap, BTreeSet};

use dovy_syntax::{NodeOrToken, SyntaxKind, SyntaxNode};

/// Each public declaration, by its path (`json/Parser.parse`): several for
/// overloads. Beside them, what they are made from: every type and function
/// of a file, public or not.
#[derive(Debug, Clone, Default)]
pub struct Surface {
    decls: BTreeMap<String, Vec<Decl>>,
    pub parts: BTreeMap<String, Part>,
    /// Every type of a file, public or not, as one who is given a value of
    /// it without its name sees it: itself, without its constructor, then
    /// its public members. By its path and its file, since a private name
    /// is its file's own.
    pub types: BTreeMap<(String, String), Vec<(String, Decl)>>,
    /// The traits among the declarations that nothing outside implements.
    pub sealed: BTreeSet<String>,
}

/// A type or a function written in a file, by its path.
#[derive(Debug, Clone, Default)]
pub struct Part {
    /// An alias, without the `pub` of its signature.
    pub alias: Option<Decl>,
    /// The fields of a value or a class, with their types.
    pub fields: Vec<(String, String)>,
    /// The words of the functions of this name.
    pub words: Vec<String>,
}

impl std::ops::Deref for Surface {
    type Target = BTreeMap<String, Vec<Decl>>;
    fn deref(&self) -> &Self::Target {
        &self.decls
    }
}

impl std::ops::DerefMut for Surface {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.decls
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Decl {
    pub signature: String,
    /// A trait's function with no body, which an implementation must have.
    pub required: bool,
    /// Its file, relative to `src/`, and where its name starts in it.
    pub file: String,
    pub start: usize,
    /// The condition of a type (32.2) as it is written, or nothing.
    pub cond: String,
    pub fun: Fun,
    /// The words of the types a caller gets from it: what a function gives,
    /// what a lambda it takes is given, the type of a field, the supertypes
    /// of a type.
    pub given: Vec<String>,
    /// The type a caller holds: the type itself, or what a function or a
    /// property gives, with `Int` for each type parameter.
    pub held: Option<String>,
}

/// What a function's contract (32.6) speaks of, as it is written.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fun {
    /// As [`params`] gives them.
    pub params: Vec<(String, String)>,
    pub ret: String,
    pub requires: Vec<String>,
    pub ensures: Vec<String>,
    /// The end of the signature that is its contract.
    pub written: String,
}

fn kids(n: &SyntaxNode, k: SyntaxKind) -> Vec<SyntaxNode> {
    n.children().filter(|c| c.kind() == k).collect()
}

/// The parameters of a function with their types, `lazy` ones left out:
/// `inout List < Int >` for one that is `inout`.
fn params(n: &SyntaxNode) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in kids(n, SyntaxKind::PARAM_LIST).iter().flat_map(|l| kids(l, SyntaxKind::PARAM)) {
        let has = |k: SyntaxKind| p.children_with_tokens().any(|t| t.kind() == k);
        let mut parts = p.children().filter(|c| c.kind() != SyntaxKind::ANNOTATION);
        if let (Some(name), Some(ty), false) = (parts.next(), parts.next(), has(SyntaxKind::LAZY_KW)) {
            let ty = words(&ty).join(" ");
            let ty = if has(SyntaxKind::DOT3) { format!("List < {ty} >") } else { ty };
            let ty = if has(SyntaxKind::INOUT_KW) { format!("inout {ty}") } else { ty };
            out.push((name.text().to_string(), ty));
        }
    }
    out
}

/// The type or the function `n` declares.
fn part(n: &SyntaxNode, file: &str, at: &mut Part) {
    match kind_name(n).as_str() {
        "TYPE_ALIAS" => {
            let written = signature(n);
            at.alias = Some(Decl {
                signature: written.strip_prefix("pub ").unwrap_or(&written).to_string(),
                required: false,
                file: file.to_string(),
                start: 0,
                cond: condition(n),
                fun: Fun::default(),
                given: words(n),
                held: None,
            });
        }
        "FUN_DECL" => at.words.extend(words(n)),
        _ => {
            let of = |list, field| kids(n, list).into_iter().flat_map(move |l| kids(&l, field));
            let header = of(SyntaxKind::HEADER, SyntaxKind::FIELD);
            for f in header.chain(of(SyntaxKind::BODY, SyntaxKind::BODY_FIELD)) {
                let ty = f.children().find(|c| kind_name(c).ends_with("_TYPE"));
                if let (Some(name), Some(ty)) = (name_of(&f), ty) {
                    at.fields.push((name.text().to_string(), words(&ty).join(" ")));
                }
            }
        }
    }
}

fn fun(n: &SyntaxNode) -> Fun {
    let mut out = Fun { params: params(n), ..Fun::default() };
    out.ret =
        kids(n, SyntaxKind::RET_TYPE).iter().flat_map(|r| r.children().next()).map(|t| words(&t).join(" ")).collect();
    for c in kids(n, SyntaxKind::CONTRACT) {
        out.written += &format!(" {}", words(&c).join(" "));
        let ensures = c.first_token().is_some_and(|t| t.kind() == SyntaxKind::ENSURES_KW);
        let text = c.children().next().map(|e| e.text().to_string()).unwrap_or_default();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if ensures { out.ensures.push(text) } else { out.requires.push(text) }
    }
    out
}

/// The surface of a package's source files, given as paths relative to
/// `src/` with their text.
pub fn surface(files: &[(String, String)]) -> Surface {
    let mut out = Surface::default();
    let mut hidden: BTreeSet<(String, String)> = BTreeSet::new();
    let mut implemented = Vec::new();
    for (path, text) in files {
        let package = path.rsplit_once('/').map_or("", |(d, _)| d);
        let prefix = if package.is_empty() { String::new() } else { format!("{package}/") };
        let root = dovy_syntax::parse(text).syntax();
        walk(&root, path, &prefix, None, &[], &mut out);
        types(&root, path, &prefix, &[], &mut out);
        for c in root.children().filter(is_decl) {
            if let Some(name) = name_of(&c) {
                part(&c, path, out.parts.entry(format!("{prefix}{}", name.text())).or_default());
            }
            if c.kind() == SyntaxKind::EXTEND_DECL {
                implemented.extend(implementations(&c, path, &prefix).into_iter().map(|i| (prefix.clone(), i)));
            } else if let Some(name) = name_of(&c).filter(|_| !is_public(&c)) {
                hidden.insert((prefix.clone(), name.text().to_string()));
            }
        }
    }
    // What a caller cannot name, it cannot rely on.
    for (prefix, (path, words, decl)) in implemented {
        let named = |i: usize| (i == 0 || words[i - 1] != ".") && hidden.contains(&(prefix.clone(), words[i].clone()));
        if !(0..words.len()).any(named) {
            out.entry(path).or_default().push(decl);
        }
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
    k.ends_with("_DECL") || k == "BODY_FIELD" || k == "PROPERTY" || k == "SETTER" || k == "TYPE_ALIAS" || k == "VARIANT"
}

fn is_public(n: &SyntaxNode) -> bool {
    n.children()
        .filter(|c| kind_name(c) == "VISIBILITY")
        .any(|v| v.children_with_tokens().any(|t| matches!(t.kind(), SyntaxKind::PUB_KW | SyntaxKind::PROTECTED_KW)))
}

fn name_of(n: &SyntaxNode) -> Option<SyntaxNode> {
    let direct = n.children().find(|c| kind_name(c) == "NAME");
    direct.or_else(|| n.children().find(|c| kind_name(c) == "BIND_PAT")?.children().find(|c| kind_name(c) == "NAME"))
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
    // A comma after the last parameter says nothing to a caller.
    parts.join(" ").replace(" , )", " )")
}

/// The words of a node, without comments.
fn words(n: &SyntaxNode) -> Vec<String> {
    let tokens = n.descendants_with_tokens().filter_map(|e| e.into_token());
    tokens.filter(|t| !t.kind().is_trivia()).map(|t| t.text().to_string()).collect()
}

/// The traits `extend Point: Show, Area { ... }` implements, each as a
/// declaration `Point: Show`, with the words of the type and the trait.
fn implementations(n: &SyntaxNode, file: &str, prefix: &str) -> Vec<(String, Vec<String>, Decl)> {
    let parts: Vec<SyntaxNode> = n.children().filter(|c| c.kind() != SyntaxKind::ANNOTATION).collect();
    let Some(ty) = parts.iter().find(|c| c.kind() != SyntaxKind::TYPE_PARAMS) else { return Vec::new() };
    let Some(parents) = parts.iter().find(|c| c.kind() == SyntaxKind::PARENTS) else { return Vec::new() };
    let mut out = Vec::new();
    // The trait alone: what `by` delegates to is the block's own affair.
    for t in parents.children().filter_map(|p| p.children().next()) {
        let mut signature = vec!["extend".to_string()];
        for part in parts.iter().filter(|p| p.kind() != SyntaxKind::BODY) {
            if part == parents {
                signature.push(":".into());
                signature.extend(words(&t));
            } else {
                signature.extend(words(part));
            }
        }
        let decl = Decl {
            signature: signature.join(" "),
            required: false,
            file: file.to_string(),
            start: t.text_range().start().into(),
            cond: String::new(),
            fun: Fun::default(),
            given: Vec::new(),
            held: None,
        };
        let both = words(ty).into_iter().chain([":".to_string()]).chain(words(&t)).collect();
        out.push((format!("{prefix}{}: {}", words(ty).concat(), words(&t).concat()), both, decl));
    }
    out
}

/// What a type alias writes after `where`, on one line.
fn condition(n: &SyntaxNode) -> String {
    let clause = n.children().find(|c| n.kind() == SyntaxKind::TYPE_ALIAS && c.kind() == SyntaxKind::WHERE_CLAUSE);
    let text = clause.and_then(|c| c.children().next()).map(|e| e.text().to_string()).unwrap_or_default();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The public declarations of `node`, the body of a declaration of kind
/// `of` or a file.
fn walk(node: &SyntaxNode, file: &str, prefix: &str, of: Option<&str>, generics: &[String], out: &mut Surface) {
    // A trait's members and an enum's variants are as public as it is.
    let all_public = matches!(of, Some("TRAIT_DECL" | "ENUM_DECL"));
    for c in node.children() {
        if !is_decl(&c) {
            // Variants sit in a list inside an enum's body.
            if kind_name(&c) == "VARIANT_LIST" {
                walk(&c, file, prefix, of, generics, out);
            }
            continue;
        }
        // The members of `extend List<Int> { ... }`, as `List<Int>.name`.
        if c.kind() == SyntaxKind::EXTEND_DECL {
            let ty = c.children().find(|t| !matches!(t.kind(), SyntaxKind::ANNOTATION | SyntaxKind::TYPE_PARAMS));
            let body = c.children().find(|b| b.kind() == SyntaxKind::BODY);
            if let (Some(ty), Some(body)) = (ty, body) {
                let ty: String = ty.text().to_string().split_whitespace().collect();
                let mine = type_params(&c);
                walk(&body, file, &format!("{prefix}{ty}."), Some("EXTEND_DECL"), &mine, out);
            }
            continue;
        }
        if !(all_public || is_public(&c)) {
            continue;
        }
        let Some(name) = name_of(&c) else { continue };
        let kind = kind_name(&c);
        let name = name.text().to_string();
        let mine: Vec<String> = generics.iter().cloned().chain(type_params(&c)).collect();
        let d = decl(&c, file, prefix, of, &mine);
        out.entry(format!("{prefix}{name}")).or_default().push(d);
        if let Some(body) = c.children().find(|b| kind_name(b) == "BODY") {
            walk(&body, file, &format!("{prefix}{name}."), Some(&kind), &mine, out);
        }
    }
}

/// The declaration `c`, a member of one of kind `of` or of a file.
fn decl(c: &SyntaxNode, file: &str, prefix: &str, of: Option<&str>, generics: &[String]) -> Decl {
    let kind = kind_name(c);
    let bodiless = !c.children().any(|b| kind_name(&b) == "FUN_BODY");
    Decl {
        signature: signature(c),
        required: of == Some("TRAIT_DECL") && matches!(kind.as_str(), "FUN_DECL" | "PROPERTY") && bodiless,
        file: file.to_string(),
        start: name_of(c).map_or(0, |n| n.text_range().start().into()),
        cond: condition(c),
        fun: if kind == "FUN_DECL" { fun(c) } else { Fun::default() },
        given: given(c),
        held: held(c, prefix, generics),
    }
}

fn is_type(n: &SyntaxNode) -> bool {
    matches!(kind_name(n).as_str(), "CLASS_DECL" | "VALUE_DECL" | "ENUM_DECL" | "TRAIT_DECL")
}

/// The names of the type parameters `n` declares.
fn type_params(n: &SyntaxNode) -> Vec<String> {
    let all = kids(n, SyntaxKind::TYPE_PARAMS);
    all.iter().flat_map(|l| l.children()).filter_map(|p| words(&p).into_iter().next()).collect()
}

/// The type written in a field, a property or a constant.
fn type_of(n: &SyntaxNode) -> Option<SyntaxNode> {
    let direct = n.children().find(|c| kind_name(c).ends_with("_TYPE") && c.kind() != SyntaxKind::RET_TYPE);
    direct.or_else(|| kids(n, SyntaxKind::RET_TYPE).first()?.children().next())
}

/// The fields of a type's header that its users see.
fn header(n: &SyntaxNode) -> Vec<SyntaxNode> {
    let data = kids(n, SyntaxKind::ANNOTATION).iter().any(|a| words(a).concat() == "@Data");
    let open = kind_name(n) == "VALUE_DECL" || data;
    let fields = kids(n, SyntaxKind::HEADER).into_iter().flat_map(|h| kids(&h, SyntaxKind::FIELD));
    fields.filter(|f| open || is_public(f)).collect()
}

/// See [`Decl::given`].
fn given(n: &SyntaxNode) -> Vec<String> {
    let kind = kind_name(n);
    match kind.as_str() {
        "FUN_DECL" => {
            let mut out: Vec<String> = kids(n, SyntaxKind::RET_TYPE).iter().flat_map(words).collect();
            let params = kids(n, SyntaxKind::PARAM_LIST);
            for ty in params.iter().flat_map(|l| kids(l, SyntaxKind::PARAM)).filter_map(|p| type_of(&p)) {
                let ty = words(&ty);
                if ty.iter().any(|w| w == "->") {
                    out.extend(ty);
                }
            }
            out
        }
        "VARIANT" | "TYPE_ALIAS" => words(n),
        _ if is_type(n) => {
            let parents = kids(n, SyntaxKind::PARENTS);
            let fields = header(n).into_iter().filter_map(|f| type_of(&f));
            parents.iter().flat_map(words).chain(fields.flat_map(|t| words(&t))).collect()
        }
        _ => type_of(n).map(|t| words(&t)).unwrap_or_default(),
    }
}

/// See [`Decl::held`].
fn held(n: &SyntaxNode, prefix: &str, generics: &[String]) -> Option<String> {
    let kind = kind_name(n);
    if matches!(kind.as_str(), "CLASS_DECL" | "VALUE_DECL" | "ENUM_DECL") {
        // `Parser.Position`, from the prefix `json/Parser.`.
        let owner = prefix.rsplit('/').next().unwrap_or_default();
        let args = vec!["Int"; type_params(n).len()].join(", ");
        let args = if args.is_empty() { args } else { format!("<{args}>") };
        // A type inside a generic one has no name to write here.
        let inside = generics.len() > type_params(n).len();
        return (!inside)
            .then(|| format!("{owner}{}{args}", name_of(n).map(|n| n.text().to_string()).unwrap_or_default()));
    }
    let ty = match kind.as_str() {
        "FUN_DECL" => kids(n, SyntaxKind::RET_TYPE).first()?.children().next()?,
        "PROPERTY" => type_of(n)?,
        _ => return None,
    };
    let all = words(&ty);
    let named = |w: String| if generics.contains(&w) { "Int".to_string() } else { w };
    (!all.iter().any(|w| w == "Self")).then(|| all.into_iter().map(named).collect::<Vec<_>>().join(" "))
}

/// Every type of `node`, for [`Surface::types`].
fn types(node: &SyntaxNode, file: &str, prefix: &str, generics: &[String], out: &mut Surface) {
    for c in node.children() {
        let alias = c.kind() == SyntaxKind::TYPE_ALIAS;
        let Some(name) = name_of(&c).filter(|_| alias || is_type(&c)) else { continue };
        let path = format!("{prefix}{}", name.text());
        let mine: Vec<String> = generics.iter().cloned().chain(type_params(&c)).collect();
        let mut itself = decl(&c, file, prefix, None, &mine);
        let mut members = Surface::default();
        if !alias {
            // Who has no name for it neither makes nor extends one.
            let parts = c.children_with_tokens().take_while(|t| kind_name_of(t) != "BODY");
            let seen = parts.filter(|t| {
                !t.kind().is_trivia()
                    && !matches!(kind_name_of(t).as_str(), "HEADER" | "VISIBILITY")
                    && !t.as_token().is_some_and(|t| t.text() == "open")
            });
            let text = |t: NodeOrToken<SyntaxNode, dovy_syntax::SyntaxToken>| match t {
                NodeOrToken::Token(t) => vec![t.text().to_string()],
                NodeOrToken::Node(n) => words(&n),
            };
            itself.signature = seen.flat_map(text).collect::<Vec<_>>().join(" ");
            for f in header(&c) {
                if let Some(name) = name_of(&f) {
                    let d = decl(&f, file, prefix, None, &mine);
                    members.entry(format!("{path}.{}", name.text())).or_default().push(d);
                }
            }
            if let Some(body) = c.children().find(|b| b.kind() == SyntaxKind::BODY) {
                walk(&body, file, &format!("{path}."), Some(&kind_name(&c)), &mine, &mut members);
                types(&body, file, &format!("{path}."), &mine, out);
            }
        }
        let members = members.decls.into_iter().flat_map(|(p, all)| all.into_iter().map(move |d| (p.clone(), d)));
        let all = [(path.clone(), itself)].into_iter().chain(members).collect();
        out.types.insert((path, file.to_string()), all);
    }
}

fn kind_name_of(t: &NodeOrToken<SyntaxNode, dovy_syntax::SyntaxToken>) -> String {
    format!("{:?}", t.kind())
}

/// Whether going from `old` to `new` allows a breaking change: a new major
/// version, or before 1.0 a new minor one.
pub fn may_break(old: &dovy_pkg::version::Version, new: &dovy_pkg::version::Version) -> bool {
    if old.major == 0 { new.major > 0 || new.minor > old.minor } else { new.major > old.major }
}

/// The first version after `last` that may break it.
pub fn next_breaking(last: &dovy_pkg::version::Version) -> String {
    if last.major == 0 { format!("0.{}.0", last.minor + 1) } else { format!("{}.0.0", last.major + 1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `new` breaks of `old`, a line each.
    fn breaking(old: &Surface, new: &Surface) -> Vec<String> {
        let all = crate::compat::signatures(old, new);
        let breaking = all.iter().filter(|c| c.verdict == crate::compat::Verdict::Breaking);
        breaking.map(|c| format!("{}: {}", c.name, c.what)).collect()
    }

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
        assert_eq!(s["json/add"][0].signature, "pub fun add ( a : Int , b : Int ) : Int");
        assert_eq!(s["json/LIMIT"][0].signature, "pub let LIMIT : Int");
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
        assert!(b[0].starts_with("json/Color.Red: removed"), "{b:?}");
        assert!(b[1].starts_with("json/add: `pub fun add"), "{b:?}");
        let v = |s: &str| dovy_pkg::version::Version::parse(s).unwrap();
        assert!(may_break(&v("1.4.0"), &v("2.0.0")) && !may_break(&v("1.4.0"), &v("1.5.0")));
        assert!(may_break(&v("0.4.2"), &v("0.5.0")) && !may_break(&v("0.4.2"), &v("0.4.3")));
    }

    /// The packages of the standard library that may still change in a
    /// minor release, as spec 17.9 lists them on one line.
    fn changing(root: &std::path::Path) -> Vec<String> {
        let spec = std::fs::read_to_string(root.join("spec/17-standard-library.md")).unwrap();
        let line = spec.lines().find(|l| l.starts_with("**May still change:**")).expect("the list of 17.9");
        line.split('`').skip(1).step_by(2).map(str::to_string).collect()
    }

    /// The stable APIs of the standard library (17.9, 26.3): what
    /// `stable-api.txt` records is still there, with the same signatures.
    /// `DOVY_BLESS=1` records it again, for an API added or changed on
    /// purpose; the difference then shows in the commit.
    #[test]
    fn the_stable_apis_of_the_standard_library_do_not_break() {
        fn sources(dir: &std::path::Path, prefix: &str, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let path = e.unwrap().path();
                let name = format!("{prefix}/{}", path.file_name().unwrap().to_str().unwrap());
                if path.is_dir() {
                    sources(&path, &name, out);
                } else if name.ends_with(".dovy") && !name.ends_with("_test.dovy") {
                    out.push((name, std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let changing = changing(&root);
        for name in &changing {
            assert!(root.join("std").join(name).is_dir(), "17.9 names `{name}`, which is not a package of std/");
        }
        let prelude = std::fs::read_to_string(root.join("crates/dovy_hir/src/prelude.dovy")).unwrap();
        let mut files = vec![("core/prelude.dovy".to_string(), prelude)];
        for e in std::fs::read_dir(root.join("std")).unwrap() {
            let path = e.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            if path.is_dir() && !changing.contains(&name) {
                sources(&path, &name, &mut files);
            }
        }
        files.sort();
        let mut now = surface(&files);
        // Names with two underscores are the compiler's.
        now.retain(|path, _| !path.contains("/__") && !path.contains(".__"));
        let recorded = root.join("crates/dovy_cli/tests/stable-api.txt");
        if std::env::var_os("DOVY_BLESS").is_some() {
            let lines = now.iter().flat_map(|(p, sigs)| sigs.iter().map(move |s| format!("{p}\t{}\n", s.signature)));
            std::fs::write(&recorded, lines.collect::<String>()).unwrap();
            return;
        }
        let bodied = |path: &str, sig: &str| {
            now.get(path).is_some_and(|all| all.iter().any(|d| d.signature == sig && !d.required))
        };
        let mut old = Surface::default();
        for line in std::fs::read_to_string(&recorded).unwrap().lines() {
            let (path, sig) = line.split_once('\t').unwrap();
            // A package that joined the list is no longer held to it.
            if !changing.iter().any(|c| path.starts_with(&format!("{c}/"))) {
                old.entry(path.to_string()).or_default().push(Decl {
                    signature: sig.to_string(),
                    // The record does not say which had a body: none is told
                    // to have lost it or to have been given one.
                    required: !bodied(path, sig),
                    file: String::new(),
                    start: 0,
                    cond: String::new(),
                    fun: Fun::default(),
                    given: Vec::new(),
                    held: None,
                });
            }
        }
        let broken = breaking(&old, &now);
        assert!(
            broken.is_empty(),
            "stable APIs changed (spec 17.9). Keep them, with `@Deprecated` where they should go, or record the change \
             with DOVY_BLESS=1 and a line in spec/decisions.md:\n{}",
            broken.join("\n")
        );
    }
}

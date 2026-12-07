// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::ast::{AstNode, StringPart};
use crate::{SyntaxKind, parse, parse_snippet};

fn ok(text: &str) -> crate::Parse {
    let parse = parse_snippet(text);
    assert_eq!(parse.syntax().text().to_string(), text, "the tree must be lossless");
    assert!(parse.errors().is_empty(), "unexpected errors in:\n{text}\n{}", parse.debug_tree());
    parse
}

fn kinds(parse: &crate::Parse) -> Vec<SyntaxKind> {
    parse.syntax().descendants().map(|n| n.kind()).collect()
}

#[test]
fn hello_world() {
    let parse = parse("fun main() {\n    print(\"Hello, Dovy\")\n}\n");
    assert!(parse.errors().is_empty(), "{}", parse.debug_tree());
    let f = parse.tree().functions().next().unwrap();
    assert_eq!(f.name().unwrap().text(), "main");
    let block = f.body().unwrap().block().unwrap();
    assert_eq!(block.stmts().count(), 1);
}

#[test]
fn line_breaks_end_statements() {
    let p = ok(
        "let a = 1\n-a\nlet total = price +\n    tax\nlet names = users\n    .filter { it.active }\n    .map { it.name }\n",
    );
    let stmts: Vec<_> = p.syntax().children().map(|n| n.kind()).collect();
    assert_eq!(stmts, [SyntaxKind::LOCAL_DECL, SyntaxKind::EXPR_STMT, SyntaxKind::LOCAL_DECL, SyntaxKind::LOCAL_DECL]);
}

#[test]
fn line_breaks_inside_parens_are_ignored() {
    ok("connect(\n    \"db\",\n    timeout = 2s,\n)\n");
}

#[test]
fn two_statements_on_one_line_is_an_error() {
    let p = parse_snippet("let a = 1 let b = 2\n");
    assert_eq!(p.errors().len(), 1);
    assert_eq!(p.syntax().text().to_string(), "let a = 1 let b = 2\n");
}

#[test]
fn generics_and_comparisons() {
    let p = ok("let a = foo<Int>(x)\nlet b = a < b\nlet c: Map<String, List<Int>> = [:]\nlet d = x >> 2\n");
    assert!(kinds(&p).contains(&SyntaxKind::TYPE_ARGS));
    let p = ok("let ok = a < b and c > d\n");
    assert!(!kinds(&p).contains(&SyntaxKind::TYPE_ARGS));
}

#[test]
fn coalesce_binds_tighter_than_arithmetic() {
    let p = ok("let s = a ?? \"x\" + m\n");
    let bin = p.syntax().descendants().find(|n| n.kind() == SyntaxKind::BIN_EXPR).unwrap();
    // The outer expression is `+`, whose left operand is the `??`.
    assert!(bin.text().to_string().ends_with("+ m"));
    assert_eq!(bin.first_child().unwrap().kind(), SyntaxKind::BIN_EXPR);
}

#[test]
fn trailing_lambda_not_in_heads() {
    let p = ok("if xs.isEmpty {\n    return\n}\nfor x in xs.filter({ it > 0 }) {\n}\n");
    let _ = p;
    let p = parse_snippet("for x in items {\n    print(x)\n}\n");
    assert!(p.errors().is_empty());
    assert!(kinds(&p).contains(&SyntaxKind::FOR_STMT));
}

#[test]
fn receivers() {
    let p = ok(
        "fun List<T>.second<T>(): T? = self[1]\nfun String?.orEmpty(): String = self ?? \"\"\nfun max<T: Ord>(a: T, b: T): T = if a > b then a else b\n",
    );
    let receivers = p.syntax().descendants().filter(|n| n.kind() == SyntaxKind::RECEIVER).count();
    assert_eq!(receivers, 2);
    let old = crate::parse("fun <T> List<T>.second(): T? = self[1]\n");
    assert_eq!(old.errors().len(), 1);
}

#[test]
fn any_and_some_types() {
    let p = ok(
        "fun f(a: any Shape, b: some Show, c: List<any Repo<User>>, d: any Error?) {}\nlet any = 1\nlet some = any\n",
    );
    let count = |k| p.syntax().descendants().filter(|n| n.kind() == k).count();
    assert_eq!(count(SyntaxKind::ANY_TYPE), 3);
    assert_eq!(count(SyntaxKind::SOME_TYPE), 1);
    // `any R?` is `(any R)?`.
    let nullable = p.syntax().descendants().find(|n| n.kind() == SyntaxKind::NULLABLE_TYPE).unwrap();
    assert_eq!(nullable.first_child().unwrap().kind(), SyntaxKind::ANY_TYPE);
}

#[test]
fn top_level_extension_property() {
    let p = ok("get String.isBlank = trim().isEmpty\nget List<Int>.total: Int { sum() }\n");
    let props = p.syntax().children().filter(|n| n.kind() == SyntaxKind::PROPERTY).count();
    assert_eq!(props, 2, "{}", p.debug_tree());
    let bare = parse_snippet("get answer = 42\n");
    assert!(bare.errors().iter().any(|e| e.message.contains("extends a type")), "{}", bare.debug_tree());
}

#[test]
fn declarations() {
    ok(r##"
value Point(x: f64, y: f64)
class Account(id: Int, var balance: Money) : Entity, Show {
    pub(read) var count = 0
    get isEmpty: Bool = count == 0
    set balance(v) {
        require(v >= 0)
        field = v
    }
    init {
        count = 1
    }
    override fun show(): String = "Account $id"
}
shared open class Cache<K: Hash, V>(cap: Int)
trait Shape {
    fun area(): f64
}
enum Color {
    Red, Green
    Blue
    fun hex(): String = match self {
        Red -> "#f00"
        else -> "?"
    }
}
enum Result<T, E: Error> {
    Ok(T)
    Err(error: E)
}
extend<T> List<T> : Show where T: Show {
}
type Handler = (Request) -> Response?
const MAX_RETRIES = 3
annotation Route(path: String) on fun
@Get("/{id}") pub fun find(@Path id: Int): Result<Todo?> = repo.find(id)
test "addition" {
    assert 1 + 1 == 2, "math"
}
"##);
}

#[test]
fn expressions() {
    ok(r#"
let a = -x ** 2
let b = user?.address?.city ?? "unknown"
let c = items[0]?[1]
let d = load()?.value
let e = x is Some(v) and y is not null
let f = 0..<count
let g = match {
    x > 0 -> "positive"
    else -> "other"
}
let h = { a, b -> a + b }
let i = {
    let base = width * height
    base + margin * 2
}
let j = pair.0
let k = "Price: ${price:.2} for $name"
let l = [1, 2, 3]
let m = ["a": 1, "b": 2]
let n = (1, "one")
let o = async { fetch(url) }
let q = await task
let r = (x as? Int) ?? 0
let s = not done
let t = 'a'
let u = seq {
    yield(1)
}
outer: for (i, x) in xs.indexed() {
    if x == 0 then break outer
}
(a, b) = (b, a + b)
count += 1
use file = File.open(path)?
"#);
}

#[test]
fn strings() {
    let p = ok("let s = \"\"\"\n    select id\n      from users\n    \"\"\"\nlet t = \"tab\\t\\u{1F600}\\$x\"\n");
    let lits: Vec<_> = p.syntax().descendants().filter_map(crate::ast::StringLit::cast).collect();
    assert_eq!(lits[0].value().unwrap(), "select id\n  from users");
    assert_eq!(lits[1].value().unwrap(), "tab\t\u{1F600}$x");
    let p = ok("let u = \"a ${b} c $d\"\n");
    let lit = p.syntax().descendants().find_map(crate::ast::StringLit::cast).unwrap();
    let parts = lit.parts();
    assert!(matches!(&parts[0], StringPart::Text(t) if t == "a "));
    assert!(matches!(&parts[1], StringPart::Interp(_)));
    assert_eq!(parts.len(), 4);
}

#[test]
fn errors_recover() {
    let text = "fun broken( {\n}\nfun fine() {\n    print(\"ok\")\n}\n";
    let p = parse(text);
    assert_eq!(p.syntax().text().to_string(), text);
    assert!(!p.errors().is_empty());
    assert!(p.tree().functions().any(|f| f.name().is_some_and(|n| n.text() == "fine")));
}

/// Every Dovy example in the specification parses. `...` stands for elided
/// code in the examples, so it is replaced before parsing; the lists of
/// literals in chapter 1 are illustrations, not code.
#[test]
fn spec_examples() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![root.join("SPEC.md"), root.join("README.md")];
    for entry in std::fs::read_dir(root.join("spec")).unwrap() {
        files.push(entry.unwrap().path());
    }
    files.sort();
    let mut failures = Vec::new();
    let mut count = 0;
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let mut in_block = false;
        let mut block = String::new();
        let mut start_line = 0;
        for (n, line) in text.lines().enumerate() {
            // Dovy blocks are tagged `kotlin dovy`: GitHub highlights them as
            // Kotlin, the closest language it knows, and `dovy` marks them.
            if !in_block && matches!(line.trim_start(), "```dovy" | "```kotlin dovy") {
                in_block = true;
                block.clear();
                start_line = n + 2;
            } else if in_block && line.trim_start() == "```" {
                in_block = false;
                count += 1;
                let name = file.file_name().unwrap().to_string_lossy().to_string();
                if name == "01-lexical.md" && block.lines().count() == 1 && block.contains("   ") {
                    continue;
                }
                let block = elide(&block);
                let p = parse_snippet(&block);
                assert_eq!(p.syntax().text().to_string(), block);
                if let Some(e) = p.errors().first() {
                    let line = block[..e.range.start().into()].matches('\n').count();
                    let shown = block.lines().nth(line).unwrap_or("").trim();
                    failures.push(format!("{}:{}: {}\n    {}", name, start_line + line, e.message, shown));
                }
            } else if in_block {
                block.push_str(line);
                block.push('\n');
            }
        }
    }
    let report = failures.join("\n");
    std::fs::write(std::env::temp_dir().join("dovy-spec-examples.txt"), &report).ok();
    assert!(count > 100, "found only {count} examples");
    assert!(failures.is_empty(), "{} of {count} examples fail to parse:\n{report}", failures.len());
}

/// Replace the `...` placeholders of documentation examples.
fn elide(block: &str) -> String {
    block
        .lines()
        .map(|line| {
            let line = line.replace("{ ... }", "{ }").replace("= ...", "= todo()");
            if line.trim() == "..." { String::new() } else { line }
        })
        .map(|l| l + "\n")
        .collect()
}

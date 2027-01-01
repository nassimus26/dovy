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
/// literals in chapter 1 are illustrations, not code. A block tagged
/// `kotlin dovy design` shows syntax that is designed but not parsed yet:
/// it must still fail to parse, so that the tag is changed once it does. A
/// block tagged `kotlin dovy unbuilt` parses, but the compiler refuses it
/// until the feature is built.
#[test]
fn spec_examples() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut files = vec![root.join("SPEC.md"), root.join("README.md")];
    for entry in std::fs::read_dir(root.join("spec")).unwrap() {
        let path = entry.unwrap().path();
        // `short/` holds the short versions, for the site.
        if path.is_file() {
            files.push(path);
        }
    }
    // `spec/short` holds the short versions of the chapters.
    files.retain(|f| f.is_file());
    files.sort();
    let mut failures = Vec::new();
    let mut count = 0;
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let mut in_block = false;
        let mut design = false;
        let mut block = String::new();
        let mut start_line = 0;
        for (n, line) in text.lines().enumerate() {
            // Dovy blocks are tagged `kotlin dovy`: GitHub highlights them as
            // Kotlin, the closest language it knows, and `dovy` marks them.
            if !in_block
                && matches!(
                    line.trim_start(),
                    "```dovy" | "```kotlin dovy" | "```kotlin dovy design" | "```kotlin dovy unbuilt"
                )
            {
                in_block = true;
                design = line.trim_start().ends_with("design");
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
                if design {
                    if p.errors().is_empty() {
                        failures.push(format!(
                            "{name}:{start_line}: this `kotlin dovy design` block parses now; tag it `kotlin dovy` if it is built, or `kotlin dovy unbuilt`"
                        ));
                    }
                } else if let Some(e) = p.errors().first() {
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

/// The formatter on every Dovy file of the repository: it succeeds, keeps
/// the tokens (checked inside `format`), and formats its own output to
/// itself.
#[test]
fn formatter_is_stable_on_the_repository() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut files = vec![root.join("src/compiler-rs/dovy_hir/src/prelude.dovy")];
    for dir in ["tests/conformance/run", "tests/conformance/errors"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "dovy") {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut problems = Vec::new();
    let mut changed = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        if !parse(&text).errors().is_empty() {
            continue;
        }
        match crate::format::format(&text) {
            Err(e) => problems.push(format!("{}: {e}", f.display())),
            Ok(once) => {
                if once != text {
                    changed.push(f.display().to_string());
                    std::fs::write(std::env::temp_dir().join("dovy-fmt").join(f.file_name().unwrap()), &once).ok();
                }
                match crate::format::format(&once) {
                    Ok(twice) if twice == once => {}
                    Ok(_) => problems.push(format!("{}: not idempotent", f.display())),
                    Err(e) => problems.push(format!("{}: second pass: {e}", f.display())),
                }
            }
        }
    }
    // Every example of the specification, as a snippet.
    let mut examples = 0;
    for entry in std::fs::read_dir(root.join("spec")).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut block: Option<String> = None;
        for line in text.lines() {
            match &mut block {
                None if matches!(line.trim_start(), "```dovy" | "```kotlin dovy" | "```kotlin dovy unbuilt") => {
                    block = Some(String::new())
                }
                Some(b) if line.trim_start() == "```" => {
                    let code = elide(b);
                    block = None;
                    if !parse_snippet(&code).errors().is_empty() {
                        continue;
                    }
                    examples += 1;
                    match crate::format::format_snippet(&code) {
                        Err(e) => problems.push(format!("{}: {e}\n{code}", path.display())),
                        Ok(once) => match crate::format::format_snippet(&once) {
                            Ok(twice) if twice == once => {}
                            Ok(twice) => {
                                problems.push(format!("{}: not idempotent:\n{once}\n---\n{twice}", path.display()))
                            }
                            Err(e) => problems.push(format!("{}: second pass: {e}\n{once}", path.display())),
                        },
                    }
                }
                Some(b) => {
                    b.push_str(line);
                    b.push('\n');
                }
                None => {}
            }
        }
    }
    assert!(examples > 100, "{examples}");
    eprintln!("changed by the formatter: {changed:#?}");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn formatter_style() {
    let f = |s: &str| crate::format::format(s).unwrap();
    // Spaces, indentation, imports, trailing commas.
    assert_eq!(
        f(
            "import zeta.Z\nimport alpha.{ B }\nfun main( ){\nlet  x=1+2*3\n  print( x )\nlet l = [1,2,3,]\nlet m = foo(a,\nb)\n}\n"
        ),
        "import alpha.{B}\nimport zeta.Z\nfun main() {\n    let x = 1 + 2 * 3\n    print(x)\n    let l = [1, 2, 3]\n    let m = foo(\n        a,\n        b,\n    )\n}\n"
    );
    // Generics, nullable types, `?`, ranges, parents, prefix operators.
    assert_eq!(
        f("class A<T> (x : List< T >?) : B {\n    fun f(): Int? = g( - x ) ?. h ?? 0\n}\n"),
        "class A<T>(x: List<T>?) : B {\n    fun f(): Int? = g(-x)?.h ?? 0\n}\n"
    );
    // Constraints on type arguments.
    assert_eq!(
        f("value A(x: Map<@Length( 3..3 )String,@Range(0..9)   Int?>, y: List<@Email   String>)\n"),
        "value A(x: Map<@Length(3..3) String, @Range(0..9) Int?>, y: List<@Email String>)\n"
    );
    // Match arms line up; a blank line starts a new group.
    assert_eq!(
        f("fun f(n: Int) = match n {\n    0 -> \"zero\"\n    10 | 20 -> \"ten\"\n\n    else -> \"x\"\n}\n"),
        "fun f(n: Int) = match n {\n    0       -> \"zero\"\n    10 | 20 -> \"ten\"\n\n    else -> \"x\"\n}\n"
    );
    // A long line breaks after `=`, then at its longest list.
    let long = format!("fun f() = g({})\n", (0..30).map(|i| format!("a{i}")).collect::<Vec<_>>().join(", "));
    let out = f(&long);
    assert!(out.lines().all(|l| l.chars().count() <= 100), "{out}");
    assert!(out.contains("    a29,\n"), "{out}");
    // Strings, comments and continued lines are kept.
    assert_eq!(
        f("fun f() {\n    let s = \"a  ${ x }\"   // note\n    let t = a\n    + b\n}\n"),
        "fun f() {\n    let s = \"a  ${ x }\"   // note\n    let t = a\n        + b\n}\n"
    );
    // `>` `>` and `- -x` keep their meaning.
    assert_eq!(f("fun f(a: List<List<Int>>) = 1 - -2\n"), "fun f(a: List<List<Int>>) = 1 - -2\n");
    // Syntax errors are reported, not formatted.
    assert!(crate::format::format("fun (\n").is_err());
}

/// The file edited is the file parsed again; `whole` when a part does not
/// stand alone, so that no tree is spliced.
#[track_caller]
fn check_edited(text: &str, edits: &[(&str, &str)], extra: &str, whole: bool) {
    let p = crate::parse(text);
    let edits: Vec<(crate::TextRange, String)> = edits
        .iter()
        .map(|(old, new)| {
            let at = text.find(old).expect("the text edited") as u32;
            (crate::TextRange::at(at.into(), (old.len() as u32).into()), new.to_string())
        })
        .collect();
    let borrowed: Vec<_> = edits.iter().map(|(r, w)| (*r, w.as_str())).collect();
    assert_eq!(p.spliced(&borrowed, extra).is_none(), whole);
    let mut want = text.to_string();
    for (r, with) in edits.iter().rev() {
        want.replace_range(usize::from(r.start())..usize::from(r.end()), with);
    }
    want.push_str(extra);
    let full = crate::parse(&want);
    let full = if full.errors().is_empty() { full } else { crate::parse_snippet(&want) };
    let got = p.edited(&edits, extra);
    assert_eq!(got.text(), want);
    assert_eq!(got.debug_tree(), full.debug_tree());
    assert_eq!(got.syntax().text().to_string(), want);
}

#[test]
fn an_edited_file_is_the_file_parsed_again() {
    let file = "import a.{b}\n\n/// One.\nfun f(x: Int): Int = grad(x)  // end\n\n@Fused\nfun g() {\n    f(1)\n}\n";
    let more = "\nfun h(): Int = 1\n\n// Last.\npub class C {\n}\n";
    check_edited(file, &[], more, false);
    check_edited(file, &[("grad(x)", "f__g(x)")], "", false);
    check_edited(file, &[("grad(x)", "f__grad(x, 1)"), ("f(1)", "f(1) + f(2)")], more, false);
    // The end of a declaration, padded with blanks.
    check_edited(file, &[("{\n    f(1)\n}", "= f(1)\n      ")], more, false);
    // Without a line break at the end of the file.
    check_edited("fun f() = 1", &[], more, false);
    check_edited("fun f() = 1 // x", &[], more, false);
    check_edited("", &[], more, false);
    // Blanks that meet, an import after a declaration, an error, two
    // declarations for one, text that goes on where the file ends.
    check_edited(file, &[("grad(x)", "f(x) ")], more, true);
    check_edited(file, &[], "\nimport c\n", true);
    check_edited(file, &[], "\nfun h( = 1\n", true);
    check_edited(file, &[("f(1)\n}", "f(1)\n}\nfun k() {\n}")], "", true);
    check_edited("fun f() = 1", &[], " + 2\n", true);
    // An edit of a comment between declarations.
    check_edited(file, &[("// end", "// END")], "", true);
}

#[test]
fn an_edit_inside_another_gives_way_to_it() {
    let text = "fun f() = grad(grad(x))\n";
    let range = |from: u32, to: u32| crate::TextRange::new(from.into(), to.into());
    let edits = [(range(10, 23), "f__g(1, 2, 3)".to_string()), (range(15, 22), "f__g(x)".to_string())];
    assert_eq!(crate::parse(text).edited(&edits, "").text(), "fun f() = f__g(1, 2, 3)\n");
}

#[test]
fn files_parsed_together_are_those_parsed_alone() {
    let std = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
    let texts: Vec<String> = ["tensor/tensor.dovy", "ml/ml.dovy", "ml/conv.dovy", "time/time.dovy"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(std.join(f)).ok())
        .chain(["let x = 1\nprint(x)\n".to_string(), String::new(), "fun (".to_string()])
        .collect();
    assert!(texts.len() > 5);
    let files: Vec<(&str, bool)> = texts.iter().map(|t| (t.as_str(), t.starts_with("let"))).collect();
    let together = crate::parse_all(&files);
    assert_eq!(together.len(), files.len());
    for ((text, snippet), p) in files.iter().zip(&together) {
        let alone = if *snippet { crate::parse_snippet(text) } else { crate::parse(text) };
        assert_eq!(p.text(), *text);
        assert_eq!(p.debug_tree(), alone.debug_tree());
    }
}

/// `requires` and `ensures` after a signature (32.6), and nowhere else.
#[test]
fn contracts_follow_a_signature() {
    let text = "\
fun half(x: Int): Int requires x > 0 = x / 2

pub fun slice<T>(xs: List<T>, from: Int, to: Int): List<T>
    requires 0 <= from and
    from <= to
    requires (to <= xs.count)
    ensures result.count == to - from
{
    let requires = from
    let ensures = requires + 1
    return xs
}

trait Shape {
    fun area(): Int ensures result >= 0
    fun name(): String
}
";
    let p = crate::parse(text);
    assert!(p.errors().is_empty(), "{:?}", p.errors());
    let clauses: Vec<String> = p
        .syntax()
        .descendants()
        .filter(|n| n.kind() == SyntaxKind::CONTRACT)
        .map(|n| n.text().to_string().split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(
        clauses,
        [
            "requires x > 0",
            "requires 0 <= from and from <= to",
            "requires (to <= xs.count)",
            "ensures result.count == to - from",
            "ensures result >= 0"
        ]
    );
    assert_eq!(crate::format::format(text).unwrap(), text);
}

/// `where = { ... }` names an argument (19.7), the one keyword that does,
/// and `where` keeps its meaning after a signature.
#[test]
fn where_names_an_argument() {
    let p = ok("m.returns(Rates.get, 3, where = { it.from == 1 })");
    let names: Vec<String> = p
        .syntax()
        .descendants()
        .filter(|n| n.kind() == SyntaxKind::ARG)
        .filter_map(|a| a.children().find(|n| n.kind() == SyntaxKind::NAME))
        .map(|n| n.text().to_string())
        .collect();
    assert_eq!(names, ["where"]);
    let bound = parse("fun show<T>(x: T): String where T: Show = x.show()\n");
    assert!(bound.errors().is_empty(), "{:?}", bound.errors());
    assert!(!parse_snippet("f(where)").errors().is_empty());
}

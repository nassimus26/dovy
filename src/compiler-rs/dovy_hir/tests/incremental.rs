// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The incremental check gives exactly the result of a check from scratch
//! (chapter 21.3): every conformance program is edited at random, and after
//! each edit both checks run and are compared, bodies, types and
//! diagnostics. `DOVY_INCR_EDITS` sets the edits per program and
//! `DOVY_INCR_SEED` the sequence.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use dovy_hir::incremental::Session;
use dovy_hir::{Diagnostic, Hir};

/// Everything the check decides, in a form two checks can be compared by.
fn summary(hir: &Hir, diags: &[Diagnostic]) -> String {
    let mut out = String::new();
    for f in &hir.funcs {
        out += &format!("fn {} -> {:?}\n{:?}\n", f.name, f.ret, f.body);
    }
    for a in &hir.adts {
        let fields: Vec<_> = a.fields.iter().map(|f| (&f.name, f.ty)).collect();
        out += &format!("type {} {:?}\n", a.name, fields);
    }
    let mut ds: Vec<String> = diags.iter().chain(&hir.warnings).map(|d| format!("{d:?}")).collect();
    ds.sort();
    out + &ds.join("\n")
}

fn programs() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance");
    let mut out = Vec::new();
    for dir in ["run", "errors"] {
        let mut paths: Vec<_> = std::fs::read_dir(root.join(dir)).unwrap().map(|e| e.unwrap().path()).collect();
        paths.sort();
        for p in paths.into_iter().filter(|p| p.extension().is_some_and(|e| e == "dovy")) {
            out.push((p.display().to_string(), std::fs::read_to_string(&p).unwrap()));
        }
    }
    out.push(("inferred facts".into(), INFERRED.into()));
    out
}

/// A component whose `expose { }` block, in its body, declares members of
/// its type (30.2), and a body that uses them.
const EXPOSED: &str = r#"annotation View on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call ->
        call.proceed()
    }
}

@View
fun Clock(n: Int): Unit {
    expose {
        fun twice(n: Int): Int = n * 2
        let now: Int = n
    }
    print(n)
}

fun sum(c: Clock): Int = c.now + c.twice(1)

fun main() {
    Clock(1)
}
"#;

/// A program whose bodies read many facts other bodies infer: result
/// types, constants and the field types a constructor infers.
const INFERRED: &str = r#"const limit = 10
fun base() = 2
fun scale(x: Int) = x * base()
fun label() = "n=${scale(3)}"
fun pick(b: Bool) = if b { scale(1) } else { base() }

class Box(pub start: Int) {
    pub var count = start + base()
    pub let name = label()
}

value Pair(pub a: Int, pub b: Int)

fun total(p: Pair) = p.a + p.b + limit
get Pair.sum = total(self)

fun describe(b: Box) = "${b.start} ${b.count} ${b.name}"

fun first(p: Pair) = match p {
    Pair(a, _) -> a + limit
}

fun main() {
    let b = Box(1)
    print(describe(b))
    print(Pair(1, 2).sum + pick(true))
    print(label())
    print(first(Pair(5, 6)))
}
"#;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// A small edit of the kind a person makes: mostly inside bodies, which
/// is what the incremental check is for, sometimes anywhere.
fn edit(text: &str, rng: &mut Rng) -> String {
    const INSERTS: &[&str] = &[
        " ",
        "\n",
        "// note\n",
        "1",
        "0",
        "+ 1",
        "x",
        "let q = 2\n",
        "print(1)\n",
        "\"",
        ")",
        "}",
        "{",
        "null",
        "?",
        // Edits that change a type, so inferred result types change too.
        ".0",
        "\"s\" + ",
        "true",
        "[1, 2]",
        "-",
        // Edits of the types in a header.
        "Int",
        "String",
        "Float",
        ": Int",
        // Declarations that come and go.
        "\nfun extra(x: Int): Int = x\n",
        "\nfun print(x: Int) {}\n",
    ];
    let mut cut: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    cut.push(text.len());
    // Positions inside braces are inside bodies far more often than not.
    let inside: Vec<usize> =
        cut.iter().copied().filter(|&i| text[..i].matches('{').count() > text[..i].matches('}').count() + 1).collect();
    // Expression bodies: after `) =` or `get name =`, up to the line's end.
    let exprs: Vec<usize> = cut
        .iter()
        .copied()
        .filter(|&i| {
            let line = &text[text[..i].rfind('\n').map_or(0, |n| n + 1)..i];
            line.contains(") =") || (line.trim_start().starts_with("get ") && line.contains(" ="))
        })
        .collect();
    // Fields that come and go at the start of a type's header
    // (`layout(item)`).
    let headers: Vec<usize> = ["class ", "value "]
        .iter()
        .flat_map(|k| text.match_indices(k).map(|(i, _)| i))
        .filter_map(|i| {
            let line = &text[i..text[i..].find('\n').map_or(text.len(), |e| i + e)];
            line.find('(').map(|p| i + p + 1)
        })
        .collect();
    if !headers.is_empty() && rng.below(6) == 0 {
        let at = headers[rng.below(headers.len())];
        let field = ["pad: Int, ", "var pad: Int = 0, ", "pad: String, "][rng.below(3)];
        return format!("{}{}{}", &text[..at], field, &text[at..]);
    }
    let pool = match rng.below(4) {
        0 | 1 if !inside.is_empty() => &inside,
        2 if !exprs.is_empty() => &exprs,
        _ => &cut,
    };
    let at = pool[rng.below(pool.len())];
    match rng.below(3) {
        0 => {
            let end = cut.iter().copied().filter(|&e| e > at).take(1 + rng.below(4)).last().unwrap_or(at);
            format!("{}{}", &text[..at], &text[end..])
        }
        _ => format!("{}{}{}", &text[..at], INSERTS[rng.below(INSERTS.len())], &text[at..]),
    }
}

#[test]
fn incremental_check_equals_a_check_from_scratch() {
    let edits: usize = std::env::var("DOVY_INCR_EDITS").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
    let seed: u64 = std::env::var("DOVY_INCR_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(7);
    let (reused, signatures) = (AtomicUsize::new(0), AtomicUsize::new(0));
    // `DOVY_INCR_PROGRAM=name` runs that program alone, printing each
    // check's work.
    // `DOVY_INCR_AT=number` edits it as when it had that place among the
    // programs, to see again what a run found before more were added.
    let only = std::env::var("DOVY_INCR_PROGRAM").ok();
    // The runners check a program on each of their processors; a
    // developer's machine checks one at a time.
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let at_once = if only.is_none() && std::env::var_os("CI").is_some() { cores } else { 1 };
    let programs = programs();
    let next = AtomicUsize::new(0);
    let work = || {
        loop {
            let n = next.fetch_add(1, Ordering::Relaxed);
            let Some((path, original)) = programs.get(n) else { break };
            let n: usize = std::env::var("DOVY_INCR_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(n);
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (n as u64 + 1));
            if only.as_ref().is_some_and(|o| !path.contains(o.as_str())) {
                continue;
            }
            let mut session = Session::new();
            let mut text = original.clone();
            let mut previous = String::new();
            for step in 0..=edits {
                if step > 0 {
                    previous = std::mem::take(&mut text);
                    text = edit(&previous, &mut rng);
                }
                let (hir, diags) = session.check(&[&text]);
                if only.is_some() {
                    eprintln!("edit {step}: {:?}", session.stats());
                }
                reused.fetch_add(session.stats().reused, Ordering::Relaxed);
                signatures.fetch_add(usize::from(session.stats().signatures_changed > 0), Ordering::Relaxed);
                let incremental = summary(&hir, &diags);
                let (hir, diags) = session.check_from_scratch(&[&text]);
                let scratch = summary(&hir, &diags);
                if incremental != scratch {
                    let dir = std::env::temp_dir().join(format!("dovy-incr-{n}"));
                    std::fs::create_dir_all(&dir).unwrap();
                    std::fs::write(dir.join("program.dovy"), &text).unwrap();
                    std::fs::write(dir.join("previous.dovy"), &previous).unwrap();
                    std::fs::write(dir.join("incremental.txt"), &incremental).unwrap();
                    std::fs::write(dir.join("scratch.txt"), &scratch).unwrap();
                    panic!("{path}, edit {step}: the incremental check differs; see {}", dir.display());
                }
            }
        }
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..at_once).map(|_| scope.spawn(work)).collect();
        for worker in workers {
            if let Err(e) = worker.join() {
                std::panic::resume_unwind(e);
            }
        }
    });
    let (reused, signatures) = (reused.into_inner(), signatures.into_inner());
    assert!(reused > 0 || only.is_some(), "no body was ever reused");
    eprintln!("checks after a signature-only change: {signatures}");
}

#[test]
fn a_clause_that_comes_or_goes_reads_every_body_again() {
    // What the clauses of a program ask decides what is followed in every
    // body, those of the prelude too (chapter 32).
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/errors");
    let before = std::fs::read_to_string(root.join("contract_type_condition.dovy")).unwrap();
    let after = before.replace("fun bad(xs: List<Int>)", "fun bad(xs: t<Int>)");
    assert_ne!(before, after);
    let mut s = Session::new();
    for text in [&before, &after, &before] {
        let (hir, diags) = s.check(&[text]);
        let incremental = summary(&hir, &diags);
        let (hir, diags) = s.check_from_scratch(&[text]);
        assert!(incremental == summary(&hir, &diags), "the incremental check differs");
    }
}

/// A failure shows a clause and a condition as they are written: a space
/// less in one changes what the bodies that show it say, and no other body.
#[test]
fn a_space_in_a_clause_checks_the_bodies_that_show_it_again() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/run");
    let mut edits = 0;
    for name in ["contract_condition_parameters", "no_alloc_condition"] {
        let before = std::fs::read_to_string(root.join(name).with_extension("dovy")).unwrap();
        let mut s = Session::new();
        s.check(&[&before]);
        let said = |line: &str| ["requires ", "ensures ", "type "].iter().any(|w| line.trim_start().starts_with(w));
        let mut at = 0;
        for line in before.split_inclusive('\n') {
            let spaces = line.match_indices(" <").chain(line.match_indices(" >")).map(|(i, _)| i);
            for i in spaces.filter(|_| said(line)).take(1) {
                let after = format!("{}{}", &before[..at + i], &before[at + i + 1..]);
                let (hir, diags) = s.check(&[&after]);
                let got = summary(&hir, &diags);
                let (hir, diags) = s.check_from_scratch(&[&after]);
                assert!(got == summary(&hir, &diags), "{name}: a space less in `{}`", line.trim());
                edits += 1;
            }
            at += line.len();
        }
    }
    assert!(edits > 10, "{edits}");
}

/// The bodies every check makes afresh, whatever changed: the expansions
/// of the prelude's reflective functions (`TypeInfo.all`, 13.5) and the
/// members that call them, whose ids no check keeps.
fn afresh() -> usize {
    let mut s = Session::new();
    s.check(&["fun main() {}\n"]);
    s.check(&["fun main() {}\n\n"]);
    let st = s.stats();
    // A handful, whatever the size of the prelude.
    assert!(st.checked <= 4 && st.effects == st.checked && st.walked == st.checked, "{st:?}");
    st.checked
}

#[test]
fn editing_a_body_checks_that_body_alone() {
    let before = "fun double(x: Int): Int = x * 2\n\nfun half(x: Int): Int {\n    return x / 2\n}\n\nfun main() {\n    print(double(half(8)))\n}\n";
    let mut s = Session::new();
    let (_, diags) = s.check(&[before]);
    assert!(diags.is_empty(), "{diags:?}");
    assert!(s.stats().checked > 3, "the first check checks everything");

    // A new body for `half`, and a line added above it: `double` and
    // `main` are reused and moved.
    let after = before.replace("x / 2", "(x + 1) / 2").replace("fun double", "\nfun double");
    let (hir, diags) = s.check(&[&after]);
    assert!(diags.is_empty(), "{diags:?}");
    let st = s.stats();
    assert!(!st.items_changed);
    assert_eq!(st.checked, 1 + afresh(), "{st:?}");
    let main = hir.funcs.iter().find(|f| f.name == "main").unwrap();
    let first = &main.body.as_ref().unwrap().exprs[0];
    assert_eq!(&after[first.span.range], "8", "positions moved with the body");

    // A header change that declares more (a default value is a function
    // of its own): the ids move, and the bodies naming `half` are
    // checked again (`resolve(item)`).
    let header = after.replace("fun half(x: Int)", "fun half(x: Int, y: Int = 0)");
    let (hir, _) = s.check(&[&header]);
    assert!(!s.stats().items_changed && s.stats().declarations_changed > 0, "{:?}", s.stats());
    let (scratch, _) = s.check_from_scratch(&[&header]);
    assert_eq!(format!("{:?}", hir.funcs), format!("{:?}", scratch.funcs));
    // A header change of a type's member changes the items.
    let member = "class C {\n    pub fun f(): Int = 1\n}\n\nfun main() {\n    print(C().f())\n}\n";
    s.check(&[member]);
    s.check(&[&member.replace("fun f(): Int", "fun f(x: Int = 0): Int")]);
    assert!(s.stats().items_changed);
    assert_eq!(s.stats().reused, 0);
}

#[test]
fn a_changed_signature_checks_only_the_bodies_that_name_it() {
    let before = "fun scale(x: Int): Int = x * 3\n\nfun other(x: Int): Int = x + 1\n\nfun user(): Bool = scale(2) == [6].count\n\nfun main() {\n    print(user())\n    print(other(1))\n}\n";
    let mut s = Session::new();
    let (_, diags) = s.check(&[before]);
    assert!(diags.is_empty(), "{diags:?}");
    // `scale` takes and gives a `Float` now: `scale` and `user`, which
    // names it, are checked again; `other` and `main` are reused, as
    // nothing is known of the `Bool` that `user` gives.
    let changed = before.replace("fun scale(x: Int): Int = x * 3", "fun scale(x: Float): Float = x * 3.0");
    let (_, diags) = s.check(&[&changed]);
    let st = s.stats();
    assert!(!st.items_changed && st.signatures_changed == 1, "{st:?}");
    assert_eq!(st.checked, 2 + afresh(), "{st:?}");
    assert!(st.reused >= 2, "{st:?}");
    assert!(!diags.is_empty(), "`scale(2)` is a Float, compared with an Int");
    let (_, scratch) = s.check_from_scratch(&[&changed]);
    assert_eq!(diags.len(), scratch.len());
    // A nullable type changes the shape of the free function's header:
    // it counts as a function changed, like one removed and one added.
    let nullable = changed.replace("x: Float)", "x: Float?)");
    s.check(&[&nullable]);
    assert!(!s.stats().items_changed && s.stats().declarations_changed > 0, "{:?}", s.stats());
}

#[test]
fn a_changed_member_signature_checks_only_the_bodies_that_name_it() {
    let before = "class Box(pub v: Int) {\n    pub fun scaled(k: Int): Int = v * k\n    pub fun plusOne(): Int = v + 1\n}\n\nfun user(b: Box): Int = b.scaled(2)\n\nfun other(b: Box): Int = b.plusOne()\n\nfun main() {\n    let b = Box(1)\n    print(user(b) + other(b))\n}\n";
    let mut s = Session::new();
    let (_, diags) = s.check(&[before]);
    assert!(diags.is_empty(), "{diags:?}");
    // `scaled` takes a `String` now: it, `user`, which names it, and the
    // constructor, whose text is the whole class, are checked again;
    // `plusOne`, `other` and `main` are reused.
    let changed = before.replace("fun scaled(k: Int): Int = v * k", "fun scaled(k: String): Int = v");
    let (_, diags) = s.check(&[&changed]);
    let st = s.stats();
    assert!(!st.items_changed && st.signatures_changed == 1, "{st:?}");
    assert_eq!(st.checked, 3 + afresh(), "{st:?}");
    assert!(st.reused >= 3, "{st:?}");
    assert!(!diags.is_empty(), "`b.scaled(2)` gives an Int for a String");
    let (_, scratch) = s.check_from_scratch(&[&changed]);
    assert_eq!(diags.len(), scratch.len());
    // A member the language calls implicitly changes the shape.
    let compare = "class N(pub v: Int) {\n    pub fun compare(o: N): Int = v - o.v\n}\n\nfun main() {\n    print(N(1) < N(2))\n}\n";
    s.check(&[compare]);
    s.check(&[&compare.replace("compare(o: N): Int", "compare(o: N): Float")]);
    assert!(s.stats().items_changed, "{:?}", s.stats());
}

#[test]
fn a_changed_field_type_checks_only_the_bodies_that_name_it_or_its_type() {
    let before = "class Pt(pub px: Int, pub py: Int)\n\nfun getX(p: Pt): Int = p.px\n\nfun pass(p: Pt): Pt = p\n\nfun make(): Pt = Pt(1, 2)\n\nfun main() {\n    print(getX(pass(make())))\n}\n";
    let mut s = Session::new();
    let (_, diags) = s.check(&[before]);
    assert!(diags.is_empty(), "{diags:?}");
    // A body is checked again when it names a changed field, so the field
    // has a name no prelude body uses (`x` is common there). `px` is a
    // `String` now: `getX` (names it) and `make` (names `Pt`)
    // are checked again, with the constructor and the members generated
    // for `Pt` (`show`, equality); `pass` and `main` are not, and of the
    // prelude only the reflective functions of `dyn` and of views
    // (`__toDyn`, `__dynConvert`, `__viewAlign`, the `dyn` indexer and the
    // bodies that call them), which read every type, and `__setEquals`.
    let changed = before.replace("pub px: Int,", "pub px: String,");
    let (_, diags) = s.check(&[&changed]);
    let st = s.stats();
    assert!(!st.items_changed && st.signatures_changed == 1, "{st:?}");
    assert!(st.checked <= 22 && st.reused > 100, "{st:?}");
    let (_, scratch) = s.check_from_scratch(&[&changed]);
    assert_eq!(diags.len(), scratch.len());
    assert!(!diags.is_empty(), "`p.px` gives a String for an Int");
}

#[test]
fn adding_a_function_checks_only_the_bodies_that_name_it() {
    let before = "fun double(x: Int): Int = x * 2\n\nfun triple(x: Int): Int = x * 3\n\nfun main() {\n    print(double(1) + triple(2))\n}\n";
    let mut s = Session::new();
    let (_, diags) = s.check(&[before]);
    assert!(diags.is_empty(), "{diags:?}");
    // A new function before the others moves every id after it: the
    // kept bodies move with them, and nothing names `halve` yet (no prelude
    // body uses the name), so only `halve` itself is checked.
    let added = format!("fun halve(x: Int): Int = x / 2\n\n{before}");
    let (hir, diags) = s.check(&[&added]);
    let st = s.stats();
    assert!(diags.is_empty(), "{diags:?}");
    assert!(!st.items_changed && st.declarations_changed == 1, "{st:?}");
    assert_eq!(st.checked, 1 + afresh(), "{st:?}");
    let (scratch, _) = s.check_from_scratch(&[&added]);
    assert_eq!(format!("{:?}", hir.funcs), format!("{:?}", scratch.funcs));
    // Using it re-checks `main` alone; removing it again re-checks
    // nothing but what named it.
    let used = added.replace("print(double(1) + triple(2))", "print(double(1) + triple(2) + halve(4))");
    s.check(&[&used]);
    assert!(!s.stats().items_changed && s.stats().checked == 1 + afresh(), "{:?}", s.stats());
    let (hir, diags) = s.check(&[before]);
    assert!(diags.is_empty() && !s.stats().items_changed, "{:?}", s.stats());
    let (scratch, _) = s.check_from_scratch(&[before]);
    assert_eq!(format!("{:?}", hir.funcs), format!("{:?}", scratch.funcs));
}

#[test]
fn adding_a_field_checks_only_the_bodies_that_name_its_type_or_fields() {
    let before = "class Point(pub x: Int, pub y: Int)\n\nclass Name(pub text: String)\n\nfun sum(p: Point): Int = p.x + p.y\n\nfun greet(n: Name): String = n.text\n\nfun main() {\n    print(sum(Point(1, 2)))\n    print(greet(Name(\"a\")))\n}\n";
    let mut s = Session::new();
    let (_, diags) = s.check(&[before]);
    assert!(diags.is_empty(), "{diags:?}");
    // A field first in `Point` moves `x` and `y`: what reads them or
    // builds a `Point` is checked again, and `greet` is kept.
    let added = before.replace("class Point(pub x: Int", "class Point(z: Int = 0, pub x: Int");
    let (hir, diags) = s.check(&[&added]);
    let st = s.stats();
    assert!(!st.items_changed && st.declarations_changed > 0, "{st:?}");
    assert!(st.reused > 0, "{st:?}");
    let (scratch, sd) = s.check_from_scratch(&[&added]);
    assert_eq!(format!("{diags:?}"), format!("{sd:?}"));
    assert_eq!(format!("{:?}", hir.funcs), format!("{:?}", scratch.funcs));
    // Removing it again.
    let (hir, diags) = s.check(&[before]);
    assert!(diags.is_empty() && !s.stats().items_changed, "{:?}", s.stats());
    let (scratch, _) = s.check_from_scratch(&[before]);
    assert_eq!(format!("{:?}", hir.funcs), format!("{:?}", scratch.funcs));
}

#[test]
fn a_changed_inferred_result_type_checks_its_readers_again() {
    let before = "fun size() = 3\n\nfun twice(): Int = size() * 2\n\nfun main() {\n    print(twice())\n}\n";
    let mut s = Session::new();
    s.check(&[before]);
    // Still an `Int`, and still 3: early cut-off, `twice` is reused.
    let same = before.replace("= 3", "= 2 + 1");
    let (_, diags) = s.check(&[&same]);
    assert!(diags.is_empty());
    assert_eq!(s.stats().checked, 1 + afresh(), "{:?}", s.stats());
    // Now a `String`: `twice` reads it and is checked again, and fails.
    let changed = same.replace("= 2 + 1", "= \"4\"");
    let (_, diags) = s.check(&[&changed]);
    assert_eq!(s.stats().checked, 2 + afresh(), "{:?}", s.stats());
    assert!(!diags.is_empty());
}

#[test]
fn a_changed_inferred_field_type_checks_its_readers_again() {
    let before = "fun base() = 2\n\nclass Box {\n    pub var count = base()\n}\n\nfun show(b: Box): Int = b.count\n\nfun main() {\n    print(show(Box()))\n}\n";
    let mut s = Session::new();
    let (_, diags) = s.check(&[before]);
    assert!(diags.is_empty(), "{diags:?}");
    // `base` now gives a `String`: the constructor infers another field
    // type, and `show`, which reads the field, is checked again, with the
    // generated `Box.show()`, which reads `Box`.
    let changed = before.replace("= 2", "= \"2\"");
    let (_, diags) = s.check(&[&changed]);
    assert!(!s.stats().items_changed);
    assert_eq!(s.stats().checked, 4 + afresh(), "{:?}", s.stats());
    assert!(diags.iter().any(|d| d.message.contains("String")), "{diags:?}");
}

#[test]
fn a_changed_condition_inside_an_inferred_type_checks_its_readers_again() {
    let before = "type Port = Int where it in 1..65535\n\nclass Box<T>(pub var one: T)\n\nfun made() = Box<Int>(1)\n\nclass Holder {\n    internal let kept = Box<Int>(2)\n}\n\nfun first() {\n    made().one = 0\n}\n\nfun second(h: Holder) {\n    h.kept.one = 0\n}\n\nfun main() {\n    first()\n    second(Holder())\n}\n";
    let mut s = Session::new();
    let (_, diags) = s.check(&[before]);
    assert!(diags.is_empty(), "{diags:?}");
    // The types are the same, a `Box` of an `Int`: what is inside is not.
    let changed = before.replace("made() = Box<Int>", "made() = Box<Port>");
    let (_, diags) = s.check(&[&changed]);
    assert!(diags.len() == 1 && diags[0].message.contains("never a `Port`"), "{diags:?}");
    // Taken from the check before, it still has it.
    let (_, again) = s.check(&[&changed.replace("one = 0\n}\n\nfun second", "one = 1\n}\n\nfun second")]);
    assert!(again.is_empty(), "{again:?}");
    let field = before.replace("kept = Box<Int>", "kept = Box<Port>");
    let (_, diags) = s.check(&[&field]);
    assert!(diags.len() == 1 && diags[0].message.contains("never a `Port`"), "{diags:?}");
}

/// The lock proofs of chapter 11.6 are queries too: `effects(fn)` per
/// body, `lockOrder(program)` over them, and the walk of each body.
const LOCKS: &str = "shared class Account {\n    var balance = 0\n\n    pub fun deposit(n: Int) {\n        balance += n\n    }\n}\n\nshared class Ledger {\n    var count = 0\n\n    pub fun post(a: Account, n: Int) {\n        count += 1\n        a.deposit(n)\n    }\n}\n\nfun report(n: Int): Int {\n    return n * 2\n}\n\nfun main() {\n    let a = Account()\n    Ledger().post(a, report(3))\n}\n";

#[test]
fn editing_a_body_that_keeps_its_effects_solves_nothing_again() {
    let mut s = Session::new();
    let (_, diags) = s.check(&[LOCKS]);
    assert!(diags.is_empty(), "{diags:?}");
    let first = s.stats();
    assert!(first.lock_order_solved && first.effects > 3 && first.walked > 3, "{first:?}");

    // A new body for `report`, moved down a line, whose result is the same
    // number: the same facts, so the solution is reused, and only `report`
    // is collected and walked.
    let same = LOCKS.replace("n * 2", "2 * n").replace("fun report", "\nfun report");
    let (_, diags) = s.check(&[&same]);
    assert!(diags.is_empty(), "{diags:?}");
    let st = s.stats();
    assert!(!st.items_changed);
    let one = 1 + afresh();
    assert_eq!((st.effects, st.lock_order_solved, st.walked), (one, false, one), "{st:?}");

    // `report` now sleeps, and `post` calls it holding the lock of
    // `Ledger`: the facts change, so the program is solved again, and the
    // error is found where `post` calls it.
    let parks = same.replace("return 2 * n", "sleep(1ms)\n    return n");
    let parks = parks.replace("a.deposit(n)", "a.deposit(report(n))");
    let (_, diags) = s.check(&[&parks]);
    assert!(s.stats().lock_order_solved, "{:?}", s.stats());
    assert!(diags.iter().any(|d| d.message.contains("may park")), "{diags:?}");
    let (_, scratch) = s.check_from_scratch(&[&parks]);
    assert_eq!(format!("{diags:?}"), format!("{scratch:?}"));

    // A reused walk keeps its error, moved with its body.
    let moved = parks.replace("shared class Ledger", "\n\nshared class Ledger");
    let (_, diags) = s.check(&[&moved]);
    let (_, scratch) = s.check_from_scratch(&[&moved]);
    assert_eq!(format!("{diags:?}"), format!("{scratch:?}"));
    assert!(!s.stats().lock_order_solved);
}

#[test]
fn a_lazy_field_without_a_type_infers_the_same_after_an_edit_of_its_class() {
    // The getter of `cached` infers its result type, and its body read the
    // constructor, which reads that type: reusing the getter must not
    // check the constructor while the type is being inferred.
    let before = "class Counter(pub var n: Int) {\n    lazy let cached = n\n    pub lazy let total: Int = n * 2\n}\n\nfun main() {\n    print(Counter(2).total)\n}\n";
    let mut s = Session::new();
    let (_, diags) = s.check(&[before]);
    assert!(diags.is_empty(), "{diags:?}");
    let after = before.replace("n * 2\n", "n * 2\n\n");
    let (hir, diags) = s.check(&[&after]);
    assert!(diags.is_empty(), "{diags:?}");
    let incremental = summary(&hir, &diags);
    let (hir, diags) = s.check_from_scratch(&[&after]);
    assert_eq!(incremental, summary(&hir, &diags));
}

/// Checks `before`, then `after`, which must give what a check from
/// scratch gives.
fn same_after_an_edit(before: &str, after: &str) -> Vec<Diagnostic> {
    assert_ne!(before, after);
    let mut s = Session::new();
    s.check(&[before]);
    let (hir, diags) = s.check(&[after]);
    let incremental = summary(&hir, &diags);
    let (hir, scratch) = s.check_from_scratch(&[after]);
    assert_eq!(incremental, summary(&hir, &scratch));
    diags
}

#[test]
fn a_lazy_field_that_calls_an_edited_method_infers_its_type() {
    // `compute` is checked while the type of `square` is inferred, and
    // reads the fields of its class, which the constructor completes with
    // that type: the constructor is not made to check then.
    let before = "class Cache(pub seed: Int) {\n    lazy let square = compute()\n\n    fun compute(): Int {\n        let c = Cache(7)\n        return seed * seed + c.seed\n    }\n\n    pub fun total(): Int = square\n}\n\nfun main() {\n    print(Cache(7).total())\n}\n";
    let diags = same_after_an_edit(before, &before.replace("return seed", "return 1 + seed"));
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn an_error_in_a_lazy_field_is_said_once_after_an_edit() {
    // The constructor makes the getter of `cached` check, inside its own
    // class: the getter's error is kept with the getter alone.
    let before = "// A counter.\nclass Counter(pub var n: Int) {\n    lazy let cached = missing\n}\n\nfun main() {\n    print(Counter(2).n)\n}\n";
    let diags = same_after_an_edit(before, &before.replace("A counter", "The counter"));
    assert_eq!(diags.iter().filter(|d| d.message.contains("missing")).count(), 1, "{diags:?}");
}

#[test]
fn editing_an_annotation_checks_the_calls_of_what_it_marks_again() {
    // Whether the wrap reads `call.site` decides whether each call of
    // `leaf` passes a site, in `main`, which does not name the annotation.
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/run/wrap_call_site.dovy"),
    )
    .unwrap();
    let mut s = Session::new();
    let _ = s.check(&[&source]);
    let edited = source.replacen("target.wrap { call ->", "target.wrap { cal ->", 1);
    assert_ne!(edited, source);
    let (hir, diags) = s.check(&[&edited]);
    let incremental = summary(&hir, &diags);
    let (hir, diags) = s.check_from_scratch(&[&edited]);
    assert_eq!(incremental, summary(&hir, &diags));
}

/// `Int` and `Port` are one type, but the bodies that name a function
/// whose parameter or result gains, loses or changes a condition are
/// checked again: the check is made in them (32.8).
#[test]
fn a_changed_condition_checks_the_bodies_that_name_it_again() {
    let before = "type Port = Int where 1 <= it and it <= 65535\ntype Low = Int where 1 <= it and it <= 1023\n\nfun listen(p: Int): Int = p\n\nfun first(): Int = 8080\n\nfun user(n: Int): Int = listen(n)\n\nfun low(): Low {\n    let n = first()\n    return n\n}\n\nfun main() {\n    print(listen(0) + user(2) + low())\n}\n";
    let mut s = Session::new();
    let steps = [
        before.to_string(),
        before.replace("listen(p: Int)", "listen(p: Port)"),
        before.replace("listen(p: Int)", "listen(p: Low)"),
        before.replace("first(): Int", "first(): Port"),
        before.replace("65535", "9"),
        before.replace("listen(p: Int)", "listen(p: Port)").replace("65535", "9"),
        before.to_string(),
    ];
    for (n, text) in steps.iter().enumerate() {
        let (hir, diags) = s.check(&[text]);
        let got = summary(&hir, &diags);
        let (hir, diags) = s.check_from_scratch(&[text]);
        assert_eq!(got, summary(&hir, &diags), "step {n}");
    }
}

/// What a private function's body says of its result is read by its callers
/// (32.6): one whose body says something else has them checked again, and
/// one whose body says the same does not.
#[test]
fn a_condition_that_says_no_more_reads_every_body_again() {
    // While a condition is on fields, no body is read in groups, those of
    // the prelude too; without the field it is on nothing.
    let text = "type Span = Pair where it.low <= it.high\n\nvalue Pair(low: Int, high: Int)\n\nfun main() {}\n";
    same_after_an_edit(text, &text.replace(", high: Int", ", gh: Int"));
}

#[test]
fn what_a_body_says_of_its_result_checks_its_callers_again() {
    let before = "type Port = Int where 1 <= it and it <= 65535\n\nfun first(n: Int): Int {\n    if n < 80 {\n        return 80\n    }\n    return if n > 90 then 90 else n\n}\n\nfun second(n: Int): Int = first(n)\n\nfun low(n: Int): Port = second(n)\n\nfun main() {\n    print(low(3))\n}\n";
    let mut s = Session::new();
    s.check(&[before]);
    let (_, diags) = s.check(&[&before.replace("return 80", "return 81 - 1")]);
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(s.stats().checked, 1 + afresh(), "{:?}", s.stats());
    let steps = [
        before.to_string(),
        before.replace("return 80", "return 0"),
        before.replace("return 80", "return low(n)"),
        before.replace("= first(n)", "= first(n) - 80"),
        before.replace("fun first", "pub fun first"),
        before.replace("n > 90 then 90", "n > 90000 then 90000"),
        before.replace("return 80", "return 0").replace("then 90 else n", "then 0 else 0"),
        before.to_string(),
    ];
    for (n, text) in steps.iter().enumerate() {
        let (hir, diags) = s.check(&[text]);
        let got = summary(&hir, &diags);
        let (hir, diags) = s.check_from_scratch(&[text]);
        assert_eq!(got, summary(&hir, &diags), "step {n}");
    }
}

/// Whether every check of `add`'s body is left out, once `files` was
/// checked from the check before, which gives what one from scratch does.
fn proved_in_add(s: &mut Session, text: &str) -> bool {
    let (hir, diags) = s.check(&[text]);
    assert!(diags.is_empty(), "{diags:?}");
    let (scratch, _) = s.check_from_scratch(&[text]);
    assert_eq!(format!("{:?}", hir.funcs), format!("{:?}", scratch.funcs));
    let add = hir.funcs.iter().find(|f| f.name == "add").unwrap();
    !add.body.as_ref().unwrap().proved.is_empty()
}

#[test]
fn a_changed_call_decides_again_what_every_call_proves() {
    let text = "fun add(a: Int, b: Int): Int {\n    return a + b\n}\n\nfun one(): Int {\n    return add(1, 2)\n}\n\n\
                pub fun two(n: Int): Int {\n    return add(3, 4)\n}\n\nfun main() {\n    print(one() + two(5))\n}\n";
    let mut s = Session::new();
    assert!(proved_in_add(&mut s, text));
    // `add` is taken from the check before each time: only a call changed.
    let open = text.replace("add(3, 4)", "add(n, 4)");
    assert!(!proved_in_add(&mut s, &open), "a proof of a call that is gone was kept");
    assert!(s.stats().reused > 0 && !s.stats().items_changed);
    assert!(proved_in_add(&mut s, text));
    // Moved, and with other ids.
    let moved = format!("// First.\nfun before(): Int = 1\n\n{text}");
    assert!(proved_in_add(&mut s, &moved));
    assert!(!proved_in_add(&mut s, &moved.replace("add(3, 4)", "add(3, n)")));
    // One call more, and the last ones gone.
    let more = moved.replace("print(one()", "print(add(args(), 1) + one()") + "\npub fun args(): Int = 7\n";
    assert!(!proved_in_add(&mut s, &more));
    assert!(!proved_in_add(&mut s, &text.replace("add(1, 2)", "1").replace("add(3, 4)", "2")));
}

/// Bodies that use a member without naming it, or the type it is of, are
/// checked again when it changes: each pair is checked both ways.
#[test]
fn a_member_used_without_its_name_checks_its_users_again() {
    let pairs: &[(&str, &str, &str, &str)] = &[
        (
            "a lambda given as a trait",
            "trait Sink {\n    fun put(x: Int)\n}\n\nfun feed(s: any Sink) {\n    s.put(1)\n}\n\nfun main() {\n    feed { print(1) }\n}\n",
            "put(x: Int)",
            "put(x: Ixnt)",
        ),
        (
            "the type of the parameter of such a lambda",
            "trait Sink {\n    fun put(x: Int)\n}\n\nfun feed(s: any Sink) {\n    s.put(1)\n}\n\nfun main() {\n    feed { print(it + 1) }\n}\n",
            "put(x: Int)",
            "put(x: String)",
        ),
        ("a member an `expose` block declares", EXPOSED, "let now: Int", "let then: Int"),
        ("the type of a member an `expose` block declares", EXPOSED, "let now: Int", "let now: Int?"),
        (
            "the result of a function an `expose` block declares",
            EXPOSED,
            "fun twice(n: Int): Int",
            "fun twice(n: Int): Int?",
        ),
        (
            "`==` of values",
            "class Thing(n: Int)\n\nvalue P(x: Int)\n\nfun make(): P = P(1)\n\nfun same(): Bool = make() == make()\n\nfun main() {\n    print(same())\n}\n",
            "value P(x: Int)",
            "value P(x: Thing)",
        ),
        (
            "`==` of values inside others",
            "class Thing(n: Int)\n\nvalue P(x: Int)\n\nvalue Q(p: P)\n\nfun make(): Q = Q(P(1))\n\nfun same(): Bool = make() == make()\n\nfun main() {\n    print(same())\n}\n",
            "value P(x: Int)",
            "value P(x: Thing)",
        ),
        (
            "the key of a map",
            "class Thing(n: Int)\n\nvalue P(x: Int)\n\nfun make(): P = P(1)\n\nfun main() {\n    let m = [make(): 1]\n    print(m.count)\n}\n",
            "value P(x: Int)",
            "value P(x: Thing)",
        ),
    ];
    let mut wrong = Vec::new();
    for (what, text, from, to) in pairs {
        let other = text.replace(from, to);
        assert_ne!(*text, other, "{what}");
        for (a, b) in [(*text, other.as_str()), (other.as_str(), *text)] {
            let mut s = Session::new();
            s.check(&[a]);
            let (hir, diags) = s.check(&[b]);
            let incremental = summary(&hir, &diags);
            let (hir, diags) = s.check_from_scratch(&[b]);
            eprintln!("{what}: {} errors, {:?}", diags.len(), s.stats());
            if incremental != summary(&hir, &diags) {
                wrong.push(format!("{what}, to {}", if b == *text { from } else { to }));
            }
        }
    }
    assert!(wrong.is_empty(), "the incremental check differs:\n{}", wrong.join("\n"));
}

/// `TypeInfo.find` calls code written for the types of the program. An error
/// in one of these can leave that call without a function, and nothing says
/// so there: the body that makes the call is checked again after each edit.
#[test]
fn a_call_left_without_a_function_is_made_again() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/run/reflect_run_time_types.dovy");
    let right = std::fs::read_to_string(source).unwrap();
    let wrong = right.replace("Account = Account(", "Account = Acount(");
    assert!(wrong != right && right.contains("class Dog(name: String,"));
    let steps = [
        right.clone(),
        wrong.clone(),
        wrong.replace("(\"Nobody\")", "(\"None\")"),
        wrong.replace("class Dog(name: String,", "class Dog(pad: String, name: String,"),
        right,
    ];
    let mut s = Session::new();
    for (n, text) in steps.iter().enumerate() {
        let (hir, diags) = s.check(&[text]);
        let got = summary(&hir, &diags);
        let (hir, diags) = s.check_from_scratch(&[text]);
        assert!(got == summary(&hir, &diags), "step {n}: the incremental check differs");
    }
}

/// An import that only a body uses is used still when that body is taken
/// from the last check, wherever the import moved; and no longer once the
/// body that used it does not.
#[test]
fn the_imports_of_a_body_not_checked_again_are_used() {
    let library = "pub fun one(): Int = 1\n\npub fun two(): Int = 2\n";
    let program = |import: &str, body: &str, k: u32| {
        format!("{import}\n\nfun kept(): Int {{\n    return {body}\n}}\n\nfun main() {{\n    print(kept() + {k})\n}}\n")
    };
    let steps = [
        (program("import lib.{one, two}", "one()", 1), 1),
        (program("import lib.{one, two}", "one()", 2), 1),
        (program("import lib.{two, one}", "one()", 2), 1),
        (program("import lib.{two, one}", "two()", 2), 1),
        (program("import lib.{two, one}", "two()", 3), 1),
        (program("import lib.*", "two()", 3), 0),
        (program("import lib.*", "two()", 4), 0),
        (program("import lib.*", "2", 4), 1),
        (program("import lib as l", "l.two()", 4), 0),
        (program("import lib as l", "l.two()", 5), 0),
    ];
    let mut s = Session::new();
    s.set_packages(&["", "lib"]);
    for (n, (text, unused)) in steps.iter().enumerate() {
        let (hir, diags) = s.check(&[text, library]);
        assert!(diags.is_empty(), "step {n}: {diags:?}");
        assert_eq!(hir.warnings.len(), *unused, "step {n}: {:?}", hir.warnings);
    }
}

/// A condition that names a call of a predicate is not one over the
/// parameters: it is not left to the callers, whatever the text around it.
/// The edit is the one the random run found in this program.
#[test]
fn a_condition_over_a_call_is_not_left_to_callers() {
    let before = include_str!("../../../../tests/conformance/run/contract_foreign.dovy");
    let after = before.replacen(
        "        Err(e) -> print(\"$name: ${e.message}\")\n    }\n",
        "        Err(e) -> print(\"$name: ${e.message}\")\n \"   }\n",
        1,
    );
    let diags = same_after_an_edit(before, &after);
    assert!(diags.iter().any(|d| d.message.starts_with("unterminated string")), "{diags:?}");
}

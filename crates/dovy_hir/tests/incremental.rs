// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The incremental check gives exactly the result of a check from scratch
//! (chapter 21.3): every conformance program is edited at random, and after
//! each edit both checks run and are compared, bodies, types and
//! diagnostics. `DOVY_INCR_EDITS` sets the edits per program and
//! `DOVY_INCR_SEED` the sequence.

use std::path::Path;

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
    let mut ds: Vec<String> = diags.iter().map(|d| format!("{d:?}")).collect();
    ds.sort();
    out + &ds.join("\n")
}

fn programs() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance");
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
    let mut reused = 0;
    for (n, (path, original)) in programs().into_iter().enumerate() {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (n as u64 + 1));
        let mut session = Session::new();
        let mut text = original;
        let mut previous = String::new();
        for step in 0..=edits {
            if step > 0 {
                previous = std::mem::take(&mut text);
                text = edit(&previous, &mut rng);
            }
            let (hir, diags) = session.check(&[&text]);
            reused += session.stats().reused;
            let incremental = summary(&hir, &diags);
            let (hir, diags) = session.check_from_scratch(&[&text]);
            let scratch = summary(&hir, &diags);
            if incremental != scratch {
                let dir = std::env::temp_dir().join("dovy-incr");
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("program.dovy"), &text).unwrap();
                std::fs::write(dir.join("previous.dovy"), &previous).unwrap();
                std::fs::write(dir.join("incremental.txt"), &incremental).unwrap();
                std::fs::write(dir.join("scratch.txt"), &scratch).unwrap();
                panic!("{path}, edit {step}: the incremental check differs; see {}", dir.display());
            }
        }
    }
    assert!(reused > 0, "no body was ever reused");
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
    assert_eq!(st.checked, 1, "{st:?}");
    let main = hir.funcs.iter().find(|f| f.name == "main").unwrap();
    let first = &main.body.as_ref().unwrap().exprs[0];
    assert_eq!(&after[first.span.range], "8", "positions moved with the body");

    // A header change: nothing can be reused.
    let header = after.replace("fun half(x: Int)", "fun half(x: Int, y: Int = 0)");
    s.check(&[&header]);
    assert!(s.stats().items_changed);
    assert_eq!(s.stats().reused, 0);
}

#[test]
fn a_changed_inferred_result_type_checks_its_readers_again() {
    let before = "fun size() = 3\n\nfun twice(): Int = size() * 2\n\nfun main() {\n    print(twice())\n}\n";
    let mut s = Session::new();
    s.check(&[before]);
    // Still an `Int`: early cut-off, `twice` is reused.
    let same = before.replace("= 3", "= 4");
    let (_, diags) = s.check(&[&same]);
    assert!(diags.is_empty());
    assert_eq!(s.stats().checked, 1, "{:?}", s.stats());
    // Now a `String`: `twice` reads it and is checked again, and fails.
    let changed = same.replace("= 4", "= \"4\"");
    let (_, diags) = s.check(&[&changed]);
    assert_eq!(s.stats().checked, 2, "{:?}", s.stats());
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
    assert_eq!(s.stats().checked, 4, "{:?}", s.stats());
    assert!(diags.iter().any(|d| d.message.contains("String")), "{diags:?}");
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

    // A new body for `report`, moved down a line: the same facts, so the
    // solution is reused, and only `report` is collected and walked.
    let same = LOCKS.replace("n * 2", "n * 2 + 1").replace("fun report", "\nfun report");
    let (_, diags) = s.check(&[&same]);
    assert!(diags.is_empty(), "{diags:?}");
    let st = s.stats();
    assert!(!st.items_changed);
    assert_eq!((st.effects, st.lock_order_solved, st.walked), (1, false, 1), "{st:?}");

    // `report` now sleeps, and `post` calls it holding the lock of
    // `Ledger`: the facts change, so the program is solved again, and the
    // error is found where `post` calls it.
    let parks = same.replace("return n * 2 + 1", "sleep(1ms)\n    return n");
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

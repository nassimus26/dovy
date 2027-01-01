// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The front end on malformed and pathological input: it never panics,
//! never hangs and never overflows the stack, and the syntax tree always
//! reproduces the text. Two kinds of input:
//!
//! - hand-written pathological programs: deep nesting, long chains,
//!   unclosed constructs, garbage, huge files;
//! - seeded mutations of every conformance program: characters and
//!   tokens deleted, duplicated, swapped or inserted. The seed is fixed, so
//!   a failure reproduces; `DOVY_FUZZ_ITERATIONS` runs more of them, and
//!   `DOVY_FUZZ_SEED` another sequence.
//!
//! Everything runs on a thread with the stack the `dovy` command gives its
//! compiler thread, so the limits are tested as shipped.

use std::path::Path;
use std::time::{Duration, Instant};

const STACK: usize = 1 << 30;

/// Parse, check and, when the program is valid, lower `text` (lowering
/// runs the MIR verifier in debug builds). Panics on any invariant broken.
fn front_end(text: &str) -> usize {
    let parse = dovy_syntax::parse(text);
    assert_eq!(parse.syntax().text().to_string(), text, "the tree must reproduce the text");
    assert!(parse.errors().len() <= dovy_syntax::MAX_ERRORS + 1, "syntax errors are capped");
    let (hir, diags) = dovy_hir::check_package(std::slice::from_ref(&parse));
    if let Some(d) = diags.iter().find(|d| d.message.starts_with("internal compiler error")) {
        panic!("{} at {:?}", d.message, d.range);
    }
    if diags.is_empty() {
        let files = vec![dovy_mir::SourceFile { display: "fuzz.dovy".into(), path: "fuzz.dovy".into() }];
        let locate = |_: dovy_hir::Span| dovy_mir::Loc { file: 0, line: 1, col: 1 };
        dovy_mir::lower::lower(&hir, &["fuzz"], 8, files, &locate);
    }
    diags.len()
}

/// Run `f` on a thread with the compiler's stack, within `limit`.
fn on_compiler_thread<T: Send + 'static>(what: &str, limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> T {
    let start = Instant::now();
    let handle = std::thread::Builder::new().stack_size(STACK).spawn(f).expect("a thread");
    let out = match handle.join() {
        Ok(v) => v,
        Err(p) => std::panic::resume_unwind(p),
    };
    let took = start.elapsed();
    assert!(took < limit, "{what} took {took:?}, more than {limit:?}");
    out
}

#[test]
fn pathological_input_is_rejected_quickly() {
    let n = 50_000;
    let cases: Vec<(&str, String)> = vec![
        ("parentheses", format!("fun main() {{ let x = {}1{} }}", "(".repeat(n), ")".repeat(n))),
        ("blocks", format!("fun main() {}{}", "{ ".repeat(n), "}".repeat(n))),
        ("prefix operators", format!("fun main() {{ let x = {}1 }}", "-".repeat(n))),
        ("lists", format!("fun main() {{ let x = {}{} }}", "[".repeat(n), "]".repeat(n))),
        ("types", format!("fun f(x: {}Int{}) {{}}", "List<".repeat(n), ">".repeat(n))),
        ("unclosed", format!("fun main() {{ {}", "(".repeat(n))),
        ("closers", ")]}".repeat(n)),
        ("ifs", format!("fun main() {{ {}{} }}", "if a { ".repeat(n), "}".repeat(n))),
        ("binary chain", format!("fun main() {{ let x = {}1 }}", "1 + ".repeat(n))),
        ("member chain", format!("fun main() {{ let x = a{} }}", ".b".repeat(n))),
        ("call chain", format!("fun main() {{ let x = f{} }}", "()".repeat(n))),
        ("interpolation", format!("fun main() {{ let s = {}1{} }}", "\"${".repeat(n / 10), "}\"".repeat(n / 10))),
        ("open interpolation", format!("fun main() {{ let s = \"{}", "${\"".repeat(n / 10))),
        ("comparisons", format!("fun main() {{ let b = {}a }}", "a < ".repeat(n))),
        ("type arguments", format!("fun main() {{ f{}() }}", "<List".repeat(n))),
        ("try chain", format!("fun main() {{ let x = a{} }}", "?".repeat(n))),
        ("patterns", format!("fun main() {{ match x {{ {}y{} -> 1 }} }}", "Some(".repeat(n / 10), ")".repeat(n / 10))),
        ("unbalanced declarations", "fun a( { class B { fun c) } ] value (".repeat(n / 10)),
        ("many statements", {
            let body: String = (0..n).map(|i| format!("    let v{i} = {i} * 2 + 1\n")).collect();
            format!("fun main() {{\n{body}    print(v1)\n}}\n")
        }),
        ("many functions", {
            let funs: String = (0..n / 5).map(|i| format!("fun f{i}(x: Int): Int = x + {i}\n")).collect();
            format!("{funs}fun main() {{ print(f1(2)) }}\n")
        }),
        ("long string", format!("fun main() {{ print(\"{}\") }}", "x".repeat(1 << 22))),
        ("long line of names", format!("fun main() {{ {} }}", "a ".repeat(n))),
    ];
    for (what, text) in cases {
        let limit = Duration::from_secs(if cfg!(debug_assertions) { 60 } else { 10 });
        on_compiler_thread(what, limit, move || front_end(&text));
    }
}

#[test]
fn nesting_past_the_limit_is_one_error() {
    let deep = format!("fun main() {{ let x = {}1{} }}", "(".repeat(1000), ")".repeat(1000));
    let parse = dovy_syntax::parse(&deep);
    let nested: Vec<_> = parse.errors().iter().filter(|e| e.message.contains("nested too deeply")).collect();
    assert_eq!(nested.len(), 1, "{:?}", parse.errors());
    let fine = format!(
        "fun main() {{ let x = {}1{} }}",
        "(".repeat(dovy_syntax::MAX_NESTING as usize - 10),
        ")".repeat(dovy_syntax::MAX_NESTING as usize - 10)
    );
    assert!(dovy_syntax::parse(&fine).errors().is_empty());
}

/// A small, fixed generator: the same seed gives the same mutations on
/// every machine.
struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Fragments a mutation inserts: the tokens that open and close
/// constructs, and the ones recovery has to handle.
const FRAGMENTS: &[&str] = &[
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    "<",
    ">",
    "\"",
    "${",
    "'",
    "?",
    "??",
    "?.",
    ".",
    ",",
    ":",
    "=",
    "->",
    "&",
    "...",
    "\n",
    " ",
    "fun ",
    "class ",
    "value ",
    "enum ",
    "trait ",
    "let ",
    "var ",
    "if ",
    "else ",
    "match ",
    "for ",
    "in ",
    "while ",
    "return ",
    "use ",
    "inout ",
    "async ",
    "await ",
    "self",
    "null",
    "_",
    "0",
    "1.5",
    "\"text\"",
    "x",
    "List<Int>",
    "// comment\n",
    "/* open",
    "*/",
    "@",
    "#",
    "\\",
    "é",
    "\u{0}",
];

fn mutate(text: &str, rng: &mut XorShift) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(chars.len() + 1);
        match rng.below(5) {
            0 if !chars.is_empty() => {
                let len = 1 + rng.below(8);
                let end = (at + len).min(chars.len());
                chars.drain(at.min(chars.len())..end);
            }
            1 if !chars.is_empty() => {
                let from = rng.below(chars.len());
                let len = (1 + rng.below(40)).min(chars.len() - from);
                let piece: Vec<char> = chars[from..from + len].to_vec();
                let at = at.min(chars.len());
                chars.splice(at..at, piece);
            }
            2 if chars.len() > 1 => {
                let other = rng.below(chars.len());
                let at = at.min(chars.len() - 1);
                chars.swap(at, other);
            }
            _ => {
                let f = FRAGMENTS[rng.below(FRAGMENTS.len())];
                let at = at.min(chars.len());
                chars.splice(at..at, f.chars());
            }
        }
    }
    chars.into_iter().collect()
}

fn corpus() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance");
    let mut out = Vec::new();
    for dir in ["run", "errors"] {
        let mut entries: Vec<_> = std::fs::read_dir(root.join(dir)).expect("the conformance suite").flatten().collect();
        entries.sort_by_key(|e| e.path());
        for e in entries {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "dovy") {
                let text = std::fs::read_to_string(&path).expect("a test program");
                out.push((path.file_name().unwrap().to_string_lossy().into_owned(), text));
            }
        }
    }
    out.push(("prelude".into(), dovy_hir::PRELUDE.to_string()));
    out
}

#[test]
fn mutated_programs_never_break_the_front_end() {
    let iterations: usize = std::env::var("DOVY_FUZZ_ITERATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(if cfg!(debug_assertions) { 300 } else { 3000 });
    let seed: u64 = std::env::var("DOVY_FUZZ_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x5EED_D0C7);
    on_compiler_thread("the mutation run", Duration::from_secs(600), move || {
        let corpus = corpus();
        let mut rng = XorShift(seed | 1);
        for i in 0..iterations {
            let (name, text) = &corpus[rng.below(corpus.len())];
            let mutated = mutate(text, &mut rng);
            let result = std::panic::catch_unwind(|| front_end(&mutated));
            if let Err(p) = result {
                let dir = std::env::temp_dir().join("dovy-fuzz");
                let _ = std::fs::create_dir_all(&dir);
                let file = dir.join(format!("case-{seed}-{i}.dovy"));
                let _ = std::fs::write(&file, &mutated);
                eprintln!("mutation {i} of {name} broke the front end; the input is in {}", file.display());
                std::panic::resume_unwind(p);
            }
        }
    });
}

/// Programs the mutation fuzzer once broke lowering with.
#[test]
fn fuzzer_findings_stay_fixed() {
    let cases = [
        // A discarded `null` as the tail of an `if` without `else`.
        "fun k(n: Int): Int {\n    if n < 0 { null }\n    return n\n}\nfun main() {}\n",
        // `break ?? x` gave an erroneous expression with no diagnostic.
        "fun main() {\n    while true { readLine() ?? break ?? break }\n}\n",
        // `= { }` took the block-body path and left the return type unset.
        "fun f() = {}\nfun main() = { f() }\n",
        // A type whose condition was not read met no condition in a clause.
        "value P(low: Int, high: Int)\ntype S = P where it.low <=. it.high\nfun f(p: P): Int\n    requires p is S\n{\n    return p.low\n}\nfun main() {}\n",
    ];
    for text in cases {
        on_compiler_thread("a fuzzer finding", Duration::from_secs(20), move || front_end(text));
    }
}

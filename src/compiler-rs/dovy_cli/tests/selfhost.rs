// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The compiler written in Dovy (`src/compiler/`, roadmap Phase 4) is checked
//! stage by stage against this one. Its lexer and parser must give the
//! syntax tree and the errors of `dovy_syntax` on every Dovy file of the
//! repository, and on damaged copies of them, where recovery decides the
//! tree. Its first pass must declare the traits and types `dovy_hir`
//! declares for each of them, with the same superclasses, fields and
//! variants, and collect the same function signatures.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Build `src/compiler/` with this compiler and give the executable. The
/// tests run in parallel and the build writes into `compiler/target`, so
/// it is built once, by whichever test asks first, and copied into `dir`.
fn dovyc(dir: &Path) -> PathBuf {
    static BUILT: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let name = if cfg!(windows) { "dovyc.exe" } else { "dovyc" };
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    if built.is_none() {
        let keep = std::env::temp_dir().join(format!("dovyc-selfhost-{}", std::process::id()));
        std::fs::create_dir_all(&keep).unwrap();
        let exe = keep.join(name);
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("build")
            .arg(root().join("src/compiler"))
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("runs dovy");
        assert!(
            out.status.success(),
            "the compiler written in Dovy does not build:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        *built = Some(exe);
    }
    let exe = dir.join(name);
    std::fs::copy(built.as_ref().unwrap(), &exe).unwrap();
    exe
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "target" && name != ".git" {
                sources(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "dovy") {
            out.push(path);
        }
    }
}

/// The tree `dovyc parse` prints for `file`, with whether it found errors.
fn parsed_by_dovy(exe: &Path, file: &Path) -> (bool, String) {
    let out = Command::new(exe).arg("parse").arg(file).output().expect("runs dovyc");
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "dovyc failed on {}:\n{}",
        file.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code() == Some(0), String::from_utf8(out.stdout).expect("the tree is text"))
}

fn compare(exe: &Path, file: &Path, text: &str) -> Result<(), String> {
    let parse = dovy_syntax::parse(text);
    let expected = parse.debug_tree();
    let (clean, got) = parsed_by_dovy(exe, file);
    if got == expected && clean == parse.errors().is_empty() {
        return Ok(());
    }
    let line = expected.lines().zip(got.lines()).position(|(a, b)| a != b);
    Err(match line {
        Some(i) => format!(
            "{}: line {}:\n  rust: {}\n  dovy: {}",
            file.display(),
            i + 1,
            expected.lines().nth(i).unwrap(),
            got.lines().nth(i).unwrap()
        ),
        None => format!(
            "{}: {} lines from Rust, {} from Dovy",
            file.display(),
            expected.lines().count(),
            got.lines().count()
        ),
    })
}

#[test]
fn the_dovy_parser_gives_the_trees_of_the_rust_parser() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut files = Vec::new();
    for part in [
        "tests/conformance",
        "src/std",
        "products/db",
        "src/packages/drivers",
        "src/compiler",
        "tutorials",
        "bench",
        "src/compiler-rs/dovy_hir/src",
    ] {
        sources(&root().join(part), &mut files);
    }
    files.sort();
    assert!(files.len() > 500, "only {} sources found", files.len());
    let mut failures = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        if let Err(e) = compare(&exe, file, &text) {
            failures.push(e);
        }
    }
    assert!(failures.is_empty(), "{} of {} files differ:\n{}", failures.len(), files.len(), failures.join("\n"));
}

/// A small generator of repeatable numbers.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    "<",
    ">",
    ">>",
    ">=",
    "\"",
    "\"\"\"",
    "'",
    "$",
    "${",
    "\\",
    ",",
    ".",
    "..",
    "..<",
    "...",
    ":",
    ";",
    "!",
    "?",
    "?.",
    "??",
    "@",
    "#",
    "\t",
    "\n",
    "\r\n",
    " ",
    "->",
    "=",
    "==",
    "/*",
    "*/",
    "//",
    "///",
    "r\"",
    "0x",
    "1e",
    "5s",
    "1.5",
    "_",
    "é",
    "😀",
    "\u{a0}",
    "\u{200b}",
    "e\u{301}",
    "λ",
    "٣",
    "²",
    "\0",
    "\u{7f}",
    "if ",
    "else ",
    "fun ",
    "let ",
    "var ",
    "match ",
    "is ",
    "not ",
    "in ",
    "as ",
    "return ",
    "for ",
    "while ",
    "class ",
    "value ",
    "enum ",
    "trait ",
    "extend ",
    "import ",
    "pub ",
    "get ",
    "set ",
    "init ",
    "select ",
    "comptime ",
    "lazy ",
    "use ",
    "type ",
    "any ",
    "some ",
    "dyn ",
    "shared ",
    "test ",
    "where ",
    "by ",
    "then ",
];

/// A place in `text` that is the start of a character.
fn place(text: &str, numbers: &mut Numbers) -> usize {
    let mut at = numbers.next(text.len() + 1);
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn damaged(text: &str, numbers: &mut Numbers) -> String {
    let mut text = text.to_string();
    for _ in 0..1 + numbers.next(4) {
        if text.is_empty() {
            break;
        }
        let at = place(&text, numbers);
        match numbers.next(5) {
            0 => text.insert_str(at, PIECES[numbers.next(PIECES.len())]),
            1 => {
                let mut end = (at + 1 + numbers.next(12)).min(text.len());
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                text.replace_range(at..end, "");
            }
            2 => text.truncate(at),
            3 => {
                let mut end = (at + 1 + numbers.next(40)).min(text.len());
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                let copy = text[at..end].to_string();
                text.insert_str(at, &copy);
            }
            _ => {
                let mut end = (at + 1).min(text.len());
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                text.replace_range(at..end, PIECES[numbers.next(PIECES.len())]);
            }
        }
    }
    text
}

#[test]
fn the_dovy_parser_recovers_as_the_rust_parser_does() {
    // The deepest damaged files take more stack than a test thread's
    // 2 MiB in a debug build; `dovy` gives its parser the main thread's.
    std::thread::Builder::new().stack_size(64 << 20).spawn(parser_recovers).unwrap().join().unwrap();
}

fn parser_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut files = Vec::new();
    sources(&root().join("tests/conformance"), &mut files);
    sources(&root().join("tutorials"), &mut files);
    files.sort();
    files.retain(|f| std::fs::metadata(f).is_ok_and(|m| m.len() < 6000));
    let mut numbers = Numbers(0x9E37_79B9_7F4A_7C15);
    let mut failures = Vec::new();
    let file = dir.path().join("damaged.dovy");
    for round in 0..1500 {
        let source = &files[numbers.next(files.len())];
        let text = damaged(&std::fs::read_to_string(source).unwrap(), &mut numbers);
        std::fs::write(&file, &text).unwrap();
        if let Err(e) = compare(&exe, &file, &text) {
            let kept = dir.path().join(format!("differs{round}.dovy"));
            std::fs::write(&kept, &text).unwrap();
            failures.push(format!("round {round}, from {}: {e}", source.display()));
            if failures.len() >= 5 {
                break;
            }
        }
    }
    // The limits of nesting, of chains and of the number of errors.
    let limits = [
        format!("fun f() {{\n    let x = {}1{}\n}}\n", "(".repeat(400), ")".repeat(400)),
        format!("fun f() {}{}\n", "{ ".repeat(300), "}".repeat(300)),
        format!("let x: {}Int{} = 1\n", "List<".repeat(300), ">".repeat(300)),
        format!("let x = {}1\n", "-".repeat(400)),
        format!("let x = {}a\n", "a + ".repeat(10_050)),
        format!("let x = a{}\n", ".b".repeat(10_050)),
        format!("let x = a{}\n", "()".repeat(10_050)),
        format!("let x = a{}\n", " as B".repeat(10_050)),
        "let = ;\n".repeat(300),
        String::new(),
        "#!/usr/bin/env dovy run\nprint(\"x\")\n".to_string(),
        "fun f() {\r\n    let x = 1\r\n}\r\n".to_string(),
        "let s = \"abc\nlet t = \"\"\"abc\n".to_string(),
        "let s = \"a ${b:>4} ${c:} ${d: ${\"x ${y} $z\"} \\u{12} \\q \\u{110000} \\u{D800} $ $1\"\n".to_string(),
        "let a = [0x, 0xZ, 0b12, 0o78, 1e, 1e+, 1.5s, 5min, 5mins, 1_000.5_0e-3, 1..2, 1.e5, 0d, 5sé, 1.0٣3]\n"
            .to_string(),
        "let a = ['a', 'é', '\\n', '\\u{1F600}', '\\u{1234567}', '', 'ab', '\\q', '😀', '\n".to_string(),
        "/// doc\n///\n//// not doc\n///x\n/* a /* b */ c */ /* open\n".to_string(),
    ];
    for (i, text) in limits.iter().enumerate() {
        std::fs::write(&file, text).unwrap();
        if let Err(e) = compare(&exe, &file, text) {
            failures.push(format!("limit case {i}: {e}"));
        }
    }
    if !failures.is_empty() {
        let kept = dir.keep();
        panic!("the parsers differ (files kept in {}):\n{}", kept.display(), failures.join("\n"));
    }
}

/// What `dovyc declarations` (or `dovyc signatures`) prints for each of
/// `files`.
fn collected_by_dovy(exe: &Path, command: &str, files: &[PathBuf]) -> Vec<String> {
    let mut all = Vec::new();
    // In lots, and never one file alone: with several, each gets a header.
    for lot in files.chunks(200) {
        let out = Command::new(exe)
            .arg(command)
            .arg(root().join("src/compiler-rs/dovy_hir/src"))
            .args(lot)
            .arg(&lot[0])
            .output()
            .expect("runs dovyc");
        assert!(out.status.success(), "dovyc failed:\n{}", String::from_utf8_lossy(&out.stderr));
        let text = String::from_utf8(out.stdout).expect("the declarations are text");
        // A header names the next file, so a line of a file's text that
        // starts with `== ` (a damaged file's, say) is not taken for one.
        let headers: Vec<String> =
            lot.iter().chain(std::iter::once(&lot[0])).map(|f| format!("== {}", f.display())).collect();
        let mut found: Vec<String> = Vec::new();
        for line in text.lines() {
            match headers.get(found.len()).filter(|h| line == h.as_str()) {
                Some(_) => found.push(String::new()),
                None => {
                    let last = found.last_mut().expect("a header comes first");
                    last.push_str(line);
                    last.push('\n');
                }
            }
        }
        assert_eq!(found.len(), lot.len() + 1, "one answer for each file");
        found.pop();
        all.extend(found);
    }
    all
}

#[test]
fn the_dovy_compiler_declares_what_the_rust_compiler_declares() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut files = Vec::new();
    for part in
        ["tests/conformance", "src/std", "products/db", "src/packages/drivers", "src/compiler", "tutorials", "bench"]
    {
        sources(&root().join(part), &mut files);
    }
    files.sort();
    let mut texts: Vec<String> = Vec::new();
    files.retain(|f| {
        let text = std::fs::read_to_string(f).unwrap();
        texts.push(text);
        true
    });
    assert!(files.len() > 500, "only {} sources found", files.len());
    // Damaged copies: what is declared when the tree has holes.
    let mut numbers = Numbers(0x2545_F491_4F6C_DD1D);
    let small: Vec<usize> = (0..files.len()).filter(|i| texts[*i].len() < 6000).collect();
    for round in 0..300 {
        let text = damaged(&texts[small[numbers.next(small.len())]], &mut numbers);
        let file = dir.path().join(format!("damaged{round}.dovy"));
        std::fs::write(&file, &text).unwrap();
        files.push(file);
        texts.push(text);
    }
    let got = collected_by_dovy(&exe, "declarations", &files);
    let expected: Vec<String> = std::thread::scope(|scope| {
        let lots: Vec<_> = texts
            .chunks(texts.len().div_ceil(4))
            .map(|lot| {
                scope.spawn(move || {
                    lot.iter().map(|t| dovy_hir::declarations(&[dovy_syntax::parse(t)])).collect::<Vec<_>>()
                })
            })
            .collect();
        lots.into_iter().flat_map(|l| l.join().unwrap()).collect()
    });
    let mut failures = Vec::new();
    for (i, file) in files.iter().enumerate() {
        if got[i] == expected[i] {
            continue;
        }
        let line = expected[i].lines().zip(got[i].lines()).position(|(a, b)| a != b);
        failures.push(match line {
            Some(n) => format!(
                "{}: line {}:\n  rust: {}\n  dovy: {}",
                file.display(),
                n + 1,
                expected[i].lines().nth(n).unwrap(),
                got[i].lines().nth(n).unwrap()
            ),
            None => format!(
                "{}: {} lines from Rust, {} from Dovy",
                file.display(),
                expected[i].lines().count(),
                got[i].lines().count()
            ),
        });
    }
    if !failures.is_empty() {
        let kept = dir.keep();
        failures.truncate(20);
        panic!("the declarations differ (files kept in {}):\n{}", kept.display(), failures.join("\n"));
    }
}

/// The functions the compiler written in Dovy collects are those the Rust
/// compiler collects, with the same signatures and numbers: the declared
/// ones, the arguments of annotations, and the derived members (`show`,
/// `==`, `compare`, an enum's `name`, `__dynCall`). Where the Rust
/// compiler goes on, its next function is from a generator that comes
/// with a later stage: injection, wrapping annotations. The text of the
/// members the compiler writes itself is the same too.
#[test]
fn the_dovy_compiler_collects_the_signatures_of_the_rust_compiler() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut files = Vec::new();
    for part in
        ["tests/conformance", "src/std", "products/db", "src/packages/drivers", "src/compiler", "tutorials", "bench"]
    {
        sources(&root().join(part), &mut files);
    }
    files.sort();
    let mut texts: Vec<String> = files.iter().map(|f| std::fs::read_to_string(f).unwrap()).collect();
    assert!(files.len() > 500, "only {} sources found", files.len());
    let mut numbers = Numbers(0x1234_5678_9ABC_DEF1);
    let small: Vec<usize> = (0..files.len()).filter(|i| texts[*i].len() < 6000).collect();
    for round in 0..300 {
        let text = damaged(&texts[small[numbers.next(small.len())]], &mut numbers);
        let file = dir.path().join(format!("damaged{round}.dovy"));
        std::fs::write(&file, &text).unwrap();
        files.push(file);
        texts.push(text);
    }
    let got = collected_by_dovy(&exe, "signatures", &files);
    let wrote = collected_by_dovy(&exe, "generated", &files);
    // The text the generators write into each file, line by line.
    let expanded = collected_by_dovy(&exe, "expanded", &files);
    for (i, file) in files.iter().enumerate() {
        let want: String =
            dovy_hir::expanded(&[dovy_syntax::parse(&texts[i])]).lines().map(|l| format!("{l}\n")).collect();
        if want != expanded[i] {
            let line = want.lines().zip(expanded[i].lines()).position(|(a, b)| a != b);
            panic!(
                "{}: the expanded text differs at line {:?}:\n  rust: {:?}\n  dovy: {:?}",
                file.display(),
                line.map(|n| n + 1),
                line.and_then(|n| want.lines().nth(n)),
                line.and_then(|n| expanded[i].lines().nth(n))
            );
        }
    }
    // The signatures, and the text of the members the compiler writes.
    let collected = |text: &String| {
        let files = [dovy_syntax::parse(text)];
        (dovy_hir::signatures(&files), dovy_hir::generated(&files))
    };
    let (expected, written): (Vec<String>, Vec<String>) = std::thread::scope(|scope| {
        let lots: Vec<_> = texts
            .chunks(texts.len().div_ceil(4))
            .map(|lot| scope.spawn(move || lot.iter().map(collected).collect::<Vec<_>>()))
            .collect();
        lots.into_iter().flat_map(|l| l.join().unwrap()).unzip()
    });
    // The first function of a generator not written in Dovy yet.
    let later = |line: &str| {
        let mut words = line.split(' ').skip(1);
        let (kind, name) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        let name = name.split('(').next().unwrap();
        kind == "fun" && (name.starts_with("wire<") || name.starts_with('@') || name.ends_with(".all"))
    };
    let mut whole = 0;
    let mut failures = Vec::new();
    for (i, file) in files.iter().enumerate() {
        // The written members are the same text, as far as the list goes.
        let same_text = if expected[i] == got[i] { written[i] == wrote[i] } else { written[i].starts_with(&wrote[i]) };
        if !same_text {
            let line = written[i].lines().zip(wrote[i].lines()).position(|(a, b)| a != b);
            failures.push(format!(
                "{}: written members differ at line {:?}:\n  rust: {:?}\n  dovy: {:?}",
                file.display(),
                line.map(|n| n + 1),
                line.and_then(|n| written[i].lines().nth(n)),
                line.and_then(|n| wrote[i].lines().nth(n))
            ));
            continue;
        }
        if expected[i] == got[i] {
            whole += 1;
            continue;
        }
        if let Some(rest) = expected[i].strip_prefix(&got[i])
            && rest.lines().next().is_some_and(later)
        {
            continue;
        }
        let line = expected[i].lines().zip(got[i].lines()).position(|(a, b)| a != b);
        failures.push(match line {
            Some(n) => format!(
                "{}: line {}:\n  rust: {}\n  dovy: {}",
                file.display(),
                n + 1,
                expected[i].lines().nth(n).unwrap(),
                got[i].lines().nth(n).unwrap()
            ),
            None => format!(
                "{}: {} lines from Rust, {} from Dovy",
                file.display(),
                expected[i].lines().count(),
                got[i].lines().count()
            ),
        });
    }
    // Nearly every program has none of those generators.
    if failures.is_empty() && whole * 10 < files.len() * 9 {
        failures.push(format!("only {whole} of {} lists are whole", files.len()));
    }
    if !failures.is_empty() {
        let kept = dir.keep();
        failures.truncate(20);
        panic!("the signatures differ (files kept in {}):\n{}", kept.display(), failures.join("\n"));
    }
}

/// The tests the compiler written in Dovy has of its own (`*_test.dovy`).
#[test]
fn the_dovy_compiler_passes_its_own_tests() {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("test")
        .current_dir(root().join("src/compiler"))
        .output()
        .expect("runs dovy");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("test result: ok") || stderr.contains("test result: ok"), "{stdout}\n{stderr}");
}

/// The directories under `dir` with a `dovy.toml` that describes a package.
fn projects(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "target" && name != ".git" && name != "node_modules" {
                projects(&path, out);
            }
        } else if name == "dovy.toml"
            && std::fs::read_to_string(&path).is_ok_and(|t| t.lines().any(|l| l.trim() == "[package]"))
            // A project another test puts together has no sources here.
            && dir.join("src").is_dir()
        {
            out.push(dir.to_path_buf());
        }
    }
}

/// Every project of the repository, sorted. A tutorial's project that
/// reaches the repository as `../dovy/...` (Dovy-UI's `hotel`) finds it
/// only in the tutorials test, which puts the project next to a link named
/// `dovy`: such a project is copied under `work` beside such a link, as
/// tutorials.rs does, and found there.
fn whole_projects(work: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    projects(&root(), &mut found);
    found.sort();
    // A project that holds only test files (`tests/compared`) is not a
    // package `dovy unit` reads: `dovy test` runs it (selfhost_test).
    found.retain(|p| {
        let mut files = Vec::new();
        sources(p, &mut files);
        let only_tests =
            files.iter().all(|f| f.file_name().is_some_and(|n| n.to_string_lossy().ends_with("_test.dovy")));
        if only_tests {
            eprintln!("{}: SKIPPED, it holds only test files", p.display());
        }
        !only_tests
    });
    // Go code cannot be linked on Windows yet (chapter 15.11), and
    // elsewhere takes Go.
    let why = if cfg!(windows) {
        Some("Go code cannot be linked on Windows yet")
    } else if !Command::new("go").arg("version").output().is_ok_and(|o| o.status.success()) {
        Some("Go is not installed")
    } else {
        None
    };
    found.retain(|p| {
        let Some(why) = why else { return true };
        let mut files = Vec::new();
        sources(p, &mut files);
        let go = files
            .iter()
            .any(|f| std::fs::read_to_string(f).is_ok_and(|t| t.lines().any(|l| l.starts_with("import go "))));
        if go {
            eprintln!("{}: SKIPPED, {why}", p.display());
        }
        !go
    });
    for (i, project) in found.iter_mut().enumerate() {
        let manifest = std::fs::read_to_string(project.join("dovy.toml")).unwrap();
        if !manifest.contains("\"../dovy/") {
            continue;
        }
        let place = work.join(format!("beside{i}"));
        std::fs::create_dir_all(&place).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root(), place.join("dovy")).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(root(), place.join("dovy")).unwrap();
        let copy = place.join(project.file_name().unwrap());
        copy_project(project, &copy);
        *project = copy;
    }
    found
}

/// Copies a project's files, without its build outputs.
fn copy_project(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        if name == "target" || name == ".dovy-build" {
            continue;
        }
        if entry.path().is_dir() {
            copy_project(&entry.path(), &to.join(&name));
        } else {
            std::fs::copy(entry.path(), to.join(&name)).unwrap();
        }
    }
}

/// Whole projects, with their packages, imports and dependencies: the
/// compiler written in Dovy collects the same signatures from each, and
/// checks, evaluates and proves the bodies of the project's own files as
/// this one does. A body it does not check yet says so (`unported`); every
/// other must be the same, and where all of a project's bodies are
/// checked, its errors too; the same for the project as `dovy test`
/// checks it, with its `test` blocks.
#[test]
fn the_dovy_compiler_collects_the_signatures_of_whole_projects() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let found = whole_projects(dir.path());
    assert!(found.len() > 10, "only {} projects found", found.len());
    let (mut checked, mut bodies) = (0, 0);
    for (i, project) in found.iter().enumerate() {
        let out = dir.path().join(format!("unit{i}"));
        let unit =
            Command::new(env!("CARGO_BIN_EXE_dovy")).arg("unit").arg(project).arg(&out).output().expect("runs dovy");
        assert!(unit.status.success(), "dovy unit {}:\n{}", project.display(), String::from_utf8_lossy(&unit.stderr));
        let got = Command::new(&exe)
            .arg("unit-signatures")
            .arg(root().join("src/compiler-rs/dovy_hir/src"))
            .arg(&out)
            .output()
            .expect("runs dovyc");
        assert!(
            got.status.success(),
            "dovyc failed on {}:\n{}",
            project.display(),
            String::from_utf8_lossy(&got.stderr)
        );
        let want = std::fs::read_to_string(out.join("signatures.txt")).unwrap();
        let got = String::from_utf8(got.stdout).unwrap();
        if want != got {
            let line = want.lines().zip(got.lines()).position(|(a, b)| a != b);
            panic!(
                "{}: the signatures differ at line {:?}:\n  rust: {:?}\n  dovy: {:?}",
                project.display(),
                line.map(|n| n + 1),
                line.and_then(|n| want.lines().nth(n)),
                line.and_then(|n| got.lines().nth(n)),
            );
        }
        // What the first pass finds: generated code that cannot be
        // written, repositories that do not fit the migrations' schema.
        let got = Command::new(&exe)
            .arg("unit-problems")
            .arg(root().join("src/compiler-rs/dovy_hir/src"))
            .arg(&out)
            .output()
            .expect("runs dovyc");
        let want = std::fs::read_to_string(out.join("problems.txt")).unwrap();
        assert_eq!(
            String::from_utf8(got.stdout).unwrap(),
            want,
            "{}: the first pass finds other problems",
            project.display()
        );
        // What `dovy db diff` would write, for a project with migrations.
        if let Ok(want) = std::fs::read_to_string(out.join("schema-diff.txt")) {
            let got = Command::new(&exe)
                .arg("unit-schema-diff")
                .arg(root().join("src/compiler-rs/dovy_hir/src"))
                .arg(&out)
                .output()
                .expect("runs dovyc");
            assert_eq!(String::from_utf8(got.stdout).unwrap(), want, "{}: `db diff` differs", project.display());
        }
        // As `dovy check` sees the project, then as `dovy test` does.
        for (mode, file) in [("unit-bodies", "bodies.txt"), ("unit-test-bodies", "test-bodies.txt")] {
            // The compiler written in Dovy does not generate test doubles
            // (19.7) yet: the tests of this project, which are all of
            // doubles, have other bodies there.
            if mode == "unit-test-bodies" && project.ends_with("src/compiler-rs/dovy_cli/tests/doubles") {
                continue;
            }
            let got = Command::new(&exe)
                .arg(mode)
                .arg(root().join("src/compiler-rs/dovy_hir/src"))
                .arg(&out)
                .output()
                .expect("runs dovyc");
            assert!(
                got.status.success(),
                "dovyc {mode} failed on {}:\n{}",
                project.display(),
                String::from_utf8_lossy(&got.stderr)
            );
            let want = std::fs::read_to_string(out.join(file)).unwrap();
            let got = String::from_utf8(got.stdout).unwrap();
            let (want_blocks, want_errors) = body_blocks(&want);
            let (got_blocks, got_errors) = body_blocks(&got);
            // Several functions may have one name (what an annotation makes
            // for each function it is on): they are compared in order.
            let mut got_by: std::collections::HashMap<&str, std::collections::VecDeque<&str>> = Default::default();
            for (k, b) in &got_blocks {
                got_by.entry(k.as_str()).or_default().push_back(b.as_str());
            }
            let mut whole = true;
            for (key, block) in &want_blocks {
                let Some(mine) = got_by.get_mut(key.as_str()).and_then(|b| b.pop_front()) else {
                    whole = false;
                    continue;
                };
                if mine.lines().next().is_some_and(|l| l.contains(": unported (")) {
                    whole = false;
                    continue;
                }
                assert_eq!(mine, block, "{} ({mode}): the body of `fun {key}` differs", project.display());
            }
            bodies += want_blocks.len();
            if whole {
                checked += 1;
                assert_eq!(got_errors, want_errors, "{} ({mode}): the errors of the bodies differ", project.display());
            }
        }
    }
    // Projects whose every body the Dovy compiler checks, without and with
    // their tests: all of them, twice.
    const FLOOR: usize = 46;
    assert!(checked >= FLOOR, "only {checked} of {} projects ({bodies} bodies) are checked whole", found.len());
}

/// The problems the first pass records, word for word and at the same
/// places. Not every check is written in Dovy yet, so this counts the
/// files on which both compilers agree, and the count may only grow.
#[test]
fn the_dovy_compiler_records_the_problems_of_the_rust_compiler() {
    const AGREED: usize = 740;
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut files = Vec::new();
    for part in
        ["tests/conformance", "src/std", "products/db", "src/packages/drivers", "src/compiler", "tutorials", "bench"]
    {
        sources(&root().join(part), &mut files);
    }
    files.sort();
    let got = collected_by_dovy(&exe, "problems", &files);
    let mut agreed = 0;
    let mut differing = Vec::new();
    for (i, file) in files.iter().enumerate() {
        let text = std::fs::read_to_string(file).unwrap();
        if dovy_hir::problems(&[dovy_syntax::parse(&text)]) == got[i] {
            agreed += 1;
        } else {
            differing.push(file.display().to_string());
        }
    }
    assert!(
        agreed >= AGREED,
        "the compilers agree on the problems of {agreed} files, fewer than {AGREED}; they differ on:\n{}",
        differing.join("\n")
    );
}

/// The warnings of a check, word for word and at the same places: of every
/// file of the repository and of the files in `tests/warnings` taken
/// alone, and of every project taken whole, where unused imports show.
#[test]
fn the_dovy_compiler_warns_as_the_rust_compiler_does() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut files = Vec::new();
    for part in
        ["tests/conformance", "src/std", "products/db", "src/packages/drivers", "src/compiler", "tutorials", "bench"]
    {
        sources(&root().join(part), &mut files);
    }
    sources(&root().join("src/compiler-rs/dovy_cli/tests/warnings"), &mut files);
    files.sort();
    let got = collected_by_dovy(&exe, "warnings", &files);
    let mut warned = 0;
    for (i, file) in files.iter().enumerate() {
        let text = std::fs::read_to_string(file).unwrap();
        let want = dovy_hir::warnings(&[dovy_syntax::parse(&text)]);
        assert_eq!(got[i], want, "{}: the warnings differ", file.display());
        warned += want.lines().count();
    }
    assert!(warned > 20, "only {warned} warnings in the files");
    let found = whole_projects(dir.path());
    let one = |i: usize, project: &Path| {
        let out = dir.path().join(format!("unit{i}"));
        let run = |c: &mut Command| {
            let done = c.output().expect("runs");
            assert!(done.status.success(), "{c:?}:\n{}", String::from_utf8_lossy(&done.stderr));
            String::from_utf8(done.stdout).unwrap()
        };
        run(Command::new(env!("CARGO_BIN_EXE_dovy")).arg("unit").arg(project).arg(&out));
        let got =
            run(Command::new(&exe).arg("unit-warnings").arg(root().join("src/compiler-rs/dovy_hir/src")).arg(&out));
        let want = std::fs::read_to_string(out.join("warnings.txt")).unwrap();
        assert_eq!(got, want, "{}: the warnings differ", project.display());
        want.lines().filter(|l| l.contains("is imported but never used")).count()
    };
    // Several at once: each is two processes that wait for nothing.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let mut unused = 0;
        loop {
            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(project) = found.get(i) else { return unused };
            unused += one(i, project);
        }
    };
    let unused: usize = std::thread::scope(|s| {
        let all: Vec<_> = (0..4).map(|_| s.spawn(work)).collect();
        all.into_iter().map(|t| t.join().unwrap()).sum()
    });
    assert!(unused > 0, "no project has an unused import to compare");
}

/// The share of the repository's function bodies, in percent, that the
/// compiler written in Dovy must check (100% on 2026-12-13).
const FLOOR_PERCENT: usize = 99;

/// The blocks of a `bodies` dump, by their first line's `fun N name`, and
/// its error lines.
fn body_blocks(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut blocks: Vec<(String, String)> = Vec::new();
    let mut errors = Vec::new();
    for line in text.lines() {
        if line.starts_with("error ") {
            errors.push(line.to_string());
        } else if let Some(rest) = line.strip_prefix("fun ") {
            let key = rest.split(':').next().unwrap_or(rest).to_string();
            blocks.push((key, format!("{line}\n")));
        } else if let Some((_, block)) = blocks.last_mut() {
            block.push_str(line);
            block.push('\n');
        }
    }
    (blocks, errors)
}

/// The compiler written in Dovy checks function bodies as this one does:
/// each expression gets the same kind, type and number, each local and
/// pattern the same type. A body that uses something it does not check
/// yet says so (`unported`) and is left out; where every body of a file is
/// checked, the errors must be the same too. The share of bodies checked
/// only grows: lower it here only with a reason.
#[test]
fn the_dovy_compiler_checks_bodies_as_the_rust_compiler_does() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut files = Vec::new();
    for part in
        ["tests/conformance", "src/std", "products/db", "src/packages/drivers", "src/compiler", "tutorials", "bench"]
    {
        sources(&root().join(part), &mut files);
    }
    files.sort();
    // `DOVY_BODIES_ONLY=contract_` reads the files whose path has one of
    // these words.
    if let Ok(only) = std::env::var("DOVY_BODIES_ONLY") {
        files.retain(|f| only.split(',').any(|w| f.to_string_lossy().contains(w)));
        assert!(!files.is_empty(), "no source matches {only}");
    } else {
        assert!(files.len() > 500, "only {} sources found", files.len());
    }
    let prelude = root().join("src/compiler-rs/dovy_hir/src");
    let results: Vec<(usize, usize, Vec<String>)> = std::thread::scope(|scope| {
        let lots: Vec<_> = files
            .chunks(files.len().div_ceil(4))
            .map(|lot| {
                let (exe, prelude) = (&exe, &prelude);
                scope.spawn(move || {
                    let (mut total, mut checked, mut failures) = (0, 0, Vec::new());
                    for file in lot {
                        let text = std::fs::read_to_string(file).unwrap();
                        let want = dovy_hir::bodies(&[dovy_syntax::parse(&text)]);
                        let out = Command::new(exe).arg("bodies").arg(prelude).arg(file).output().expect("runs dovyc");
                        if !out.status.success() {
                            failures.push(format!(
                                "{}: dovyc failed:\n{}",
                                file.display(),
                                String::from_utf8_lossy(&out.stderr)
                            ));
                            continue;
                        }
                        let got = String::from_utf8(out.stdout).expect("the dump is text");
                        let (want_blocks, want_errors) = body_blocks(&want);
                        let (got_blocks, got_errors) = body_blocks(&got);
                        let mut whole = want_blocks.len() == got_blocks.len();
                        for (i, (key, block)) in want_blocks.iter().enumerate() {
                            total += 1;
                            // Two expansions can share a name (`wire<T>()` and
                            // `wire<T>(with = ...)`): pair them in order.
                            let nth = want_blocks[..i].iter().filter(|(k, _)| k == key).count();
                            let Some((_, mine)) = got_blocks.iter().filter(|(k, _)| k == key).nth(nth) else {
                                whole = false;
                                continue;
                            };
                            if mine.lines().next().is_some_and(|l| l.contains(": unported (")) {
                                whole = false;
                                continue;
                            }
                            checked += 1;
                            if mine != block {
                                let n = block.lines().zip(mine.lines()).position(|(a, b)| a != b);
                                failures.push(format!(
                                    "{} fun {key}:\n  rust: {:?}\n  dovy: {:?}",
                                    file.display(),
                                    n.and_then(|n| block.lines().nth(n)),
                                    n.and_then(|n| mine.lines().nth(n))
                                ));
                            }
                        }
                        if whole && want_errors != got_errors {
                            failures.push(format!(
                                "{}: the errors differ:\n  rust: {want_errors:?}\n  dovy: {got_errors:?}",
                                file.display()
                            ));
                        }
                    }
                    (total, checked, failures)
                })
            })
            .collect();
        lots.into_iter().map(|l| l.join().unwrap()).collect()
    });
    let total: usize = results.iter().map(|r| r.0).sum();
    let checked: usize = results.iter().map(|r| r.1).sum();
    let mut failures: Vec<String> = results.into_iter().flat_map(|r| r.2).collect();
    let floor = FLOOR_PERCENT;
    if checked * 100 < total * floor {
        failures.push(format!("only {checked} of {total} bodies are checked, under the floor of {floor}%"));
    }
    if !failures.is_empty() {
        let n = failures.len();
        failures.truncate(20);
        panic!("{n} differences in the bodies ({checked} of {total} checked):\n{}", failures.join("\n"));
    }
}

/// `dovyc evaluated PRELUDE_DIR FILE` prints the bodies of a file once
/// constants, annotation arguments and `comptime` blocks are computed
/// (chapter 13.4), with the errors evaluation finds (literal regular
/// expressions included), exactly as `dovy evaluated` does.
#[test]
fn the_dovy_compiler_evaluates_at_compile_time_as_the_rust_compiler_does() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let mut files = Vec::new();
    for part in
        ["tests/conformance", "src/std", "products/db", "src/packages/drivers", "src/compiler", "tutorials", "bench"]
    {
        sources(&root().join(part), &mut files);
    }
    files.sort();
    assert!(files.len() > 500, "only {} sources found", files.len());
    let prelude = root().join("src/compiler-rs/dovy_hir/src");
    let failures: Vec<String> = std::thread::scope(|scope| {
        let lots: Vec<_> = files
            .chunks(files.len().div_ceil(4))
            .map(|lot| {
                let (exe, prelude) = (&exe, &prelude);
                scope.spawn(move || {
                    let mut failures = Vec::new();
                    for file in lot {
                        let text = std::fs::read_to_string(file).unwrap();
                        let want = dovy_hir::evaluated(&[dovy_syntax::parse(&text)]);
                        let out =
                            Command::new(exe).arg("evaluated").arg(prelude).arg(file).output().expect("runs dovyc");
                        let got = String::from_utf8_lossy(&out.stdout);
                        if !out.status.success() || got != want {
                            let n = want.lines().zip(got.lines()).position(|(a, b)| a != b);
                            failures.push(format!(
                                "{}:\n  rust: {:?}\n  dovy: {:?}\n{}",
                                file.display(),
                                n.and_then(|n| want.lines().nth(n)),
                                n.and_then(|n| got.lines().nth(n)),
                                String::from_utf8_lossy(&out.stderr)
                            ));
                        }
                    }
                    failures
                })
            })
            .collect();
        lots.into_iter().flat_map(|l| l.join().unwrap()).collect()
    });
    if !failures.is_empty() {
        let n = failures.len();
        let shown: Vec<String> = failures.into_iter().take(20).collect();
        panic!("{n} files evaluate differently:\n{}", shown.join("\n"));
    }
}

/// Incremental checking (chapter 21.3): the compiler written in Dovy edits
/// each program (moving every declaration, then changing bodies one at a
/// time) and checks it after each edit, incrementally and from scratch;
/// the results must be the same. `tests/incremental` holds versions of a
/// program whose inferred types, fields and declarations change.
#[test]
fn the_dovy_compiler_checks_incrementally_as_from_scratch() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let prelude = root().join("src/compiler-rs/dovy_hir/src");
    let mut runs: Vec<Vec<PathBuf>> = Vec::new();
    let mut programs = Vec::new();
    sources(&root().join("tests/conformance/run"), &mut programs);
    programs.sort();
    runs.extend(programs.into_iter().step_by(10).map(|p| vec![p]));
    let mut versions = Vec::new();
    sources(&root().join("tests/incremental"), &mut versions);
    versions.sort();
    runs.push(versions);
    let failures = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(files) = runs.get(i) else { break };
                    let out =
                        Command::new(&exe).arg("incremental").arg(&prelude).args(files).output().expect("runs dovyc");
                    if !out.status.success() {
                        failures.lock().unwrap().push(format!(
                            "{}:\n{}{}",
                            files[0].display(),
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        ));
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// `dovyc profile` and `dovyc monitor` run their tool in their own place,
/// as `dovy` does: a signal sent to the compiler reaches it.
#[cfg(unix)]
#[test]
fn the_tool_takes_the_place_of_dovyc() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let exe = dovyc(dir.path());
    let tool = dir.path().join("tells-its-id");
    std::fs::write(&tool, "#!/bin/sh\necho \"$$|$1|$2|$#\"\nexit 7\n").unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let child = Command::new(&exe)
        .args(["profile", "a b", ""])
        .env("DOVY_MONITOR", &tool)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let id = child.id();
    let out = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("{id}|profile|a b|3\n"));
    assert_eq!(out.status.code(), Some(7));
}

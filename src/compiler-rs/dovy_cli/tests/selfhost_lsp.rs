// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The language server of the compiler written in Dovy
//! (`src/compiler/src/lsp*.dovy`, `dovyc lsp`; roadmap Phase 4 step 5) is
//! checked against this one (`dovy lsp`). Both are driven over the same
//! sessions, the requests of `tests/lsp.rs`, side by side on the same
//! project, and must give the same answers: the same JSON for each
//! response, the same diagnostics for each document.
//!
//! What the port does not do yet is listed in `KNOWN`, each with its
//! reason: a request listed there may answer differently, and the test
//! says so on its standard error without failing. A request that answers
//! differently and is not listed fails the test.
//!
//! `DOVYC=path` uses a `dovyc` already built instead of building one;
//! `DOVY_SELFHOST_SHOW=1` prints every answer compared.

mod lsp_writing;
use lsp_writing::{FIXED, FOLDED, IMPORTS, PLACES, SHAPES, TYPED};
mod paths;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};

/// The requests whose answers may differ, and why.
const KNOWN: &[(&str, &str)] = &[(
    "an import of a name the package lacks",
    "the checker written in Dovy does not report `package ... has no ...` for an imported name yet; \
     the uses of the name are reported the same",
)];

fn root() -> PathBuf {
    paths::real(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
}

/// Build `src/compiler/` with this compiler and give the executable.
fn dovyc() -> PathBuf {
    if let Ok(p) = std::env::var("DOVYC") {
        return PathBuf::from(p);
    }
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let dir = tempfile::tempdir().unwrap().keep();
            let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
            let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
                .env("DOVY_VERIFY_MIR", "0")
                .current_dir(root())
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
            exe
        })
        .clone()
}

const MAIN: &str = r#"/// A point on the plane.
value Point(x: Int, y: Int) {
    pub fun sum(): Int { x + y }
}

enum Shape {
    Circle(radius: f64)
    Square(Int)
}

fun add(a: Int, b: Int): Int {
    let c = a + b
    return c
}

fun area(s: Shape): f64 {
    match s {
        Shape.Circle(r) -> r * r * 3.0
        Shape.Square(n) -> f64(n * n)
    }
}

fun main() {
    let p = Point(1, 2)
    let total = add(p.x, p.sum())
    print(total)
    print(area(Shape.Square(3)))
}
"#;

/// One server, driven as `tests/lsp.rs` drives it.
struct Client {
    input: std::process::ChildStdin,
    messages: mpsc::Receiver<Value>,
    child: std::process::Child,
    id: i64,
    notes: Vec<Value>,
}

impl Client {
    fn start(mut command: Command, dir: &Path) -> Client {
        let mut child = command
            .args(["lsp", "--stdio"])
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the server starts");
        let input = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let (tx, messages) = mpsc::channel();
        std::thread::spawn(move || {
            loop {
                let mut length = None;
                loop {
                    let mut line = String::new();
                    if out.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let line = line.trim_end();
                    if line.is_empty() {
                        if length.is_some() {
                            break;
                        }
                        continue;
                    }
                    if let Some(v) = line.strip_prefix("Content-Length:") {
                        length = v.trim().parse::<usize>().ok();
                    }
                }
                let mut body = vec![0; length.expect("a Content-Length header")];
                out.read_exact(&mut body).unwrap();
                if tx.send(serde_json::from_slice::<Value>(&body).expect("JSON")).is_err() {
                    return;
                }
            }
        });
        Client { input, messages, child, id: 0, notes: Vec::new() }
    }

    fn write(&mut self, message: &Value) {
        let body = serde_json::to_vec(message).unwrap();
        write!(self.input, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        self.input.write_all(&body).unwrap();
        self.input.flush().unwrap();
    }

    fn next(&mut self) -> Value {
        self.messages.recv_timeout(Duration::from_secs(120)).expect("an answer within 120 seconds")
    }

    /// The whole response: its `result`, or its `error`.
    fn request(&mut self, method: &str, params: &Value) -> Value {
        self.id += 1;
        let id = self.id;
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let m = self.next();
            if m["id"] == id && m.get("method").is_none() {
                return match m.get("error") {
                    Some(e) => json!({ "error": e }),
                    None => m["result"].clone(),
                };
            }
            self.notes.push(m);
        }
    }

    fn notify(&mut self, method: &str, params: &Value) {
        self.write(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn diagnostics(&mut self, uri: &str) -> Vec<Value> {
        let published = |m: &Value| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri;
        if let Some(i) = self.notes.iter().position(published) {
            return self.notes.remove(i)["params"]["diagnostics"].as_array().unwrap().clone();
        }
        loop {
            let m = self.next();
            if published(&m) {
                return m["params"]["diagnostics"].as_array().unwrap().clone();
            }
            self.notes.push(m);
        }
    }
}

/// The two servers, given the same messages.
struct Pair {
    rust: Client,
    dovy: Client,
    /// What differs and is not in `KNOWN`.
    failures: Vec<String>,
    /// The scenario, named in what is reported.
    scenario: &'static str,
}

impl Pair {
    fn start(dir: &Path, scenario: &'static str) -> Pair {
        // Built before any server starts: on macOS a process started
        // meanwhile can hold the build's output open, which is read to its
        // end.
        let mut command = Command::new(dovyc());
        let rust = Client::start(Command::new(env!("CARGO_BIN_EXE_dovy")), dir);
        command
            .env("DOVY_STD", root().join("src/std"))
            .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"));
        let dovy = Client::start(command, dir);
        Pair { rust, dovy, failures: Vec::new(), scenario }
    }

    fn compare(&mut self, label: &str, rust: &Value, dovy: &Value) {
        if std::env::var_os("DOVY_SELFHOST_SHOW").is_some() {
            eprintln!("[{}] {label}: {}", self.scenario, short(&rust.to_string()));
        }
        if rust == dovy {
            return;
        }
        let shown = format!(
            "[{}] {label}\n  dovy lsp:  {}\n  dovyc lsp: {}",
            self.scenario,
            short(&rust.to_string()),
            short(&dovy.to_string())
        );
        match KNOWN.iter().find(|k| k.0 == label) {
            Some((_, why)) => eprintln!("known difference: {shown}\n  because {why}"),
            None => self.failures.push(shown),
        }
    }

    /// Send a request to both; their answers must be the same. Gives the
    /// answer of `dovy lsp`.
    fn request(&mut self, label: &str, method: &str, params: Value) -> Value {
        let a = self.rust.request(method, &params);
        let b = self.dovy.request(method, &params);
        self.compare(label, &a, &b);
        a
    }

    /// A rename, as [`Pair::request`]. A server that took over two seconds
    /// to check the program, on a slow machine, says that it did not check
    /// it with the new name, and then the two answers may differ.
    fn rename(&mut self, label: &str, params: Value) {
        let a = self.rust.request("textDocument/rename", &params);
        let b = self.dovy.request("textDocument/rename", &params);
        let unchecked = |m: &Value| {
            m["params"]["message"]
                .as_str()
                .is_some_and(|m| m.starts_with("The program was not checked with the new name"))
        };
        let mut slow = false;
        for notes in [&mut self.rust.notes, &mut self.dovy.notes] {
            slow |= notes.iter().any(unchecked);
            notes.retain(|m| !unchecked(m));
        }
        if slow {
            eprintln!("not compared: {label}, which took a server too long to check");
        } else {
            self.compare(label, &a, &b);
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.rust.notify(method, &params);
        self.dovy.notify(method, &params);
    }

    /// The next diagnostics of `uri` from both, the same in any order.
    fn diagnostics(&mut self, label: &str, uri: &str) -> Vec<Value> {
        let sorted = |mut v: Vec<Value>| {
            v.sort_by_key(|d| d.to_string());
            v
        };
        let a = sorted(self.rust.diagnostics(uri));
        let b = sorted(self.dovy.diagnostics(uri));
        self.compare(label, &Value::Array(a.clone()), &Value::Array(b));
        a
    }

    fn initialize(&mut self, root: &Path, capabilities: Value) {
        self.request(
            "initialize",
            "initialize",
            json!({ "processId": null, "rootUri": uri(root), "capabilities": capabilities }),
        );
        self.notify("initialized", json!({}));
    }

    fn open(&mut self, doc: &str, text: &str) {
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": text } }),
        );
    }

    fn change(&mut self, doc: &str, version: i64, text: &str) {
        self.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": doc, "version": version }, "contentChanges": [{ "text": text }] }),
        );
    }

    /// Shut both down; both must leave with success.
    fn finish(mut self) {
        self.request("shutdown", "shutdown", Value::Null);
        self.notify("exit", Value::Null);
        let a = self.rust.child.wait().unwrap();
        let b = self.dovy.child.wait().unwrap();
        assert!(a.success(), "dovy lsp exits with success");
        assert!(b.success(), "dovyc lsp exits with success");
        assert!(self.failures.is_empty(), "the servers answer differently:\n{}", self.failures.join("\n"));
    }
}

fn short(s: &str) -> String {
    if s.chars().count() > 3000 { format!("{}…", s.chars().take(3000).collect::<String>()) } else { s.to_string() }
}

fn uri(path: &Path) -> String {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).replace('\\', "/");
    if s.starts_with('/') { format!("file://{s}") } else { format!("file:///{s}") }
}

fn pos(line: u32, character: u32) -> Value {
    json!({ "line": line, "character": character })
}

fn at(text: &str, needle: &str, nth: usize, skip: u32) -> Value {
    let offset = text.match_indices(needle).nth(nth).expect("the needle is there").0;
    let line = text[..offset].matches('\n').count() as u32;
    let col = text[..offset].rsplit('\n').next().unwrap().chars().map(char::len_utf16).sum::<usize>() as u32;
    pos(line, col + skip)
}

fn project(text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = paths::real(dir.path());
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"geo\"\nversion = \"0.1.0\"\nedition = \"2027\"\n")
        .unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.dovy"), text).unwrap();
    (dir, root)
}

#[test]
fn language_server_answers_an_editor() {
    let (_dir, root) = project(MAIN);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "an editor");
    c.initialize(&root, json!({}));
    c.open(&doc, MAIN);
    c.diagnostics("diagnostics of the program", &doc);
    let td = json!({ "uri": doc });
    let hover = |needle: &str, skip: u32| json!({ "textDocument": td, "position": at(MAIN, needle, 0, skip) });

    c.request("hover on a function", "textDocument/hover", hover("add(p.x", 1));
    c.request("hover on a type", "textDocument/hover", hover("Point(1", 0));
    c.request("hover on a local", "textDocument/hover", hover("total)", 2));
    c.request("hover on a field", "textDocument/hover", hover("p.x", 2));

    c.request("definition of a function", "textDocument/definition", hover("add(p.x", 0));
    c.request("definition of a local", "textDocument/definition", hover("total)", 0));
    c.request("definition of a field", "textDocument/definition", hover("p.x", 2));
    c.request("definition of a variant", "textDocument/definition", hover("Square(3", 0));
    c.request("definition of a type", "textDocument/definition", hover("s: Shape", 3));
    c.request("definition of a parameter", "textDocument/definition", hover("a + b", 0));
    c.request("definition of a pattern binding", "textDocument/definition", hover("r * r", 0));
    c.request("type definition of a local", "textDocument/typeDefinition", hover("p.x", 0));

    c.request(
        "references with the declaration",
        "textDocument/references",
        json!({ "textDocument": td, "position": at(MAIN, "add(a", 0, 0), "context": { "includeDeclaration": true } }),
    );
    c.request(
        "references without the declaration",
        "textDocument/references",
        json!({ "textDocument": td, "position": at(MAIN, "Point(x", 0, 0), "context": { "includeDeclaration": false } }),
    );
    c.request("document highlight", "textDocument/documentHighlight", hover("c = a", 0));
    c.request("prepare rename", "textDocument/prepareRename", hover("c = a", 0));
    c.request(
        "rename a local",
        "textDocument/rename",
        json!({ "textDocument": td, "position": at(MAIN, "c = a", 0, 0), "newName": "sum" }),
    );
    c.request(
        "rename to a keyword",
        "textDocument/rename",
        json!({ "textDocument": td, "position": at(MAIN, "c = a", 0, 0), "newName": "while" }),
    );
    c.request("document symbols", "textDocument/documentSymbol", json!({ "textDocument": td }));
    c.request("workspace symbols", "workspace/symbol", json!({ "query": "a" }));
    c.request("signature help", "textDocument/signatureHelp", hover("p.sum())", 0));
    c.request(
        "inlay hints",
        "textDocument/inlayHint",
        json!({ "textDocument": td, "range": { "start": pos(0, 0), "end": pos(40, 0) } }),
    );

    let named =
        "trait Named {\n    fun name(): String\n}\n\nvalue Dog(n: String) : Named {\n    fun name(): String { n }\n}\n";
    let with_trait = format!("{MAIN}\n{named}");
    c.change(&doc, 2, &with_trait);
    c.diagnostics("diagnostics with a trait", &doc);
    c.request(
        "implementations of a trait",
        "textDocument/implementation",
        json!({ "textDocument": td, "position": at(&with_trait, "Named {", 0, 0) }),
    );
    c.request(
        "implementations of a member",
        "textDocument/implementation",
        json!({ "textDocument": td, "position": at(&with_trait, "name(): String\n}", 0, 0) }),
    );
    c.request("semantic tokens", "textDocument/semanticTokens/full", json!({ "textDocument": td }));

    let broken = MAIN.replace("    print(total)\n", "    print(total)\n    let q: String = p.\n");
    c.change(&doc, 3, &broken);
    c.diagnostics("diagnostics of a broken edit", &doc);
    let line = broken[..broken.find("p.\n").unwrap()].matches('\n').count() as u32;
    c.request(
        "completion of members",
        "textDocument/completion",
        json!({ "textDocument": td, "position": pos(line, 22) }),
    );
    c.request(
        "completion of names",
        "textDocument/completion",
        json!({ "textDocument": td, "position": pos(line, 4) }),
    );

    c.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": doc, "version": 4 },
            "contentChanges": [{ "range": { "start": pos(line, 0), "end": pos(line + 1, 0) }, "text": "" }],
        }),
    );
    c.diagnostics("diagnostics after an incremental edit", &doc);

    let messy = MAIN.replace("    let c = a + b\n", "    let c   =   a+b\n");
    c.change(&doc, 5, &messy);
    c.request(
        "formatting",
        "textDocument/formatting",
        json!({ "textDocument": td, "options": { "tabSize": 4, "insertSpaces": true } }),
    );
    let text = "fun  f( ) {\n    let  a=1\n\n\n    let  b=[a,\n2,]\n}\n";
    c.change(&doc, 6, text);
    for (first, last) in [(pos(1, 8), pos(2, 0)), (pos(0, 0), pos(0, 3)), (pos(3, 0), pos(5, 1)), (pos(2, 0), pos(3, 0)), (pos(0, 0), pos(7, 0))] {
        c.request(
            "formatting of a selection",
            "textDocument/rangeFormatting",
            json!({ "textDocument": td, "range": { "start": first, "end": last }, "options": { "tabSize": 4, "insertSpaces": true } }),
        );
    }
    c.change(&doc, 7, "import dovy.math.{PI}\n\nfun main() {\n    print(PI)\n}\n");
    c.diagnostics("diagnostics of one import", &doc);
    c.change(&doc, 8, "import dovy.math.{PI}\nimport dovy.format.json\n\nfun main() {\n    print(json.encode([PI]))\n}\n");
    c.diagnostics("diagnostics of an import more", &doc);
    c.request("an unknown request", "dovy/unknown", json!({}));
    c.finish();
}

const GIVEN: &str = "value Order(let id: Int)

fact Paid on Order depends id

@Gives
fun pay(o: Order): Order[Paid] = o

fun ship(orders: List<Order[Paid]>, at: Int): Int = orders[at].id

fun main() {
    let paid = pay(Order(1))
    let plain = Order(2)
    print(ship([paid], plain.id - 2))
}
";

/// A constant is a variable that is only read, for the colours too.
#[test]
fn a_constant_has_the_colour_of_one() {
    let text = "const LIMIT: Int = 3\n\nfun main() {\n    print(LIMIT)\n}\n";
    let (_dir, root) = project(text);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "a constant");
    c.initialize(&root, json!({}));
    c.open(&doc, text);
    c.diagnostics("diagnostics", &doc);
    c.request("colours", "textDocument/semanticTokens/full", json!({ "textDocument": { "uri": doc } }));
}

#[test]
fn hovering_shows_named_facts() {
    let (_dir, root) = project(GIVEN);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "named facts");
    c.initialize(&root, json!({}));
    c.open(&doc, GIVEN);
    c.diagnostics("a program with facts", &doc);
    for needle in ["paid]", "plain.id", "pay(Order", "ship([", "orders[at]"] {
        c.request(
            needle,
            "textDocument/hover",
            json!({ "textDocument": { "uri": doc }, "position": at(GIVEN, needle, 0, 0) }),
        );
    }
    c.finish();
}

#[test]
fn errors_point_at_their_utf16_columns() {
    let (_dir, root) = project(MAIN);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "UTF-16 columns");
    c.initialize(&root, json!({}));
    c.open(&doc, "fun main() {\n    let n: Int = \"é𝄞\".count\n    print(n)\n}\n");
    c.diagnostics("an error after a surrogate pair", &doc);
    c.finish();
}

#[test]
fn utf8_positions_when_the_editor_offers_them() {
    let (_dir, root) = project(MAIN);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "UTF-8 positions");
    c.initialize(&root, json!({ "general": { "positionEncodings": ["utf-8", "utf-16"] } }));
    c.open(&doc, "fun main() {\n    let n: Int = \"é𝄞\".count\n    print(n)\n}\n");
    c.diagnostics("an error in UTF-8 columns", &doc);
    c.finish();
}

const FIXABLE: &str = r#"import math.{BigInt}

enum Color {
    Red
    Green
    Blue
}

class Box(size: Int)

fun name(c: Color): String {
    match c {
        Color.Red -> "red"
    }
}

fun main() {
    let unused = 3
    let b = Box(2)
    pritn(name(Color.Green))
    print(b.size + 1)
}
"#;

fn actions(c: &mut Pair, label: &str, doc: &str, start: Value, end: Value) {
    c.request(
        label,
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": doc }, "range": { "start": start, "end": end }, "context": { "diagnostics": [] } }),
    );
}

/// What is known of each name of a program, on hover, before and after a
/// line is added above.
#[test]
fn hover_shows_what_is_known_of_a_number() {
    const TEXT: &str = r#"type Port = Int where it in 1..65535

value Server(host: String, port: Port)

fun listen(p: Port) { print(p) }

fun main() {
    let s = Server("h", 80)
    let xs = [1, 2]
    let n = xs[0] * 2
    if n is Port {
        listen(n)
    }
    let i = 1
    if i < xs.count {
        print(xs[i])
    }
    listen(s.port)
    let t = 0.5
    if t < 0.75 { print(t) }
    var k = 0
    while k < n {
        k += 1
        print(k)
    }
    print(k)
}
"#;
    let (_dir, root) = project(TEXT);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "known numbers");
    c.initialize(&root, json!({}));
    c.open(&doc, TEXT);
    let moved = TEXT.replace("fun main", "// A line more.\nfun main");
    for (version, text) in [(1, TEXT), (2, moved.as_str())] {
        if version > 1 {
            c.change(&doc, version, text);
        }
        for (line, written) in text.lines().enumerate().skip(6) {
            for (i, _) in written.char_indices().filter(|(_, ch)| ch.is_alphanumeric()) {
                let at = json!({ "textDocument": { "uri": doc }, "position": pos(line as u32, i as u32) });
                c.request("hover on a name", "textDocument/hover", at);
            }
        }
    }
    c.finish();
}

#[test]
fn lints_and_code_actions() {
    let (_dir, root) = project(MAIN);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "lints and actions");
    c.initialize(&root, json!({}));
    c.open(&doc, FIXABLE);
    c.diagnostics("lints", &doc);
    let p = |needle: &str, skip: u32| at(FIXABLE, needle, 0, skip);
    actions(&mut c, "actions: a misspelled name", &doc, p("pritn", 1), p("pritn", 1));
    actions(&mut c, "actions: missing arms", &doc, p("c {", 0), p("c {", 0));
    actions(&mut c, "actions: an unused import", &doc, p("BigInt", 0), p("BigInt", 0));
    actions(&mut c, "actions: an unused binding", &doc, p("unused", 0), p("unused", 0));
    actions(&mut c, "actions: a class that could be a value", &doc, p("Box(size", 0), p("Box(size", 0));
    actions(&mut c, "actions: a private field", &doc, p("size + 1", 0), p("size + 1", 0));
    actions(&mut c, "actions: on a let", &doc, p("b = Box", 0), p("b = Box", 0));
    actions(&mut c, "actions: an expression selected", &doc, p("b.size + 1", 0), p("b.size + 1", 10));
    actions(&mut c, "actions: statements selected", &doc, p("let unused", 0), p("= 3", 3));
    c.request(
        "actions: only refactorings",
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": doc },
            "range": { "start": p("b = Box", 0), "end": p("b = Box", 0) },
            "context": { "diagnostics": [], "only": ["refactor"] },
        }),
    );
    let quiet = FIXABLE.replace("class Box", "@Suppress(\"class-could-be-value\")\nclass Box");
    c.change(&doc, 2, &quiet);
    c.diagnostics("a lint suppressed", &doc);
    c.finish();
}

const COMPLETING: &str = r#"import math.{BigInt}

enum Color {
    Red
    Green
    Blue
}

fun paint(c: Color, times: Int = 1, loud: Bool = false): String {
    match c {
        Color.Red -> "red"

    }
}

@Deprecated()
fun old() {}

fun main() {
    print(paint(Color.Red, ))
    print(Color.)
}
"#;

#[test]
fn completion_fits_the_place() {
    let (_dir, root) = project(MAIN);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "completion");
    c.initialize(&root, json!({}));
    c.open(&doc, COMPLETING);
    c.diagnostics("diagnostics while completing", &doc);
    let complete = |c: &mut Pair, label: &str, at: Value| {
        c.request(label, "textDocument/completion", json!({ "textDocument": { "uri": doc }, "position": at }));
    };
    complete(&mut c, "completion: packages", pos(0, 7));
    complete(&mut c, "completion: a package's declarations", pos(0, 13));
    complete(&mut c, "completion: missing arms", pos(11, 8));
    complete(&mut c, "completion: named arguments", at(COMPLETING, ", ))", 0, 2));
    complete(&mut c, "completion: variants", at(COMPLETING, "Color.)", 0, 6));
    complete(&mut c, "completion: annotations", pos(15, 1));
    complete(&mut c, "completion: annotation arguments", pos(15, 12));
    c.finish();
}

const CONDITIONS: &str = r#"type Port = Int where it in 1..65535

value Span(pub low: Int, pub high: Int)
type Up = Span where it.

fun wide(s: Span): Int ensures res {
    return 1
}

fun open(n: Int): Bool {
    return n is Po
}

fun moved(s: Span): Span requires s.low < 9 ensures result. {
    return s
}
"#;

/// A project with a package of its own, one of another publisher (`foo`) and
/// one named as a package of Dovy's (`kv`).
fn with_packages(own: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = paths::real(dir.path());
    let write = |file: &str, text: &str| {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for dep in ["foo", "kv"] {
        write(&format!("{dep}/dovy.toml"), &format!("[package]\nname = \"{dep}\"\nversion = \"0.1.0\"\n"));
        write(&format!("{dep}/src/lib.dovy"), &format!("pub fun {dep}Answer(): Int = 42\n"));
    }
    write(
        "app/dovy.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = { path = \"../foo\" }\nkv = { path = \"../kv\" }\n",
    );
    write(&format!("app/src/{own}/it.dovy"), "pub fun mine(): Int = 1\n");
    write("app/src/main.dovy", ROOTED);
    let app = root.join("app");
    (dir, app)
}

const ROOTED: &str = "import math.{PI}\nimport dovy.math.{PI}\nimport dovy.format.json\nimport dovy.kv.kvAnswer\nimport json.encode\n\nfun main() {}\n";

#[test]
fn imports_are_proposed_under_the_root() {
    for own in ["orders", "fs", "dovy"] {
        let (_dir, root) = with_packages(own);
        let doc = uri(&root.join("src/main.dovy"));
        let mut c = Pair::start(&root, "imports under the root");
        c.initialize(&root, json!({}));
        c.open(&doc, ROOTED);
        c.diagnostics("diagnostics of the imports", &doc);
        for (label, at) in [
            ("imports: packages", pos(0, 7)),
            ("imports: a package's declarations, without the root", pos(0, 13)),
            ("imports: after the root", pos(1, 12)),
            ("imports: a package's declarations", pos(1, 18)),
            ("imports: after a group", pos(2, 19)),
            ("imports: after a dependency", pos(3, 15)),
            ("imports: after a package's short name", pos(4, 12)),
        ] {
            c.request(label, "textDocument/completion", json!({ "textDocument": { "uri": doc }, "position": at }));
        }
        c.finish();
    }
}

#[test]
fn completion_in_a_condition() {
    let (_dir, root) = project(MAIN);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "completion in a condition");
    c.initialize(&root, json!({}));
    c.open(&doc, CONDITIONS);
    c.diagnostics("diagnostics of unfinished conditions", &doc);
    for (needle, skip) in [
        ("where it.", 9),
        ("result. {", 7),
        ("ensures res", 11),
        ("where it in", 6),
        ("requires s.low", 9),
        ("s.low <", 2),
        ("is Po", 5),
    ] {
        let place = json!({ "textDocument": { "uri": doc }, "position": at(CONDITIONS, needle, 0, skip) });
        c.request(&format!("completion after `{needle}`"), "textDocument/completion", place);
    }
    c.finish();
}

const AMBIENT: &str = r#"annotation AmbientRead on Function
annotation AmbientProvide on Function
annotation AmbientRoot on Parameter

value Session(user: String) {}

@AmbientRead
fun ambient<T>(): T {
    comptime if T.name == "" {
        fail("a type without a name")
    }
    fail("not provided")
}

@AmbientProvide
fun provide<T>(value: T, content: () -> Unit) {
    content()
}

fun render(@AmbientRoot content: () -> Unit) {
    content()
}

fun Profile() {
    print(ambient<Session>().user)
}

fun Page(title: String): Unit {
    print(title)
    Profile()
}

fun main() {
    render {
        provide(Session("ann")) {
            Page("home")
        }
    }
}
"#;

#[test]
fn the_ambient_values_a_function_needs() {
    let (_dir, root) = project(AMBIENT);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "ambient");
    c.initialize(&root, json!({}));
    c.open(&doc, AMBIENT);
    c.diagnostics("diagnostics of the ambient program", &doc);
    c.request(
        "inlay hints with ambient requirements",
        "textDocument/inlayHint",
        json!({ "textDocument": { "uri": doc }, "range": { "start": pos(0, 0), "end": pos(60, 0) } }),
    );
    c.finish();
}

const WRAPPED: &str = r#"annotation Quiet on Function, Type {
    comptime fun apply(target: FunctionDecl) = target.wrap { call -> call.proceed() }
}

annotation Loud(level: Int = 1) on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call -> call.proceed() }
}

@Quiet
class Shop(pub name: String) {
    @Loud(2)
    pub fun hello(): String = name
}

@Loud
fun plain(): Int = 1

fun main() {
    print(Shop("a").hello())
    print(plain())
}
"#;

/// A project whose own annotation has the name of a standard one, `@Cold`.
const MARKS: &str = r#"/// Counts the calls, up to `level`.
pub annotation Cold(level: Int = 1)
    on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call -> call.proceed() }
}

pub annotation Chilly = [Cold(3)]
"#;

const SHADOWING: &str = r#"import marks.{Cold, Chilly}

@Cold(2)
fun ice(): Int = 1

@Chilly
fun snow(): Int = 2

@Inline
fun rain(): Int = 3

fun main() {
    print(ice() + snow() + rain())
}
"#;

const SHADOWING_TEST: &str = r#"import marks.{Cold}

test "without it" {
    disabling(Cold) {
        assert ice() == 1
    }
}
"#;

/// Annotations that write members, a nested type and a declaration.
const WRITING: &str = r#"annotation Fluent on Type {
    comptime fun apply(target: TypeDecl) {
        target.addNestedType(quote {
            pub class Steps {
                pub var taken: Int = 0
            }
        })
        target.addStaticMethod(quote { fun steps(): Steps = Steps() })
    }
}

annotation Table on Type {
    comptime fun apply(target: TypeDecl) {
        target.addDeclaration(quote { fun rowOf${target.name}(x: ${target.name}): String = "row" })
    }
}

annotation Stored = [Table, Fluent]

annotation Marked on Type

@Data
@Table
class User(pub name: String)

@Stored
value Note(pub text: String)

@Marked
@Data
class Plain(pub n: Int)

fun main() {
    print(rowOfUser(User("a")))
    print(rowOfNote(Note("n")))
    print(Note.steps().taken)
    print(Plain(1))
}
"#;

#[test]
fn an_annotation_shows_the_code_it_wrote() {
    let (_dir, root) = project(WRITING);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "writing");
    c.initialize(&root, json!({}));
    c.open(&doc, WRITING);
    c.diagnostics("diagnostics of the writing program", &doc);
    for needle in ["Table\nclass User", "Data\n@Table", "Stored\nvalue", "Marked\n@Data", "User(pub", "Note(pub"] {
        let place = json!({ "textDocument": { "uri": doc }, "position": at(WRITING, needle, 0, 1) });
        c.request(&format!("hover at {needle:?}"), "textDocument/hover", place.clone());
        c.request(&format!("generated code at {needle:?}"), "dovy/generatedCode", place);
    }
    c.finish();
}

#[test]
fn an_annotation_is_followed_to_its_own_declaration() {
    let (_dir, root) = project(SHADOWING);
    std::fs::create_dir(root.join("src/marks")).unwrap();
    std::fs::write(root.join("src/marks/marks.dovy"), MARKS).unwrap();
    std::fs::write(root.join("src/main_test.dovy"), SHADOWING_TEST).unwrap();
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "shadowing");
    c.initialize(&root, json!({}));
    c.open(&doc, SHADOWING);
    c.diagnostics("diagnostics of the shadowing program", &doc);
    let mut place = json!({ "textDocument": { "uri": doc } });
    for needle in ["Cold(2)", "Cold, Chilly", "Chilly\nfun", "Inline"] {
        place["position"] = at(SHADOWING, needle, 0, 1);
        c.request(&format!("hover of the annotation at {needle:?}"), "textDocument/hover", place.clone());
        c.request(&format!("definition of the annotation at {needle:?}"), "textDocument/definition", place.clone());
    }
    place["position"] = at(SHADOWING, "Cold(2)", 0, 1);
    place["newName"] = json!("Frozen");
    c.request("rename of an annotation", "textDocument/rename", place.clone());
    place["position"] = at(SHADOWING, "2)", 0, 0);
    c.request("completion in an annotation's arguments", "textDocument/completion", place.clone());
    c.request("colours of annotations", "textDocument/semanticTokens/full", place);
    c.finish();
}

#[test]
fn a_function_shows_the_annotations_that_wrap_it() {
    let (_dir, root) = project(WRAPPED);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "wrapped");
    c.initialize(&root, json!({}));
    c.open(&doc, WRAPPED);
    c.diagnostics("diagnostics of the wrapped program", &doc);
    c.request(
        "hover of a wrapped method",
        "textDocument/hover",
        json!({ "textDocument": { "uri": doc }, "position": at(WRAPPED, "hello()", 0, 1) }),
    );
    c.request(
        "inlay hints with wrappers",
        "textDocument/inlayHint",
        json!({ "textDocument": { "uri": doc }, "range": { "start": pos(0, 0), "end": pos(60, 0) } }),
    );
    c.request(
        "references of a wrapped method",
        "textDocument/references",
        json!({ "textDocument": { "uri": doc }, "position": at(WRAPPED, "hello()", 0, 1), "context": { "includeDeclaration": true } }),
    );
    c.request(
        "definition of a wrapped function",
        "textDocument/definition",
        json!({ "textDocument": { "uri": doc }, "position": at(WRAPPED, "plain()", 1, 1) }),
    );
    c.finish();
}

const HIERARCHY: &str = r#"trait Shape {
    fun area(): f64
}

open class Base(pub n: Int)

class Derived(m: Int) : Base(m)

value Sq(s: f64) : Shape {
    pub fun area(): f64 { s * s }
}

fun helper(x: Int): Int {
    x * 2
}

fun twice(x: Int): Int {
    helper(helper(x))
}

fun main() {
    print(twice(1))
    print(Derived(2).n)
    print(Sq(2.0).area())
}
"#;

#[test]
fn call_and_type_hierarchies() {
    let (_dir, root) = project(MAIN);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "hierarchies");
    c.initialize(&root, json!({}));
    c.open(&doc, HIERARCHY);
    c.diagnostics("diagnostics of the hierarchy", &doc);
    let td = json!({ "uri": doc });
    let items = c.request(
        "prepare call hierarchy",
        "textDocument/prepareCallHierarchy",
        json!({ "textDocument": td, "position": at(HIERARCHY, "twice(x", 0, 0) }),
    );
    let twice = items[0].clone();
    c.request("incoming calls", "callHierarchy/incomingCalls", json!({ "item": twice }));
    c.request("outgoing calls", "callHierarchy/outgoingCalls", json!({ "item": twice }));
    let items = c.request(
        "prepare type hierarchy",
        "textDocument/prepareTypeHierarchy",
        json!({ "textDocument": td, "position": at(HIERARCHY, "Base(pub", 0, 0) }),
    );
    let subs = c.request("subtypes of a class", "typeHierarchy/subtypes", json!({ "item": items[0] }));
    c.request("supertypes of a class", "typeHierarchy/supertypes", json!({ "item": subs[0] }));
    let items = c.request(
        "prepare type hierarchy of a trait",
        "textDocument/prepareTypeHierarchy",
        json!({ "textDocument": td, "position": at(HIERARCHY, "Shape {", 0, 0) }),
    );
    c.request("subtypes of a trait", "typeHierarchy/subtypes", json!({ "item": items[0] }));
    c.finish();
}

#[test]
fn test_files_and_files_that_come_later() {
    let (_dir, root) = project(MAIN);
    std::fs::create_dir(root.join("tests")).unwrap();
    let test_text = "test \"adds\" {\n    assert add(1, 2) == 3\n}\n";
    std::fs::write(root.join("tests/geo_test.dovy"), test_text).unwrap();
    let test_doc = uri(&root.join("tests/geo_test.dovy"));
    let main_doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "test files");
    c.request(
        "initialize with watched files",
        "initialize",
        json!({
            "processId": null,
            "rootUri": uri(&root),
            "capabilities": { "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } } },
        }),
    );
    c.notify("initialized", json!({}));
    let a = c.rust.next();
    let b = c.dovy.next();
    c.compare("register the watchers", &a, &b);
    c.rust.write(&json!({ "jsonrpc": "2.0", "id": a["id"], "result": null }));
    c.dovy.write(&json!({ "jsonrpc": "2.0", "id": b["id"], "result": null }));

    c.open(&test_doc, test_text);
    c.diagnostics("diagnostics of a test file", &test_doc);
    let broken = test_text.replace("add(1, 2)", "add(1, \"two\")");
    c.change(&test_doc, 2, &broken);
    c.diagnostics("an error in a test file", &test_doc);
    c.request(
        "definition from a test file",
        "textDocument/definition",
        json!({ "textDocument": { "uri": test_doc }, "position": at(&broken, "add(", 0, 0) }),
    );

    std::fs::write(root.join("src/extra.dovy"), "internal fun triple(x: Int): Int {\n    x * 3\n}\n").unwrap();
    c.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&root.join("src/extra.dovy")), "type": 1 }] }),
    );
    let using = MAIN.replace("print(total)", "print(triple(total))");
    c.open(&main_doc, &using);
    c.diagnostics("a file created on disk", &main_doc);
    c.finish();
}

const DEEPER: &str = r#"@Data
class User(pub name: String, pub age: Int)

value Big(a: Int, b: Int, c: Int, d: Int, e: Int, f: Int, g: Int, h: Int, i: Int)

open class Animal {
    pub fun speak(): String = "..."
}

class Dog : Animal() {}

class Node(pub name: String) {
    pub var parent: Node? = null
}

fun area(width: Int, height: Int, unit: Int): Int = width * height

fun main() {
    let bigs = [Big(1, 2, 3, 4, 5, 6, 7, 8, 9)]
    for big in bigs {
        print(big.a)
    }
    print(area(2, 3 + 1, 0))
    print(area(4, 5, 0))
    print(User("Ada", 36).show())
    print(Node("root").name)
    print(Dog().speak())
}
"#;

#[test]
fn deeper_lints_signatures_and_generated_code() {
    let (_dir, root) = project(MAIN);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "deeper");
    c.initialize(&root, json!({}));
    c.open(&doc, DEEPER);
    c.diagnostics("deeper lints", &doc);
    let p = |needle: &str, skip: u32| at(DEEPER, needle, 0, skip);
    actions(&mut c, "actions: a possible cycle", &doc, p("parent", 0), p("parent", 0));
    actions(&mut c, "actions: inline a call", &doc, p("area(2", 0), p("area(2", 0));
    actions(&mut c, "actions: move a parameter", &doc, p("width", 0), p("width", 0));
    actions(&mut c, "actions: remove a parameter", &doc, p("unit", 0), p("unit", 0));
    c.request(
        "hover on a generating annotation",
        "textDocument/hover",
        json!({ "textDocument": { "uri": doc }, "position": p("Data", 0) }),
    );
    c.request(
        "generated code",
        "dovy/generatedCode",
        json!({ "textDocument": { "uri": doc }, "position": p("User", 0) }),
    );
    c.finish();
}

const LIBRARY: &str = r#"import math.{BigInt, PI}

fun main() {
    let xs = [3, 1, 2].sorted()
    print(BigInt.of(12).gcd(BigInt.of(18)))
    print(PI)
    print(xs.count)
}
"#;

#[test]
fn the_library_single_files_and_closing() {
    let dir = tempfile::tempdir().unwrap();
    let root = paths::real(dir.path());
    // A file outside any project is checked alone.
    std::fs::write(root.join("alone.dovy"), LIBRARY).unwrap();
    let doc = uri(&root.join("alone.dovy"));
    let mut c = Pair::start(&root, "library");
    c.initialize(&root, json!({}));
    c.open(&doc, LIBRARY);
    c.diagnostics("diagnostics of a single file", &doc);
    let td = json!({ "uri": doc });
    let p = |needle: &str, skip: u32| json!({ "textDocument": td, "position": at(LIBRARY, needle, 0, skip) });
    c.request("hover on a prelude function", "textDocument/hover", p("print(BigInt", 0));
    c.request("hover on a library function", "textDocument/hover", p("gcd(", 0));
    c.request("hover on a method of the prelude", "textDocument/hover", p("sorted()", 0));
    c.request("hover on a library constant", "textDocument/hover", p("PI)", 0));
    c.request("definition of a library type", "textDocument/definition", p("BigInt.of(12", 0));
    c.request("definition in the prelude", "textDocument/definition", p("print(BigInt", 0));
    c.request("definition in the library", "textDocument/definition", p("gcd(", 0));
    c.request("rename in the library", "textDocument/prepareRename", p("gcd(", 0));
    c.request("completion on a list", "textDocument/completion", p("count)", 0));
    c.request("signature help of a library call", "textDocument/signatureHelp", p("BigInt.of(18", 0));
    // A syntax error, then the file closed: its diagnostics are kept until
    // it is checked from disk again.
    let broken = LIBRARY.replace("print(xs.count)", "print(xs.count");
    c.change(&doc, 2, &broken);
    c.diagnostics("a syntax error", &doc);
    let missing = LIBRARY.replace("{BigInt, PI}", "{BigInt, PI, nothere}");
    c.change(&doc, 3, &missing);
    c.diagnostics("an import of a name the package lacks", &doc);
    c.notify("textDocument/didSave", json!({ "textDocument": td }));
    c.notify("textDocument/didClose", json!({ "textDocument": td }));
    c.request("workspace symbols after closing", "workspace/symbol", json!({ "query": "main" }));
    c.finish();
}

const SCRIPT: &str = "import math.{PI}

let name = \"dovy\"
if name.isEmpty() {
    print(PI)
}
let shown = name.toU
";

/// Statements outside any function, as in a notebook: the code of a
/// script is known as a function's is.
#[test]
fn a_script_is_completed_and_described() {
    let dir = tempfile::tempdir().unwrap();
    let root = paths::real(dir.path());
    std::fs::write(root.join("script.dovy"), SCRIPT).unwrap();
    let doc = uri(&root.join("script.dovy"));
    let mut c = Pair::start(&root, "script");
    c.initialize(&root, json!({}));
    c.open(&doc, SCRIPT);
    c.diagnostics("diagnostics of a script", &doc);
    let td = json!({ "uri": doc });
    let p = |needle: &str, skip: u32| json!({ "textDocument": td, "position": at(SCRIPT, needle, 0, skip) });
    c.request("completion in a script", "textDocument/completion", p("name.toU", 8));
    c.request("hover on a script's variable", "textDocument/hover", p("name.isEmpty", 0));
    c.request("hover on a method a script calls", "textDocument/hover", p("isEmpty", 0));
    c.request("definition of a script's variable", "textDocument/definition", p("name.isEmpty", 0));
    c.request(
        "references of a script's variable",
        "textDocument/references",
        json!({ "textDocument": td, "position": at(SCRIPT, "name", 0, 0), "context": { "includeDeclaration": true } }),
    );
    c.finish();
}

const KINDS_MAIN: &str = r#"internal class Node(pub id: Int)

class Leaf(pub id: Int)

internal open class Shape {
    fun area(): Int = 0
}

open class Marker {
    fun tag(): Int = 1
}

class Square(pub side: Int) : Shape() {}

class Dot : Marker() {}

fun main() {
    print(Leaf(1).id + Square(2).side + Dot().tag())
    print(same(Node(1), Node(2)))
}
"#;

const KINDS_OTHER: &str = r#"internal fun same(a: Node, b: Node): Bool = a === b

internal fun plain(): Shape = Shape()
"#;

#[test]
fn lints_about_a_class_kind_read_the_whole_program() {
    let (_dir, root) = project(KINDS_MAIN);
    let other = root.join("src/other.dovy");
    std::fs::write(&other, KINDS_OTHER).unwrap();
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "class kinds");
    c.initialize(&root, json!({}));
    c.open(&doc, KINDS_MAIN);
    c.diagnostics("lints about class kinds", &doc);
    std::fs::write(&other, KINDS_OTHER.replace("a === b", "a.id == b.id")).unwrap();
    c.notify("workspace/didChangeWatchedFiles", json!({ "changes": [{ "uri": uri(&other), "type": 2 }] }));
    c.diagnostics("lints after another file changed", &doc);
    c.finish();
}

const KNOWN_TESTS: &str = r#"type Port = Int where 1 <= it and it <= 65535

fun open(port: Port, name: String?): Int {
    let debug = false
    if debug { print("opening") }
    if port > 0 { print("open") }
    if name != null {
        if name != null { print(name) }
    }
    return port
}

fun main() {
    print(open(80, "a"))
}
"#;

// Without the test that is known on line 9, `digit(y)` surely fails and the
// program is refused, so that test stays.
const KEPT_TEST: &str = r#"type Digit = Int where it >= 0 and it <= 9

fun digit(d: Digit): Int = d

fun last(n: Int): Int {
    var y = 3
    if n > 5 {
        if n > 1 { print("one") }
        if n > 2 { y = 20 }
        if n > 3 { print("three") }
        return digit(y)
    }
    return y
}

fun main() {
    print(last(1))
}
"#;

#[test]
fn a_test_that_hides_an_error_is_kept() {
    let (_dir, root) = project(KEPT_TEST);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "kept tests");
    c.initialize(&root, json!({}));
    c.open(&doc, KEPT_TEST);
    c.diagnostics("tests of which one hides an error", &doc);
    actions(&mut c, "the test that hides an error", &doc, pos(8, 12), pos(8, 12));
    actions(&mut c, "a test beside it", &doc, pos(7, 12), pos(7, 12));
    c.request(
        "every test but the one that hides an error",
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": doc },
            "range": { "start": pos(0, 0), "end": pos(0, 0) },
            "context": { "diagnostics": [], "only": ["source"] },
        }),
    );
    c.finish();
}

#[test]
fn a_test_whose_answer_is_known_is_shown() {
    let (_dir, root) = project(KNOWN_TESTS);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "known tests");
    c.initialize(&root, json!({}));
    c.open(&doc, KNOWN_TESTS);
    c.diagnostics("tests whose answer is known", &doc);
    actions(&mut c, "a known test", &doc, pos(5, 8), pos(5, 8));
    actions(&mut c, "a test known from a `let`", &doc, pos(4, 8), pos(4, 8));
    c.request(
        "every known test",
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": doc },
            "range": { "start": pos(0, 0), "end": pos(0, 0) },
            "context": { "diagnostics": [], "only": ["source"] },
        }),
    );
    let text = format!("// Ports.\n\n{}", KNOWN_TESTS.replace("port > 0", "port > 1"));
    c.change(&doc, 2, &text);
    c.diagnostics("the same after an edit", &doc);
    c.finish();
}

#[test]
fn migrated_code_shows_its_original() {
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    std::fs::write(base.join("shop.py"), "RATE = 2\n\ndef price(n):\n    return n * RATE\n").unwrap();
    let root = base.join("out");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"geo\"\nversion = \"0.1.0\"\nedition = \"2027\"\n")
        .unwrap();
    let text = "// Translated by `dovy migrate` from shop.py; each part names its original lines.\n\n\
                // ../shop.py:3-4\nfun price(n: Int): Int = n * 2\n\n// ../gone.py:1-2\nfun main() {\n    print(price(21))\n}\n";
    let main = root.join("src/main.dovy");
    std::fs::write(&main, text).unwrap();
    let doc = uri(&main);
    let mut c = Pair::start(&root, "migrated code");
    c.initialize(&root, json!({}));
    c.open(&doc, text);
    c.diagnostics("diagnostics of migrated code", &doc);
    let at = |line: u32, character: u32| json!({ "textDocument": { "uri": doc }, "position": pos(line, character) });
    c.request("the original of a part", "dovy/originalSource", at(3, 4));
    c.request("no original before the first part", "dovy/originalSource", at(0, 0));
    c.request("the original of a part not found", "dovy/originalSource", at(7, 4));
    c.request("hover on a source map", "textDocument/hover", at(2, 5));
    c.request("hover on a source map not found", "textDocument/hover", at(5, 5));
    c.request("definition on a source map", "textDocument/definition", at(2, 5));
    c.request("definition on a source map not found", "textDocument/definition", at(5, 5));
    c.request("hover in migrated code", "textDocument/hover", at(7, 11));
    c.finish();
}

/// `dovy fix` and `dovy check --json` (18.2) of the compiler written in
/// Dovy give what this one gives: the same problems, fixes, classes and
/// causes, the same fixes applied and listed, the same file after.
#[test]
fn fix_and_check_json_as_the_rust_compiler_gives_them() {
    const PROGRAM: &str = "import time.Instant\n\n@MustUse\nfun next(n: Int): Int = n + 1\n\nfun total(xs: List<Int>): Int {\n    var sum = 0\n    let unused = 3\n    for x in xs {\n        sum += x\n    }\n    next(sum)\n    return sum\n}\n\nfun main() {\n    let counts = [1, 2, 3]\n    print(totl(counts))\n    print(totl([4]))\n}\n";
    let run = |rust: bool, dir: &Path, args: &[&str]| {
        let mut command = if rust { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(dovyc()) };
        command
            .env("DOVY_STD", root().join("src/std"))
            .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"));
        command.current_dir(dir).args(args).output().expect("runs the compiler")
    };
    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    for d in &dirs {
        std::fs::write(d.path().join("main.dovy"), PROGRAM).unwrap();
    }
    let json = |rust: bool| {
        let out = run(rust, dirs[0].path(), &["check", "--json", "main.dovy"]);
        assert_eq!(out.status.code(), Some(1));
        serde_json::from_slice::<Value>(&out.stdout).expect("JSON")
    };
    assert_eq!(json(false), json(true));
    // Where each problem starts and ends, for problems of many kinds.
    for name in [
        "arrays",
        "build_facts",
        "c_calls",
        "c_variadic",
        "call_mistakes",
        "composed_routes",
        "cpp_callbacks",
        "distributed",
        "generics",
        "inout",
        "lambdas",
        "locks",
        "locks_subclass",
        "must_consume",
        "range_values",
        "reflection_construct",
        "remote_tasks",
        "shared",
        "simd",
        "type_condition_computed_constant",
        "wrapping",
        "wrapping_refused",
    ] {
        let of = |rust| {
            let out =
                run(rust, &root().join("tests/conformance/errors"), &["check", "--json", &format!("{name}.dovy")]);
            serde_json::from_slice::<Value>(&out.stdout).expect("JSON")
        };
        assert_eq!(of(false), of(true), "{name}");
    }
    for args in [&["fix", "--dry-run", "main.dovy"][..], &["fix", "main.dovy"], &["fix", "--compiles", "main.dovy"]] {
        let rust = run(true, dirs[0].path(), args);
        let dovy = run(false, dirs[1].path(), args);
        assert_eq!(String::from_utf8_lossy(&dovy.stdout), String::from_utf8_lossy(&rust.stdout), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&dovy.stderr), String::from_utf8_lossy(&rust.stderr), "{args:?}");
        let text = |d: &tempfile::TempDir| std::fs::read_to_string(d.path().join("main.dovy")).unwrap();
        assert_eq!(text(&dirs[1]), text(&dirs[0]), "{args:?}");
    }
    // The lint `unproved-condition` of a project, and its fixes.
    let projects = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    for d in &projects {
        std::fs::create_dir(d.path().join("src")).unwrap();
        std::fs::copy(root().join("src/compiler-rs/dovy_cli/tests/fix/unproved.dovy"), d.path().join("src/main.dovy"))
            .unwrap();
        let manifest =
            "[package]\nname = \"unproved\"\nversion = \"0.1.0\"\n\n[lints]\nunproved-condition = \"warn\"\n";
        std::fs::write(d.path().join("dovy.toml"), manifest).unwrap();
    }
    for args in [&["check", "--json"][..], &["check"], &["fix", "--compiles"]] {
        let rust = run(true, projects[0].path(), args);
        let dovy = run(false, projects[if args[0] == "fix" { 1 } else { 0 }].path(), args);
        assert_eq!(String::from_utf8_lossy(&dovy.stdout), String::from_utf8_lossy(&rust.stdout), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&dovy.stderr), String::from_utf8_lossy(&rust.stderr), "{args:?}");
    }
    let [rust, dovy] = projects.map(|d| std::fs::read_to_string(d.path().join("src/main.dovy")).unwrap());
    assert_eq!(dovy, rust);
    // The tests whose answer is known, then those that need a choice: a
    // test that hides an error, two of which one stays, and a `return`
    // that leaves nothing to reach after it.
    for name in ["known", "hides", "both", "leaves", "mixed"] {
        for d in &dirs {
            let from = root().join(format!("src/compiler-rs/dovy_cli/tests/fix/{name}.dovy"));
            std::fs::copy(from, d.path().join("main.dovy")).unwrap();
        }
        for args in [&["fix", "main.dovy"][..], &["fix", "--compiles", "main.dovy"]] {
            let found = [true, false].map(|rust| {
                let dir = &dirs[usize::from(!rust)];
                let out = run(rust, dir.path(), args);
                assert!(out.status.success(), "{name} {args:?}");
                let text = std::fs::read_to_string(dir.path().join("main.dovy")).unwrap();
                (text, String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
            });
            assert_eq!(found[1], found[0], "{name} {args:?}");
        }
    }
}

/// Configuration files (24.3): their problems, and completion, hover and
/// the declaration of a key at the start, the middle and the end of
/// every line of the files of src/compiler-rs/dovy_cli/tests/settings, in the
/// four formats; then a file edited, and one changed on disk.
#[test]
fn configuration_files_are_checked_and_completed() {
    let fixtures = root().join("src/compiler-rs/dovy_cli/tests/settings");
    let main = std::fs::read_to_string(fixtures.join("main.dovy")).unwrap();
    for kind in ["errors", "warnings"] {
        let (_dir, root) = project(&main);
        std::fs::create_dir(root.join("config")).unwrap();
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        for e in std::fs::read_dir(fixtures.join(kind).join("config")).unwrap().flatten() {
            let to = root.join("config").join(e.file_name());
            std::fs::copy(e.path(), &to).unwrap();
            files.push((to.clone(), std::fs::read_to_string(&to).unwrap()));
        }
        files.sort();
        let mut c =
            Pair::start(&root, if kind == "errors" { "settings with errors" } else { "settings with warnings" });
        c.request(
            "initialize with watched files",
            "initialize",
            json!({
                "processId": null,
                "rootUri": uri(&root),
                "capabilities": { "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } } },
            }),
        );
        c.notify("initialized", json!({}));
        let a = c.rust.next();
        let b = c.dovy.next();
        c.rust.write(&json!({ "jsonrpc": "2.0", "id": a["id"], "result": null }));
        c.dovy.write(&json!({ "jsonrpc": "2.0", "id": b["id"], "result": null }));
        let mut requests = 0;
        for (path, text) in &files {
            let doc = uri(path);
            c.open(&doc, text);
            let found = c.diagnostics("problems of a configuration file", &doc);
            if kind == "errors" {
                assert!(!found.is_empty(), "{} has no problem", path.display());
            }
            for (line, written) in text.lines().enumerate() {
                let length = written.len() as u32;
                let mut columns = vec![0, length / 2, length];
                columns.dedup();
                for column in columns {
                    let params = json!({ "textDocument": { "uri": doc }, "position": pos(line as u32, column) });
                    c.request("completion in a configuration file", "textDocument/completion", params.clone());
                    c.request("hover in a configuration file", "textDocument/hover", params.clone());
                    c.request("declaration of a setting", "textDocument/definition", params.clone());
                    c.request("usages of a setting", "textDocument/references", {
                        let mut p = params.clone();
                        p["context"] = json!({ "includeDeclaration": true });
                        p
                    });
                    c.request("renaming a key", "textDocument/prepareRename", params.clone());
                    c.request("renaming a key", "textDocument/rename", {
                        let mut p = params.clone();
                        p["newName"] = json!("renamed-key");
                        p
                    });
                    c.request(
                        "quick fixes in a configuration file",
                        "textDocument/codeAction",
                        json!({
                            "textDocument": { "uri": doc },
                            "range": { "start": pos(line as u32, 0), "end": pos(line as u32, length) },
                            "context": { "diagnostics": [] },
                        }),
                    );
                    requests += 7;
                }
            }
        }
        assert!(requests > 100, "only {requests} requests");
        // Edited: the problems follow what the editor holds.
        let (path, _) = files.iter().find(|(p, _)| p.extension().is_some_and(|x| x != "json")).unwrap();
        let doc = uri(path);
        c.change(&doc, 2, "port = 1\nmode = \"Fast\"\n\n[pool]\nmax-sise = 3\n");
        c.diagnostics("problems after an edit", &doc);
        // Changed on disk by another program, while it is not open.
        c.notify("textDocument/didClose", json!({ "textDocument": { "uri": doc } }));
        let other = root.join("config/late.yaml");
        std::fs::write(&other, "port: none\npool:\n  max-size: 9000\n").unwrap();
        c.notify("workspace/didChangeWatchedFiles", json!({ "changes": [{ "uri": uri(&other), "type": 1 }] }));
        // A request makes both check again.
        let main_doc = uri(&root.join("src/main.dovy"));
        c.open(&main_doc, &main);
        c.diagnostics("diagnostics of the program", &main_doc);
        // Fields of the configuration types: hover, usages and renaming
        // reach the configuration files.
        for (line, written) in main.lines().enumerate() {
            for (column, _) in written.match_indices("pub ") {
                let params =
                    json!({ "textDocument": { "uri": main_doc }, "position": pos(line as u32, column as u32 + 5) });
                c.request("hover on a field", "textDocument/hover", params.clone());
                c.request("usages of a field", "textDocument/references", {
                    let mut p = params.clone();
                    p["context"] = json!({ "includeDeclaration": true });
                    p
                });
                c.request("renaming a field", "textDocument/rename", {
                    let mut p = params;
                    p["newName"] = json!("renamedField");
                    p
                });
            }
        }
        c.diagnostics("problems of a file created on disk", &uri(&other));
        c.finish();
    }
}

/// The renames, the usages and the hovers at each mark of
/// `lsp/renames.dovy`.
#[test]
fn a_rename_reaches_every_place_of_the_name() {
    let text = include_str!("lsp/renames.dovy");
    let (_dir, root) = project(text);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "renames");
    c.initialize(&root, json!({}));
    c.open(&doc, text);
    c.diagnostics("the program", &doc);
    const MARK: &str = "/*@*/";
    for nth in 0..text.matches(MARK).count() {
        let place = json!({ "textDocument": { "uri": doc }, "position": at(text, MARK, nth, MARK.len() as u32) });
        c.request("hover at a mark", "textDocument/hover", place.clone());
        c.request("usages at a mark", "textDocument/references", place.clone());
        c.request("prepare at a mark", "textDocument/prepareRename", place.clone());
        let mut rename = place;
        rename["newName"] = json!("Other");
        c.request("rename at a mark", "textDocument/rename", rename);
    }
    c.finish();
}

/// Renames that are refused, with and without an error in the program, and
/// the hover on a type parameter, which has none.
#[test]
fn a_rename_that_breaks_the_program_is_refused() {
    let text = include_str!("lsp/refused.dovy");
    let (_dir, root) = project(text);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "refused renames");
    c.initialize(&root, json!({}));
    c.open(&doc, text);
    c.diagnostics("the program", &doc);
    let ask = |c: &mut Pair| {
        for (needle, new) in [("fun fibonacci", "fib"), ("fun twice", "double"), ("fun twice", "main")] {
            let place = at(text, needle, 0, 4);
            let params = json!({ "textDocument": { "uri": doc }, "position": place, "newName": new });
            c.rename("a rename tried", params);
        }
    };
    ask(&mut c);
    c.change(&doc, 2, &format!("{text}\nfun wrong(): Int = twice(\"a\")\n"));
    c.diagnostics("the program with an error", &doc);
    ask(&mut c);
    let generic = include_str!("lsp/renames.dovy");
    c.change(&doc, 3, generic);
    c.diagnostics("the generic program", &doc);
    let place = json!({ "textDocument": { "uri": doc }, "position": at(generic, "first<T>", 0, 6) });
    assert_eq!(c.request("hover on a type parameter", "textDocument/hover", place), Value::Null);
    c.finish();
}

/// `lsp --source`, with which the editors open the library's rows of a
/// recording: the file where go to definition shows a source of the library.
#[test]
fn the_sources_of_the_library_are_shown() {
    let lines = |path: &Path| std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let mut shown_by = Vec::new();
    for (who, program) in [("dovy", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovyc", dovyc())] {
        let ask = |name: &str| {
            let out = Command::new(&program).current_dir(root()).args(["lsp", "--source", name]).output().unwrap();
            (out.status.code(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
        };
        // The prelude is several files, one after the other, `prelude.dovy`
        // first, and a place in it counts the lines of them all.
        for (name, source) in [
            ("<prelude>", "src/compiler-rs/dovy_hir/src/prelude.dovy"),
            ("<std>/json/json.dovy", "src/std/json/json.dovy"),
        ] {
            let (status, shown, said) = ask(name);
            assert_eq!(status, Some(0), "{who}: {said}");
            let text = lines(Path::new(shown.trim_end()));
            assert!(text.starts_with(&lines(&root().join(source))), "{who}: {name} in {shown}");
            shown_by.push(text);
        }
        for name in ["<std>/../../README.md", "<test runner>", "src/main.dovy"] {
            let (status, shown, said) = ask(name);
            assert!(status == Some(1) && shown.is_empty(), "{who}: {shown}");
            assert!(said.contains(&format!("the library has no source `{name}`")), "{who}: {said}");
        }
    }
    assert!(shown_by[0] == shown_by[2] && shown_by[1] == shown_by[3], "the two compilers show other sources");
}

fn complete(c: &mut Pair, label: &str, doc: &str, at: Value) {
    c.request(label, "textDocument/completion", json!({ "textDocument": { "uri": doc }, "position": at }));
}

/// What is proved and what is checked, on hover and inline, the contract of
/// a function, the tests written before what is not proved, and completion
/// in a clause, before and after a line is added above.
#[test]
fn what_is_proved_and_what_is_checked() {
    const TEXT: &str = r#"type Port = Int where it in 1..65535
type Names = List<String> where it.count > 0

const LIMIT: Int = 100

lazy let START: Int = LIMIT * 2

/// Half of a count.
fun half(n: Int, by: Int = 2): Int
    requires n > 0 and by > 0
    requires n != 7
    ensures result <= n {
    if by > 1 {
        return n - by * by
    }
    n / 2
}

value Room(seats: Int, taken: List<Int>) {
    pub fun take(count: Int): Int
        requires count <= self.seats and count >= 0
        ensures result >= 0 {
        self.seats - count
    }

    fun at(i: Int): Int = taken[i]
}

trait Counter {
    fun next(by: Int): Int
        requires by > 0
}

class Up(var n: Int) : Counter {
    pub fun next(by: Int): Int {
        n += by
        n
    }
}

pub fun open(port: Port, names: Names): Port {
    print(names[0])
    port
}

fun pick(xs: List<Int>, i: Int): Int {
    xs[i]
}

pub fun some(a: Int, b: Int, xs: List<Int>, room: Room, names: List<String>): Int {
    let q = a / b + a % b
    print(xs[a])
    print(half(a, by = 3) + half(xs.count))
    print(half(a + 1, b))
    print(room.take(a))
    print(room.at(a))
    print(Up(1).next(b))
    let p = open(a, names)
    if xs[q] > 1 {
        print(half(4, 3))
    } else if xs[b] > 1 {
        print(pick(xs, 0))
    }
    for i in 0..<xs.count {
        print(xs[i] + q * p)
    }
    let small = u8(a)
    let each = xs.map { x -> x / b }
    let whole = if b > 2 then xs[b] else 0
    let port: Port = b
    if a == 1 {
        print(half(0))
    }
    LIMIT + whole + START + port + Int(small) + each.count
}

fun main() {
    print(some(3, 1, [1, 2, 3, 4], Room(3, [1]), ["a"]))
    print(pick([1, 2], 1))
}
"#;
    let (_dir, root) = project(TEXT);
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, "proofs");
    c.initialize(&root, json!({}));
    c.open(&doc, TEXT);
    c.diagnostics("diagnostics", &doc);
    // `half(0)` can never be called: without it there is no error.
    let sound = TEXT.replace("half(0)", "half(1)");
    let moved = sound.replace("/// Half", "// A line more.\n/// Half");
    for (version, text) in [(1, TEXT), (2, sound.as_str()), (3, moved.as_str())] {
        if version > 1 {
            c.change(&doc, version, text);
            c.diagnostics("diagnostics", &doc);
        }
        let end = pos(text.lines().count() as u32, 0);
        let all = json!({ "textDocument": { "uri": doc }, "range": { "start": pos(0, 0), "end": end } });
        let hints = c.request("the hints", "textDocument/inlayHint", all).to_string();
        assert!(hints.contains("checked: n > 0 and by > 0"), "{hints}");
        for (line, written) in text.lines().enumerate().filter(|_| version > 1) {
            // Where each name, number and sign starts.
            let same = |a: char, b: char| a.is_alphanumeric() && b.is_alphanumeric();
            let starts = written.char_indices().scan(' ', |last, (i, ch)| {
                let begins = !ch.is_whitespace() && !same(std::mem::replace(last, ch), ch);
                Some(begins.then_some(i))
            });
            for i in starts.flatten() {
                let at = pos(line as u32, i as u32);
                let params = json!({ "textDocument": { "uri": doc }, "position": at });
                c.request(&format!("hover at {line}:{i}"), "textDocument/hover", params.clone());
                if version == 2 {
                    let label = format!("actions at {line}:{i}");
                    actions(&mut c, &label, &doc, at.clone(), at);
                    c.request(&format!("signature at {line}:{i}"), "textDocument/signatureHelp", params);
                }
            }
        }
    }
    for needle in ["requires n", "where it", "ensures res", "let q = a", "print(xs["] {
        complete(&mut c, needle, &doc, at(&moved, needle, 0, needle.len() as u32));
    }
    let unfinished = [
        "fun third(n: Int): Int req\n\nfun main() {\n    print(1)\n}\n",
        "fun third(n: Int): Int\n    requires n > 0\n    ens {\n    n / 3\n}\n\nfun main() {\n    print(third(3))\n}\n",
        "fun third(n: Int): Int\n    requires n > 0 and \n\nfun main() {\n    print(1)\n}\n",
        "type Port = Int wh\n\nfun main() {\n    print(1)\n}\n",
        "fun main() {\n    let first = 1\n    let second = \n}\n",
        "fun main() {\n    let first = 1\n    let second = fi\n}\n",
        "fun main() {\n    let first = 1\n    let second = first + unknown\n    second\n}\n",
    ];
    for (version, text) in (4..).zip(unfinished) {
        c.change(&doc, version, text);
        c.diagnostics("diagnostics", &doc);
        // At the end of the line that is being written.
        let ends = [" req", "ens", "and ", " wh", "second = ", "second = fi", "+ unknown"];
        let needle = ends[version as usize - 4];
        complete(&mut c, &format!("completion in {text:?}"), &doc, at(text, needle, 0, needle.len() as u32));
    }
    c.finish();
}

/// Both servers with `text` open as a program beside the package `shapes`, in
/// an editor that fills in arguments.
fn writing(scenario: &'static str, text: &str) -> (tempfile::TempDir, Pair, String) {
    let (dir, root) = project(text);
    std::fs::create_dir(root.join("src/shapes")).unwrap();
    std::fs::write(root.join("src/shapes/it.dovy"), SHAPES).unwrap();
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Pair::start(&root, scenario);
    let capabilities = json!({ "textDocument": { "completion": { "completionItem": { "snippetSupport": true } } } });
    c.initialize(&root, capabilities);
    c.open(&doc, text);
    (dir, c, doc)
}

/// The place after the first `needle` of `text`.
fn after(text: &str, needle: &str) -> Value {
    let end = text.find(needle).expect("the needle is there") + needle.len();
    let line = text[..end].matches('\n').count() as u32;
    pos(line, (end - text[..end].rfind('\n').map_or(0, |i| i + 1)) as u32)
}

#[test]
fn completion_imports_documents_and_fills_in() {
    let (_dir, mut c, doc) = writing("completion while writing", TYPED);
    c.diagnostics("diagnostics while writing", &doc);
    for (needle, what) in PLACES {
        complete(&mut c, what, &doc, after(TYPED, needle));
    }
    // Where nothing is typed yet.
    for needle in ["let sum = ", "print(1) ", "fun main() {\n    ", "second: Int, ", "fun named() {}\n"] {
        complete(&mut c, needle, &doc, after(TYPED, needle));
    }
    c.finish();
}

#[test]
fn fixes_write_what_is_missing() {
    let (_dir, mut c, doc) = writing("fixes", "fun main() {}\n");
    c.diagnostics("diagnostics", &doc);
    let mut version = 1;
    for (text, needle, title, _) in FIXED {
        version += 1;
        c.change(&doc, version, text);
        c.diagnostics(title, &doc);
        let place = at(text, needle, 0, needle.len() as u32 - 1);
        actions(&mut c, title, &doc, place.clone(), place);
    }
    c.finish();
}

#[test]
fn imports_are_put_in_order() {
    let (_dir, mut c, doc) = writing("imports in order", IMPORTS);
    c.diagnostics("diagnostics", &doc);
    let start = pos(0, 0);
    c.request(
        "organise the imports",
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": doc },
            "range": { "start": start, "end": start },
            "context": { "diagnostics": [], "only": ["source.organizeImports"] },
        }),
    );
    c.finish();
}

#[test]
fn parts_of_a_text_fold_and_selections_grow() {
    for text in [FOLDED, TYPED, MAIN, IMPORTS, SHAPES] {
        let (_dir, mut c, doc) = writing("folding and selection", text);
        c.request("folding", "textDocument/foldingRange", json!({ "textDocument": { "uri": doc } }));
        let places: Vec<Value> = (0..text.lines().count() as u32).flat_map(|l| [pos(l, 0), pos(l, 9)]).collect();
        let params = json!({ "textDocument": { "uri": doc }, "positions": places });
        c.request("selection", "textDocument/selectionRange", params);
        c.finish();
    }
}

#[test]
fn completion_does_not_wait_for_the_check() {
    let text = lsp_writing::long_program();
    let (_dir, mut c, doc) = writing("completion before the check", &text);
    c.diagnostics("diagnostics", &doc);
    let line = at(&text, "print(step1", 0, 0)["line"].as_u64().unwrap() as u32;
    let typed = [
        ("    let fresh = ori\n", 0, 0, 19, "a name while the check waits"),
        ("gin\n    fr", 0, 19, 6, "one no check has seen"),
        ("esh\n    origin.", 1, 6, 11, "members while the check waits"),
    ];
    for (i, (new, down, column, then, label)) in typed.into_iter().enumerate() {
        let place = pos(line + down, column);
        let changes = json!([{ "range": { "start": place, "end": place }, "text": new }]);
        let of = json!({ "uri": doc, "version": i + 2 });
        c.notify("textDocument/didChange", json!({ "textDocument": of, "contentChanges": changes }));
        let end = if new.ends_with('\n') { line } else { line + down + 1 };
        complete(&mut c, label, &doc, pos(end, then));
    }
    c.request(
        "what waits for the check",
        "textDocument/hover",
        json!({ "textDocument": { "uri": doc }, "position": pos(line, 8) }),
    );
    c.finish();
}

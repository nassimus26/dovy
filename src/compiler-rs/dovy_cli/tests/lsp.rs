// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy lsp` driven over standard input and output as an editor drives
//! it: scripted JSON-RPC messages, and the answers checked (chapter 18.5).

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};

mod lsp_writing;
use lsp_writing::{FIXED, FOLDED, IMPORTS, SHAPES, TYPED};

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

struct Client {
    input: std::process::ChildStdin,
    messages: mpsc::Receiver<Value>,
    child: std::process::Child,
    id: i64,
    /// Notifications seen while waiting for responses.
    notes: Vec<Value>,
}

impl Client {
    fn start(dir: &Path) -> Client {
        // `--stdio`, as vscode-languageclient starts servers.
        let mut child = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["lsp", "--stdio"])
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("dovy lsp starts");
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
                        break;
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

    fn write(&mut self, message: Value) {
        let body = serde_json::to_vec(&message).unwrap();
        write!(self.input, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        self.input.write_all(&body).unwrap();
        self.input.flush().unwrap();
    }

    fn next(&mut self) -> Value {
        self.messages.recv_timeout(Duration::from_secs(30)).expect("an answer within 30 seconds")
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let m = self.answer(method, params);
        assert!(m.get("error").is_none(), "{method} failed: {m}");
        m["result"].clone()
    }

    /// The whole response, a refusal too.
    fn answer(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let id = self.id;
        self.write(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let m = self.next();
            if m["id"] == id {
                return m;
            }
            self.notes.push(m);
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.write(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// The next diagnostics published for `uri`.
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

/// The URI an editor gives `path`: `file:///C:/Users/..` on Windows.
fn uri(path: &Path) -> String {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).replace('\\', "/");
    if s.starts_with('/') { format!("file://{s}") } else { format!("file:///{s}") }
}

fn pos(line: u32, character: u32) -> Value {
    json!({ "line": line, "character": character })
}

/// The position of the `nth` occurrence of `needle` in `text`, plus `skip`
/// characters.
fn at(text: &str, needle: &str, nth: usize, skip: u32) -> Value {
    let offset = text.match_indices(needle).nth(nth).expect("the needle is there").0;
    let line = text[..offset].matches('\n').count() as u32;
    let col = text[..offset].rsplit('\n').next().unwrap().chars().map(char::len_utf16).sum::<usize>() as u32;
    pos(line, col + skip)
}

fn project() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"geo\"\nversion = \"0.1.0\"\nedition = \"2027\"\n")
        .unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.dovy"), MAIN).unwrap();
    (dir, root)
}

fn initialize(c: &mut Client, root: &Path) {
    let init = c.request("initialize", json!({ "processId": null, "rootUri": uri(root), "capabilities": {} }));
    assert_eq!(init["capabilities"]["positionEncoding"], "utf-16");
    assert_eq!(init["capabilities"]["hoverProvider"], true);
    c.notify("initialized", json!({}));
}

#[test]
fn language_server_answers_an_editor() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": MAIN } }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new(), "the program checks");
    let td = json!({ "uri": doc });

    // Hover: an item's signature with its documentation, a local's type.
    let h = c.request("textDocument/hover", json!({ "textDocument": td, "position": at(MAIN, "add(p.x", 0, 1) }));
    let shown = h["contents"]["value"].as_str().unwrap();
    assert!(shown.contains("fun add(a: Int, b: Int): Int"), "{shown}");
    let h = c.request("textDocument/hover", json!({ "textDocument": td, "position": at(MAIN, "Point(1", 0, 0) }));
    let shown = h["contents"]["value"].as_str().unwrap();
    assert!(shown.contains("value Point(x: Int, y: Int)") && shown.contains("A point on the plane."), "{shown}");
    let h = c.request("textDocument/hover", json!({ "textDocument": td, "position": at(MAIN, "total)", 0, 2) }));
    assert!(h["contents"]["value"].as_str().unwrap().contains("let total: Int"), "{h}");
    let h = c.request("textDocument/hover", json!({ "textDocument": td, "position": at(MAIN, "p.x", 0, 2) }));
    assert!(h["contents"]["value"].as_str().unwrap().contains("Point.x: Int"), "{h}");

    // Definition: of a function, a local, a field, a variant, a type.
    let d = c.request("textDocument/definition", json!({ "textDocument": td, "position": at(MAIN, "add(p.x", 0, 0) }));
    assert_eq!(d["uri"], doc);
    assert_eq!(d["range"]["start"], at(MAIN, "add(a", 0, 0));
    let d = c.request("textDocument/definition", json!({ "textDocument": td, "position": at(MAIN, "total)", 0, 0) }));
    assert_eq!(d["range"]["start"], at(MAIN, "total =", 0, 0));
    let d = c.request("textDocument/definition", json!({ "textDocument": td, "position": at(MAIN, "p.x", 0, 2) }));
    assert_eq!(d["range"]["start"], at(MAIN, "x: Int", 0, 0));
    let d = c.request("textDocument/definition", json!({ "textDocument": td, "position": at(MAIN, "Square(3", 0, 0) }));
    assert_eq!(d["range"]["start"], at(MAIN, "Square(Int", 0, 0));
    let d = c.request("textDocument/definition", json!({ "textDocument": td, "position": at(MAIN, "s: Shape", 0, 3) }));
    assert_eq!(d["range"]["start"], at(MAIN, "Shape {", 0, 0));
    // A parameter and a pattern's binding.
    let d = c.request("textDocument/definition", json!({ "textDocument": td, "position": at(MAIN, "a + b", 0, 0) }));
    assert_eq!(d["range"]["start"], at(MAIN, "a: Int", 0, 0));
    let d = c.request("textDocument/definition", json!({ "textDocument": td, "position": at(MAIN, "r * r", 0, 0) }));
    assert_eq!(d["range"]["start"], at(MAIN, "r)", 0, 0));

    // References, with and without the declaration.
    let r = c.request(
        "textDocument/references",
        json!({ "textDocument": td, "position": at(MAIN, "add(a", 0, 0), "context": { "includeDeclaration": true } }),
    );
    assert_eq!(r.as_array().unwrap().len(), 2, "{r}");
    let r = c.request(
        "textDocument/references",
        json!({ "textDocument": td, "position": at(MAIN, "Point(x", 0, 0), "context": { "includeDeclaration": false } }),
    );
    assert_eq!(r.as_array().unwrap().len(), 1, "{r}");

    // Rename a local: its binding and its uses.
    let e = c.request(
        "textDocument/rename",
        json!({ "textDocument": td, "position": at(MAIN, "c = a", 0, 0), "newName": "sum" }),
    );
    let edits = e["changes"][&doc].as_array().unwrap();
    assert_eq!(edits.len(), 2, "{e}");
    assert!(edits.iter().all(|x| x["newText"] == "sum"));

    // Document symbols: the types with their members, the functions.
    let s = c.request("textDocument/documentSymbol", json!({ "textDocument": td }));
    let names: Vec<&str> = s.as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Point", "Shape", "add", "area", "main"]);
    let point: Vec<&str> = s[0]["children"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(point, ["x", "y", "sum"]);

    // Signature help inside a call's arguments.
    let sig =
        c.request("textDocument/signatureHelp", json!({ "textDocument": td, "position": at(MAIN, "p.sum())", 0, 0) }));
    assert_eq!(sig["signatures"][0]["label"], "fun add(a: Int, b: Int): Int");
    assert_eq!(sig["activeParameter"], 1);

    // Inlay hints: inferred types of bindings, names of positional arguments.
    let hints = c.request(
        "textDocument/inlayHint",
        json!({ "textDocument": td, "range": { "start": pos(0, 0), "end": pos(40, 0) } }),
    );
    let labels: Vec<(Value, &str)> =
        hints.as_array().unwrap().iter().map(|h| (h["position"].clone(), h["label"].as_str().unwrap())).collect();
    assert!(labels.contains(&(at(MAIN, " = add(p.x", 0, 0), ": Int")), "{labels:?}");
    assert!(labels.contains(&(at(MAIN, "p.sum())", 0, 0), "b:")), "{labels:?}");
    assert!(labels.contains(&(at(MAIN, "p.x, p.sum", 0, 0), "a:")), "{labels:?}");

    // Implementations of a trait and of its member.
    let named =
        "trait Named {\n    fun name(): String\n}\n\nvalue Dog(n: String) : Named {\n    fun name(): String { n }\n}\n";
    let with_trait = format!("{MAIN}\n{named}");
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 2 }, "contentChanges": [{ "text": with_trait }] }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new());
    let i = c.request(
        "textDocument/implementation",
        json!({ "textDocument": td, "position": at(&with_trait, "Named {", 0, 0) }),
    );
    assert_eq!(i[0]["range"]["start"], at(&with_trait, "Dog(", 0, 0), "{i}");
    let i = c.request(
        "textDocument/implementation",
        json!({ "textDocument": td, "position": at(&with_trait, "name(): String\n}", 0, 0) }),
    );
    assert_eq!(i[0]["range"]["start"], at(&with_trait, "name(): String { n", 0, 0), "{i}");

    // Semantic tokens cover the program.
    let tokens = c.request("textDocument/semanticTokens/full", json!({ "textDocument": td }));
    assert!(tokens["data"].as_array().unwrap().len() > 50 * 5 / 5);

    // An edit that breaks the program, then completion in it.
    let broken = MAIN.replace("    print(total)\n", "    print(total)\n    let q: String = p.\n");
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 3 }, "contentChanges": [{ "text": broken }] }),
    );
    let diags = c.diagnostics(&doc);
    assert!(!diags.is_empty(), "the edit is reported");
    let line = broken[..broken.find("p.\n").unwrap()].matches('\n').count() as u32;
    let items = c.request("textDocument/completion", json!({ "textDocument": td, "position": pos(line, 22) }));
    let labels: Vec<&str> = items["items"].as_array().unwrap().iter().map(|x| x["label"].as_str().unwrap()).collect();
    for want in ["x", "y", "sum"] {
        assert!(labels.contains(&want), "{want} in {labels:?}");
    }
    // Names in scope.
    let items = c.request("textDocument/completion", json!({ "textDocument": td, "position": pos(line, 4) }));
    let labels: Vec<&str> = items["items"].as_array().unwrap().iter().map(|x| x["label"].as_str().unwrap()).collect();
    for want in ["p", "total", "add", "Point", "Shape"] {
        assert!(labels.contains(&want), "{want} in {labels:?}");
    }

    // An incremental edit puts it back: the diagnostics clear.
    let start = pos(line, 0);
    let end = pos(line + 1, 0);
    c.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": doc, "version": 4 },
            "contentChanges": [{ "range": { "start": start, "end": end }, "text": "" }],
        }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new());

    // Formatting through `dovy fmt`'s formatter.
    let messy = MAIN.replace("    let c = a + b\n", "    let c   =   a+b\n");
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 5 }, "contentChanges": [{ "text": messy }] }),
    );
    let f = c.request(
        "textDocument/formatting",
        json!({ "textDocument": td, "options": { "tabSize": 4, "insertSpaces": true } }),
    );
    assert_eq!(f[0]["newText"], MAIN);

    // Of a selection, its lines only.
    let text = "fun  f( ) {\n    let  a=1\n\n\n    let  b=[a,\n2,]\n}\n";
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 6 }, "contentChanges": [{ "text": text }] }),
    );
    let mut lines = |first: (i64, i64), last: (i64, i64)| {
        let at = |p: (i64, i64)| json!({ "line": p.0, "character": p.1 });
        let range = json!({ "start": at(first), "end": at(last) });
        let options = json!({ "tabSize": 4, "insertSpaces": true });
        let f = c.request("textDocument/rangeFormatting", json!({ "textDocument": td, "range": range, "options": options }));
        f.as_array().unwrap().iter().map(|e| (e["range"].clone(), e["newText"].as_str().unwrap().to_string())).collect::<Vec<_>>()
    };
    let whole = |a: i64, b: i64| json!({ "start": { "line": a, "character": 0 }, "end": { "line": b, "character": 0 } });
    assert_eq!(lines((1, 8), (2, 0)), [(whole(1, 2), "    let a = 1\n".to_string())]);
    assert_eq!(lines((0, 0), (0, 3)), [(whole(0, 1), "fun f() {\n".to_string())]);
    let list = lines((3, 0), (5, 1));
    assert_eq!(list[0].0, whole(4, 6));
    assert!(list[0].1.starts_with("    let b = ["), "{list:?}");
    assert_eq!(lines((2, 0), (3, 0)), []);
    assert_eq!(lines((6, 0), (6, 1)), []);

    assert_eq!(c.request("shutdown", Value::Null), Value::Null);
    c.notify("exit", Value::Null);
    let status = c.child.wait().unwrap();
    assert!(status.success());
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

/// A variable and a signature show the named facts of their values (13.6).
#[test]
fn hovering_shows_named_facts() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, GIVEN).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": GIVEN } }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new(), "the program checks");
    for (needle, shown) in [
        ("paid]", "let paid: Order[Paid]"),
        ("plain.id", "let plain: Order\n"),
        ("pay(Order", "fun pay(o: Order): Order[Paid]"),
        ("ship([", "fun ship(orders: List<Order[Paid]>, at: Int): Int"),
        ("orders[at]", "orders: List<Order[Paid]>"),
    ] {
        let h = c.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": doc }, "position": at(GIVEN, needle, 0, 0) }),
        );
        let text = h["contents"]["value"].as_str().unwrap_or_default();
        assert!(text.contains(shown), "{needle}: {h}");
    }
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

/// A constant is a function to the checker, and a variable that never
/// changes to an editor: where it is declared, and where it is read.
#[test]
fn a_constant_has_the_colour_of_one() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    let text = "const LIMIT: Int = 3\n\nfun main() {\n    print(LIMIT)\n}\n";
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": text } }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new(), "the program checks");
    let tokens = c.request("textDocument/semanticTokens/full", json!({ "textDocument": { "uri": doc } }));
    let data: Vec<u64> = tokens["data"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap()).collect();
    // Of each token: its length, its type (8 is a variable) and its
    // modifiers (1 declares, 2 is read only).
    let limits: Vec<&[u64]> = data.chunks(5).map(|t| &t[2..]).filter(|t| t[0] == 5 && t[1] == 8).collect();
    assert_eq!(limits, [&[5, 8, 3][..], &[5, 8, 2][..]], "{data:?}");
}

#[test]
fn errors_point_at_their_utf16_columns() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    let text = "fun main() {\n    let n: Int = \"é𝄞\".count\n    print(n)\n}\n";
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": text } }),
    );
    let diags = c.diagnostics(&doc);
    assert_eq!(diags.len(), 1, "{diags:?}");
    // `count` comes after a surrogate pair: its column counts it as two
    // UTF-16 units, as editors do, not as one character or four bytes.
    let expect = at(text, "count", 0, 0);
    assert_eq!(expect, pos(1, 23));
    assert_eq!(diags[0]["range"]["start"], expect, "{diags:?}");
    assert_eq!(diags[0]["severity"], 1);
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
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
fn the_ambient_values_a_function_needs_show_after_its_header() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, AMBIENT).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": AMBIENT } }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new(), "the program checks");
    let hints = c.request(
        "textDocument/inlayHint",
        json!({ "textDocument": { "uri": doc }, "range": { "start": pos(0, 0), "end": pos(60, 0) } }),
    );
    let needs: Vec<(Value, &str)> = hints
        .as_array()
        .unwrap()
        .iter()
        .map(|h| (h["position"].clone(), h["label"].as_str().unwrap()))
        .filter(|h| h.1.starts_with(" needs"))
        .collect();
    assert_eq!(
        needs,
        [
            (at(AMBIENT, "() {\n    print(ambient", 0, 2), " needs ambient<Session>"),
            (at(AMBIENT, " {\n    print(title)", 0, 0), " needs ambient<Session>"),
        ],
        "{hints}"
    );
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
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
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, WRITING).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": WRITING } }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new(), "the program checks");
    let mut ask = |what: &str, needle: &str| {
        c.request(what, json!({ "textDocument": { "uri": doc }, "position": at(WRITING, needle, 0, 1) }))
    };
    let mut hover =
        |needle: &str| ask("textDocument/hover", needle)["contents"]["value"].as_str().unwrap_or_default().to_string();
    // Each annotation shows its own code, and not its neighbour's.
    let table = hover("Table\nclass User");
    assert!(table.starts_with("Generated for `User`") && table.contains("fun rowOfUser(x: User)"), "{table}");
    assert!(!table.contains("__eq") && table.contains("annotation Table on Type"), "{table}");
    let data = hover("Data\n@Table");
    assert!(data.contains("fun __eq(other: User)") && !data.contains("rowOfUser"), "{data}");
    // A composed one, that of its parts: a nested type and a static method.
    let stored = hover("Stored\nvalue");
    for part in ["fun rowOfNote(x: Note)", "extend Note {", "class Steps", "static fun steps(): Steps"] {
        assert!(stored.contains(part), "{part}: {stored}");
    }
    // One that writes nothing shows its declaration alone.
    assert_eq!(hover("Marked\n@Data"), "```dovy\nannotation Marked on Type\n```");
    // The request gives everything written for the type.
    let all = ask("dovy/generatedCode", "User(pub");
    let code = all["code"].as_str().unwrap();
    assert!(code.contains("__eq") && code.contains("rowOfUser"), "{all}");
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

#[test]
fn an_annotation_is_followed_to_its_own_declaration() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::create_dir(root.join("src/marks")).unwrap();
    std::fs::write(root.join("src/marks/marks.dovy"), MARKS).unwrap();
    std::fs::write(root.join("src/main_test.dovy"), SHADOWING_TEST).unwrap();
    std::fs::write(&main, SHADOWING).unwrap();
    let doc = uri(&main);
    let marks = uri(&root.join("src/marks/marks.dovy"));
    let test = uri(&root.join("src/main_test.dovy"));
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": SHADOWING } }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new(), "the program checks");
    let mut hover = |needle: &str| {
        let h = c.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": doc }, "position": at(SHADOWING, needle, 0, 1) }),
        );
        h["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    // The program's own, not the standard one of the same name.
    let own = "```dovy\nannotation Cold(level: Int = 1) on Function\n```\n\nCounts the calls, up to `level`.\n\nIn place of the standard `@Cold`.";
    assert_eq!(hover("Cold(2)"), own);
    assert_eq!(hover("Cold, Chilly"), own, "in the import");
    assert_eq!(hover("Chilly\nfun"), "```dovy\nannotation Chilly = [Cold(3)]\n```");
    assert!(hover("Inline").starts_with("```dovy\nannotation Inline"));
    let place = json!({ "textDocument": { "uri": doc }, "position": at(SHADOWING, "Cold(2)", 0, 1) });
    let found = c.request("textDocument/definition", place.clone());
    assert_eq!(found["uri"], marks, "{found}");
    assert_eq!(found["range"]["start"], at(MARKS, "Cold(level", 0, 0), "{found}");
    // Renamed where it is declared, listed, imported, used and turned off.
    let mut rename = place;
    rename["newName"] = json!("Frozen");
    let edits = c.request("textDocument/rename", rename);
    let count = |uri: &str| edits["changes"][uri].as_array().map_or(0, Vec::len);
    assert_eq!((count(&marks), count(&doc), count(&test)), (2, 2, 2), "{edits}");
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

#[test]
fn a_function_shows_the_annotations_that_wrap_it() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, WRAPPED).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": WRAPPED } }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new(), "the program checks");
    let hover = c.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": doc }, "position": at(WRAPPED, "hello()", 0, 1) }),
    );
    let shown = hover["contents"]["value"].as_str().unwrap_or_default();
    let list = shown.split("Wrapped by, outermost first:").nth(1).unwrap_or_else(|| panic!("{hover}"));
    let quiet = list.find("@Quiet").unwrap_or_else(|| panic!("{hover}"));
    assert!(list.find("@Loud(2)").is_some_and(|loud| quiet < loud), "the type's is outermost: {hover}");
    // Only a wrapper not written on the function itself is a hint.
    let hints = c.request(
        "textDocument/inlayHint",
        json!({ "textDocument": { "uri": doc }, "range": { "start": pos(0, 0), "end": pos(60, 0) } }),
    );
    let wrapped: Vec<&Value> = hints
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["label"].as_str().is_some_and(|l| l.contains("wrapped by")))
        .collect();
    assert_eq!(wrapped.len(), 1, "{hints}");
    assert_eq!(wrapped[0]["position"], at(WRAPPED, "pub fun hello", 0, 0), "{hints}");
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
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

/// What the facts of chapter 32 say of a variable shows on hover, where it
/// is read, and moves with the code.
const KNOWN_NUMBERS: &str = r#"type Port = Int where it in 1..65535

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

#[test]
fn hover_shows_what_is_known_of_a_number() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, KNOWN_NUMBERS).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    let open = json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": KNOWN_NUMBERS } });
    c.notify("textDocument/didOpen", open);
    let hover = |c: &mut Client, at: Value| -> String {
        let r = c.request("textDocument/hover", json!({ "textDocument": { "uri": doc }, "position": at }));
        r["contents"]["value"].as_str().unwrap_or("").to_string()
    };
    let at_n = at(KNOWN_NUMBERS, "listen(n)", 0, 7);
    assert_eq!(
        hover(&mut c, at_n.clone()),
        "```dovy\nlet n: Int\n```\n\nKnown here: `1 <= n` (line 11), `n <= 65535` (line 11)\n\n\
         Proved by it, so not checked when the program runs: a `Port`, which meets `it in 1..65535`."
    );
    // Where it is given its value, nothing is said.
    let given = hover(&mut c, at(KNOWN_NUMBERS, "let n", 0, 4));
    assert_eq!(given, "```dovy\nlet n: Int\n```");
    let moved = KNOWN_NUMBERS.replace("fun main", "// A line more.\nfun main");
    let change = json!({ "textDocument": { "uri": doc, "version": 2 }, "contentChanges": [{ "text": moved }] });
    c.notify("textDocument/didChange", change);
    let n = hover(&mut c, at(&moved, "listen(n)", 0, 7));
    assert!(n.contains("Known here: `1 <= n` (line 12), `n <= 65535` (line 12)\n\nProved by it"), "{n}");
}

/// The actions offered at a position, by title, with their edits.
fn actions(c: &mut Client, doc: &str, start: Value, end: Value) -> Vec<(String, Vec<(Value, String)>)> {
    let r = c.request(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": doc }, "range": { "start": start, "end": end }, "context": { "diagnostics": [] } }),
    );
    r.as_array()
        .unwrap()
        .iter()
        .map(|a| {
            let edits = a["edit"]["changes"][doc]
                .as_array()
                .map(|e| e.iter().map(|x| (x["range"].clone(), x["newText"].as_str().unwrap().to_string())).collect())
                .unwrap_or_default();
            (a["title"].as_str().unwrap().to_string(), edits)
        })
        .collect()
}

fn find<'a>(list: &'a [(String, Vec<(Value, String)>)], title: &str) -> &'a Vec<(Value, String)> {
    &list.iter().find(|(t, _)| t == title).unwrap_or_else(|| panic!("`{title}` among {list:?}")).1
}

#[test]
fn lints_and_code_actions() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": FIXABLE } }),
    );
    let diags = c.diagnostics(&doc);
    let messages: Vec<&str> = diags.iter().map(|d| d["message"].as_str().unwrap()).collect();
    let has = |part: &str| messages.iter().any(|m| m.contains(part));
    assert!(has("cannot find `pritn`"), "{messages:?}");
    assert!(has("does not handle every case"), "{messages:?}");
    assert!(has("`BigInt` is imported but never used"), "{messages:?}");
    assert!(has("`unused` is never used"), "{messages:?}");
    assert!(has("`Box` could be a `value`"), "{messages:?}");
    assert!(has("`size` is private to `Box`"), "{messages:?}");
    let unused = diags.iter().find(|d| d["code"] == "unused-binding").unwrap();
    assert_eq!(unused["tags"], json!([1]));

    let a = actions(&mut c, &doc, at(FIXABLE, "pritn", 0, 1), at(FIXABLE, "pritn", 0, 1));
    assert_eq!(find(&a, "Change to `print`")[0].1, "print");
    let a = actions(&mut c, &doc, at(FIXABLE, "c {", 0, 0), at(FIXABLE, "c {", 0, 0));
    assert_eq!(
        find(&a, "Add the missing arms")[0].1,
        "        Color.Green -> fail(\"not handled yet\")\n        Color.Blue -> fail(\"not handled yet\")\n"
    );
    let a = actions(&mut c, &doc, at(FIXABLE, "BigInt", 0, 0), at(FIXABLE, "BigInt", 0, 0));
    let remove = find(&a, "Remove the import");
    assert_eq!(remove[0].0["start"], pos(0, 0));
    assert_eq!(remove[0].0["end"], pos(1, 0));
    let a = actions(&mut c, &doc, at(FIXABLE, "unused", 0, 0), at(FIXABLE, "unused", 0, 0));
    assert_eq!(find(&a, "Rename to `_unused`")[0].1, "_unused");
    let a = actions(&mut c, &doc, at(FIXABLE, "Box(size", 0, 0), at(FIXABLE, "Box(size", 0, 0));
    assert_eq!(
        find(&a, "Make it a `value`")[0],
        (json!({ "start": pos(8, 0), "end": pos(8, 5) }), "value".to_string())
    );

    let a = actions(&mut c, &doc, at(FIXABLE, "size + 1", 0, 0), at(FIXABLE, "size + 1", 0, 0));
    assert_eq!(find(&a, "Make it `pub`")[0], (json!({ "start": pos(8, 10), "end": pos(8, 10) }), "pub ".to_string()));

    // Refactorings: write the inferred type, extract, inline.
    let a = actions(&mut c, &doc, at(FIXABLE, "b = Box", 0, 0), at(FIXABLE, "b = Box", 0, 0));
    assert_eq!(find(&a, "Write the type `Box`")[0].1, ": Box");
    let inline = find(&a, "Inline `b`");
    assert_eq!(inline.len(), 2, "{inline:?}");
    assert_eq!(inline[0].1, "Box(2)");
    let a = actions(&mut c, &doc, at(FIXABLE, "b.size + 1", 0, 0), at(FIXABLE, "b.size + 1", 0, 10));
    let extract = find(&a, "Extract into a variable");
    assert_eq!(extract[0].1, "    let extracted = b.size + 1\n");
    assert_eq!(extract[1].1, "extracted");
    let function = find(&a, "Extract into a function");
    assert_eq!(function[0].1, "extracted(b)");
    assert_eq!(function[1].1, "\n\nfun extracted(b: Box): Int {\n    b.size + 1\n}");
    let a = actions(&mut c, &doc, at(FIXABLE, "let unused", 0, 0), at(FIXABLE, "= 3", 0, 3));
    let function = find(&a, "Extract into a function");
    assert_eq!(function[0].1, "extracted()");
    assert_eq!(function[1].1, "\n\nfun extracted() {\n    let unused = 3\n}");

    // `@Suppress` silences a lint.
    let quiet = FIXABLE.replace("class Box", "@Suppress(\"class-could-be-value\")\nclass Box");
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 2 }, "contentChanges": [{ "text": quiet }] }),
    );
    let diags = c.diagnostics(&doc);
    assert!(!diags.iter().any(|d| d["code"] == "class-could-be-value"), "{diags:?}");

    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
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

fn labels(c: &mut Client, doc: &str, at: Value) -> Vec<String> {
    let r = c.request("textDocument/completion", json!({ "textDocument": { "uri": doc }, "position": at }));
    r["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().to_string()).collect()
}

#[test]
fn completion_fits_the_place() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": COMPLETING } }),
    );
    c.diagnostics(&doc);
    let has = |l: &[String], want: &[&str]| {
        for w in want {
            assert!(l.iter().any(|x| x == w), "{w} in {l:?}");
        }
    };
    // Packages, then a package's declarations.
    let l = labels(&mut c, &doc, pos(0, 7));
    has(&l, &["dovy.math", "dovy.time", "dovy.fs", "dovy.format.json", "dovy.caching"]);
    assert!(!l.iter().any(|x| x == "math" || x == "dovy.cache"), "{l:?}");
    let l = labels(&mut c, &doc, pos(0, 13));
    has(&l, &["BigInt", "Decimal"]);
    // The arms a `match` is missing.
    let l = labels(&mut c, &doc, pos(11, 8));
    has(&l, &["Color.Green", "Color.Blue", "else"]);
    assert!(!l.iter().any(|x| x == "Color.Red"), "{l:?}");
    // Named arguments not given yet.
    let l = labels(&mut c, &doc, at(COMPLETING, ", ))", 0, 2));
    has(&l, &["times =", "loud ="]);
    assert!(!l.iter().any(|x| x == "c ="), "{l:?}");
    // A type's variants after its name.
    let l = labels(&mut c, &doc, at(COMPLETING, "Color.)", 0, 6));
    has(&l, &["Red", "Green", "Blue"]);
    // Annotations, and their arguments.
    let l = labels(&mut c, &doc, pos(15, 1));
    has(&l, &["Deprecated", "Suppress", "Data"]);
    let l = labels(&mut c, &doc, pos(15, 12));
    has(&l, &["message ="]);

    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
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
fn with_packages(own: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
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
        let mut c = Client::start(&root);
        initialize(&mut c, &root);
        c.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": ROOTED } }),
        );
        c.diagnostics(&doc);
        let l = labels(&mut c, &doc, pos(0, 7));
        let count = |n: &str| l.iter().filter(|x| *x == n).count();
        assert_eq!((count(own), count("foo"), count("dovy.foo"), count(&format!("dovy.{own}"))), (1, 1, 0, 0), "{l:?}");
        if own == "dovy" {
            // A project's own `dovy` comes first: there is no root.
            assert_eq!(
                (count("json"), count("kv"), count("dovy.kv"), count("dovy.format.json")),
                (1, 1, 0, 0),
                "{l:?}"
            );
            continue;
        }
        assert_eq!((count("dovy.format.json"), count("json"), count("dovy.kv"), count("kv")), (1, 0, 1, 0), "{l:?}");
        // After `dovy.`, the packages and the groups, each once.
        let l = labels(&mut c, &doc, pos(1, 12));
        let count = |n: &str| l.iter().filter(|x| *x == n).count();
        assert_eq!(
            (count("format"), count("math"), count("kv"), count("foo"), count("orders")),
            (1, 1, 1, 0, 0),
            "{l:?}"
        );
        // After a group, its packages; after a package, its declarations, by
        // either name.
        let l = labels(&mut c, &doc, pos(2, 19));
        assert!(l.iter().any(|x| x == "json") && l.iter().any(|x| x == "yaml"), "{l:?}");
        assert!(labels(&mut c, &doc, pos(3, 15)).iter().any(|x| x == "kvAnswer"));
        assert!(labels(&mut c, &doc, pos(4, 12)).iter().any(|x| x == "encode"));
        assert!(labels(&mut c, &doc, pos(0, 13)).iter().any(|x| x == "PI"));
        assert!(labels(&mut c, &doc, pos(1, 18)).iter().any(|x| x == "PI"));
    }
}

#[test]
fn completion_in_a_condition() {
    let (_dir, root) = project();
    let doc = uri(&root.join("src/main.dovy"));
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": CONDITIONS } }),
    );
    c.diagnostics(&doc);
    let mut offered = |needle: &str, skip: u32| labels(&mut c, &doc, at(CONDITIONS, needle, 0, skip));
    let fields = ["low", "high"].map(String::from);
    let l = offered("where it.", 9);
    assert!(fields.iter().all(|f| l.contains(f)), "{l:?}");
    let l = offered("result. {", 7);
    assert!(fields.iter().all(|f| l.contains(f)), "{l:?}");
    let has = |l: &[String], name: &str| l.iter().any(|x| x == name);
    let l = offered("ensures res", 11);
    assert!(has(&l, "result") && has(&l, "s") && !has(&l, "it"), "{l:?}");
    let l = offered("where it in", 6);
    assert!(has(&l, "it") && !has(&l, "result"), "{l:?}");
    let l = offered("requires s.low", 9);
    assert!(has(&l, "s") && !has(&l, "result"), "{l:?}");
    // A type with a condition is offered as the others are.
    let l = offered("is Po", 5);
    assert!(has(&l, "Port") && has(&l, "Span") && !has(&l, "result"), "{l:?}");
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
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": HIERARCHY } }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new());
    let td = json!({ "uri": doc });

    let items = c.request(
        "textDocument/prepareCallHierarchy",
        json!({ "textDocument": td, "position": at(HIERARCHY, "twice(x", 0, 0) }),
    );
    let twice = items[0].clone();
    assert_eq!(twice["name"], "twice");
    let incoming = c.request("callHierarchy/incomingCalls", json!({ "item": twice }));
    assert_eq!(incoming[0]["from"]["name"], "main", "{incoming}");
    let outgoing = c.request("callHierarchy/outgoingCalls", json!({ "item": twice }));
    assert_eq!(outgoing.as_array().unwrap().len(), 1, "{outgoing}");
    assert_eq!(outgoing[0]["to"]["name"], "helper");
    assert_eq!(outgoing[0]["fromRanges"].as_array().unwrap().len(), 2);

    let items = c.request(
        "textDocument/prepareTypeHierarchy",
        json!({ "textDocument": td, "position": at(HIERARCHY, "Base(pub", 0, 0) }),
    );
    let base = items[0].clone();
    let subs = c.request("typeHierarchy/subtypes", json!({ "item": base }));
    assert_eq!(subs[0]["name"], "Derived", "{subs}");
    let derived = subs[0].clone();
    let supers = c.request("typeHierarchy/supertypes", json!({ "item": derived }));
    assert!(supers.as_array().unwrap().iter().any(|t| t["name"] == "Base"), "{supers}");
    let items = c.request(
        "textDocument/prepareTypeHierarchy",
        json!({ "textDocument": td, "position": at(HIERARCHY, "Shape {", 0, 0) }),
    );
    let subs = c.request("typeHierarchy/subtypes", json!({ "item": items[0] }));
    assert_eq!(subs[0]["name"], "Sq", "{subs}");

    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

#[test]
fn test_files_and_files_that_come_later() {
    let (_dir, root) = project();
    std::fs::create_dir(root.join("tests")).unwrap();
    let test_text = "test \"adds\" {\n    assert add(1, 2) == 3\n}\n";
    std::fs::write(root.join("tests/geo_test.dovy"), test_text).unwrap();
    let test_doc = uri(&root.join("tests/geo_test.dovy"));
    let main_doc = uri(&root.join("src/main.dovy"));
    let mut c = Client::start(&root);
    let init = c.request(
        "initialize",
        json!({
            "processId": null,
            "rootUri": uri(&root),
            "capabilities": { "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } } },
        }),
    );
    assert!(init["capabilities"].is_object());
    c.notify("initialized", json!({}));
    let register = c.next();
    assert_eq!(register["method"], "client/registerCapability", "{register}");
    c.write(json!({ "jsonrpc": "2.0", "id": register["id"], "result": null }));

    // A file under `tests/` is checked with the project, test blocks and all.
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": test_doc, "languageId": "dovy", "version": 1, "text": test_text } }),
    );
    assert_eq!(c.diagnostics(&test_doc), Vec::<Value>::new());
    let broken = test_text.replace("add(1, 2)", "add(1, \"two\")");
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": test_doc, "version": 2 }, "contentChanges": [{ "text": broken }] }),
    );
    let diags = c.diagnostics(&test_doc);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["range"]["start"], at(&broken, "\"two\"", 0, 0));
    let d = c.request(
        "textDocument/definition",
        json!({ "textDocument": { "uri": test_doc }, "position": at(&broken, "add(", 0, 0) }),
    );
    assert_eq!(d["uri"], main_doc);

    // A file created on disk joins the project.
    std::fs::write(root.join("src/extra.dovy"), "internal fun triple(x: Int): Int {\n    x * 3\n}\n").unwrap();
    c.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri(&root.join("src/extra.dovy")), "type": 1 }] }),
    );
    let using = MAIN.replace("print(total)", "print(triple(total))");
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": main_doc, "languageId": "dovy", "version": 1, "text": using } }),
    );
    assert_eq!(c.diagnostics(&main_doc), Vec::<Value>::new());

    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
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
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": DEEPER } }),
    );
    let diags = c.diagnostics(&doc);
    let codes: Vec<(&str, &str)> =
        diags.iter().map(|d| (d["code"].as_str().unwrap_or(""), d["message"].as_str().unwrap())).collect();
    let has = |code: &str| codes.iter().any(|c| c.0 == code);
    assert!(has("large-copy-in-loop"), "{codes:?}");
    assert!(has("open-class-could-be-trait"), "{codes:?}");
    assert!(has("possible-cycle"), "{codes:?}");
    assert_eq!(codes.iter().filter(|c| c.0.is_empty()).count(), 0, "{codes:?}");

    let a = actions(&mut c, &doc, at(DEEPER, "parent", 0, 0), at(DEEPER, "parent", 0, 0));
    assert_eq!(find(&a, "Make it `weak`")[0].1, "weak ");

    // Inline a call: each parameter becomes its argument.
    let a = actions(&mut c, &doc, at(DEEPER, "area(2", 0, 0), at(DEEPER, "area(2", 0, 0));
    assert_eq!(find(&a, "Inline the call of `area`")[0].1, "(2 * (3 + 1))");

    // Change the signature: move a parameter, remove an unused one.
    let a = actions(&mut c, &doc, at(DEEPER, "width", 0, 0), at(DEEPER, "width", 0, 0));
    let moved = find(&a, "Move the parameter `width` right");
    let texts: Vec<&str> = moved.iter().map(|e| e.1.as_str()).collect();
    assert_eq!(texts, ["height: Int", "width: Int", "3 + 1", "2", "5", "4"]);
    assert!(!a.iter().any(|x| x.0.contains("`width` left")));
    let a = actions(&mut c, &doc, at(DEEPER, "unit", 0, 0), at(DEEPER, "unit", 0, 0));
    let removed = find(&a, "Remove the unused parameter `unit`");
    assert_eq!(removed.len(), 3);
    assert_eq!(removed[0].0, json!({ "start": at(DEEPER, ", unit", 0, 0), "end": at(DEEPER, "): Int = width", 0, 0) }));
    assert_eq!(removed[1].0, json!({ "start": at(DEEPER, ", 0))", 0, 0), "end": at(DEEPER, ", 0))", 0, 3) }));

    // What `@Data` produced, on hover and on request.
    let hover = c
        .request("textDocument/hover", json!({ "textDocument": { "uri": doc }, "position": at(DEEPER, "Data", 0, 0) }));
    let text = hover["contents"]["value"].as_str().unwrap();
    assert!(text.starts_with("Generated for `User`"), "{text}");
    assert!(text.contains("fun show(): String"), "{text}");
    assert!(text.contains("fun hash(): Int"), "{text}");
    let generated = c
        .request("dovy/generatedCode", json!({ "textDocument": { "uri": doc }, "position": at(DEEPER, "User", 0, 0) }));
    assert_eq!(generated["type"], "User");
    assert!(generated["code"].as_str().unwrap().contains("fun __eq(other: User): Bool"), "{generated}");

    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

/// Two files of one package: the lints about a class's kind look at the
/// whole program, so a use in another file keeps a class a class.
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
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, KINDS_MAIN).unwrap();
    std::fs::write(root.join("src/other.dovy"), KINDS_OTHER).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": KINDS_MAIN } }),
    );
    let diags = c.diagnostics(&doc);
    let messages: Vec<&str> = diags.iter().map(|d| d["message"].as_str().unwrap()).collect();
    let has = |part: &str| messages.iter().any(|m| m.contains(part));
    assert!(!messages.iter().any(|m| m.contains("cannot") || m.contains("expected")), "{messages:?}");
    // `Leaf` has no identity anywhere; `Node` is compared with `===` in the other file.
    assert!(has("`Leaf` could be a `value`"), "{messages:?}");
    assert!(!has("`Node` could be a `value`"), "{messages:?}");
    // `Marker` is only extended; the other file constructs a `Shape` itself.
    let trait_like: Vec<&str> = diags
        .iter()
        .filter(|d| d["code"] == "open-class-could-be-trait")
        .map(|d| d["message"].as_str().unwrap())
        .collect();
    assert_eq!(trait_like.len(), 1, "{trait_like:?}");
    assert!(trait_like[0].contains("`Marker`"), "{trait_like:?}");

    // Once the other file no longer compares nodes, `Node` could be a value.
    let other = root.join("src/other.dovy");
    std::fs::write(&other, KINDS_OTHER.replace("a === b", "a.id == b.id")).unwrap();
    c.notify("workspace/didChangeWatchedFiles", json!({ "changes": [{ "uri": uri(&other), "type": 2 }] }));
    let diags = c.diagnostics(&doc);
    let messages: Vec<&str> = diags.iter().map(|d| d["message"].as_str().unwrap()).collect();
    assert!(messages.iter().any(|m| m.contains("`Node` could be a `value`")), "{messages:?}");

    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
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

/// Without the test that is known on line 9, `digit(y)` surely fails and the
/// program is refused, so that test stays.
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

/// A clean-up leaves a program that compiles.
#[test]
fn a_test_that_hides_an_error_is_kept() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, KEPT_TEST).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": KEPT_TEST } }),
    );
    let diags = c.diagnostics(&doc);
    assert_eq!(diags.iter().filter(|d| d["code"] == "known-condition").count(), 3, "{diags:?}");
    let titles = |c: &mut Client, line: u32| -> Vec<String> {
        actions(c, &doc, pos(line, 12), pos(line, 12)).iter().map(|a| a.0.clone()).collect()
    };
    let has = |all: &[String], title: &str| all.iter().any(|t| t == title);
    assert!(has(&titles(&mut c, 7), "Remove this test"));
    assert!(!has(&titles(&mut c, 8), "Remove this test"));
    let of_file = json!({
        "textDocument": { "uri": doc },
        "range": { "start": pos(0, 0), "end": pos(0, 0) },
        "context": { "diagnostics": [], "only": ["source.fixAll"] },
    });
    let whole = c.request("textDocument/codeAction", of_file);
    let edits = whole[0]["edit"]["changes"][doc.as_str()].to_string();
    assert!(edits.contains("if n > 2 { y = 20 }") && !edits.contains("n > 1") && !edits.contains("n > 3"), "{edits}");
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

/// A test whose answer is known is a warning, and moves with the code; one
/// that a `let` with its value written there decides is information.
#[test]
fn a_test_whose_answer_is_known_is_shown() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, KNOWN_TESTS).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": KNOWN_TESTS } }),
    );
    let known = |diags: &[Value]| -> Vec<(u64, u64, u64)> {
        let known = diags.iter().filter(|d| d["code"] == "known-condition");
        let place = |d: &Value| (d["range"]["start"]["line"].as_u64(), d["range"]["start"]["character"].as_u64());
        let mut all: Vec<_> =
            known.map(|d| (place(d).0.unwrap(), place(d).1.unwrap(), d["severity"].as_u64().unwrap())).collect();
        all.sort_unstable();
        all
    };
    let diags = c.diagnostics(&doc);
    assert_eq!(known(&diags), [(4, 7, 3), (5, 7, 2), (7, 11, 2)], "{diags:?}");
    let port = diags.iter().find(|d| d["range"]["start"]["line"] == 5).unwrap();
    let message = port["message"].as_str().unwrap();
    assert!(message.contains("this test is always true: `1 <= port` is known from line 3"), "{message}");

    // Each has its fix, and one more removes those of the file.
    let list = actions(&mut c, &doc, pos(5, 8), pos(5, 8));
    assert_eq!(find(&list, "Remove this test")[0].1, "    print(\"open\")");
    let every = find(&list, "Remove every useless test of this file");
    let cleaned = "    print(\"open\")\n    if name != null {\n        print(name)";
    assert_eq!(every, &[(json!({ "start": pos(5, 0), "end": pos(7, 39) }), cleaned.to_string())]);
    let of_file = json!({
        "textDocument": { "uri": doc },
        "range": { "start": pos(0, 0), "end": pos(0, 0) },
        "context": { "diagnostics": [], "only": ["source.fixAll"] },
    });
    let whole = c.request("textDocument/codeAction", of_file);
    assert_eq!(whole[0]["kind"], "source.fixAll.dovy");
    assert_eq!(whole[0]["edit"]["changes"][doc.as_str()][0]["newText"], cleaned);

    // Lines added above, and one test that now asks something.
    let text = format!("// Ports.\n\n{}", KNOWN_TESTS.replace("port > 0", "port > 1"));
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 2 }, "contentChanges": [{ "text": text }] }),
    );
    let diags = c.diagnostics(&doc);
    assert_eq!(known(&diags), [(6, 7, 3), (9, 11, 2)], "{diags:?}");

    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

/// A file `dovy migrate` wrote: each part's source-map comment leads to
/// the original's lines (chapters 16.8 and 18.5).
#[test]
fn migrated_code_shows_its_original() {
    let (dir, root) = project();
    std::fs::write(dir.path().join("shop.py"), "RATE = 2\n\ndef price(n):\n    return n * RATE\n").unwrap();
    let text = "// Translated by `dovy migrate` from shop.py; each part names its original lines.\n\n\
                // ../shop.py:3-4\nfun price(n: Int): Int = n * 2\n\nfun main() {\n    print(price(21))\n}\n";
    let main = root.join("src/main.dovy");
    std::fs::write(&main, text).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": text } }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new());
    let original = c.request("dovy/originalSource", json!({ "textDocument": { "uri": doc }, "position": pos(3, 4) }));
    assert_eq!(original["uri"], uri(&std::fs::canonicalize(dir.path().join("shop.py")).unwrap()));
    assert_eq!(original["range"], json!({ "start": pos(2, 0), "end": pos(4, 0) }));
    assert_eq!(original["language"], "python");
    assert_eq!(original["code"], "def price(n):\n    return n * RATE");
    let none = c.request("dovy/originalSource", json!({ "textDocument": { "uri": doc }, "position": pos(0, 0) }));
    assert_eq!(none, Value::Null);
    let hover = c.request("textDocument/hover", json!({ "textDocument": { "uri": doc }, "position": pos(2, 5) }));
    let shown = hover["contents"]["value"].as_str().unwrap();
    assert!(shown.starts_with("Migrated from `shop.py`, lines 3-4"), "{shown}");
    assert!(shown.contains("```python\ndef price(n):"), "{shown}");
    let d = c.request("textDocument/definition", json!({ "textDocument": { "uri": doc }, "position": pos(2, 5) }));
    assert_eq!(d["uri"], original["uri"]);
    // Elsewhere, hover and definition answer as for any code.
    let hover = c.request("textDocument/hover", json!({ "textDocument": { "uri": doc }, "position": pos(6, 11) }));
    assert!(hover["contents"]["value"].as_str().unwrap().contains("fun price"), "{hover}");

    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

const CONFIGURED: &str = r#"import config

enum Mode {
    Normal
    ReadOnly
}

/// The connection pool.
@Derive(Config)
value PoolConfig(
    /// Connections kept open at most.
    @Range(1..500) pub maxSize: Int = 20,
    pub idleTimeout: Duration = 5min,
)

@Derive(Config)
value AppConfig(
    /// The port the server listens on.
    pub port: Int = 8080,
    pub mode: Mode = Mode.Normal,
    pub pool: PoolConfig = PoolConfig(),
)

fun main() {
    print(config.load<AppConfig>())
}
"#;

#[test]
fn configuration_files_are_checked_and_completed() {
    let (_dir, root) = project();
    std::fs::write(root.join("src/main.dovy"), CONFIGURED).unwrap();
    std::fs::create_dir(root.join("config")).unwrap();
    let text = "port = \"x\"\nmode = \"Fast\"\n\n[pool]\nmax-sise = 3\nmax-size = 900\n";
    let file = root.join("config/app.toml");
    std::fs::write(&file, text).unwrap();
    let doc = uri(&file);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "toml", "version": 1, "text": text } }),
    );
    let messages: Vec<String> =
        c.diagnostics(&doc).iter().map(|d| d["message"].as_str().unwrap().to_string()).collect();
    assert_eq!(
        messages,
        [
            "expected a whole number, found a string",
            "expected one of `Normal`, `ReadOnly`, found `Fast`",
            "no setting `pool.max-sise` in the program's configuration types\nhelp: did you mean `max-size`?",
            "must be at most 500",
        ],
    );
    // Keys of the table the cursor is in, with their documentation.
    let edited = "port = 1\n\n[pool]\n\n";
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 2 }, "contentChanges": [{ "text": edited }] }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new());
    let r = c.request("textDocument/completion", json!({ "textDocument": { "uri": doc }, "position": pos(3, 0) }));
    let items = r["items"].as_array().unwrap();
    let labels: Vec<&str> = items.iter().map(|i| i["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["max-size", "idle-timeout"]);
    assert!(items[0]["documentation"]["value"].as_str().unwrap().contains("Connections kept open at most."));
    // Values: the variants of an enum.
    let r = c.request("textDocument/completion", json!({ "textDocument": { "uri": doc }, "position": pos(1, 0) }));
    let labels: Vec<&str> = r["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap()).collect();
    assert!(labels.contains(&"port") && labels.contains(&"pool"), "{labels:?}");
    let valued = "mode = \n";
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 3 }, "contentChanges": [{ "text": valued }] }),
    );
    c.diagnostics(&doc);
    let r = c.request("textDocument/completion", json!({ "textDocument": { "uri": doc }, "position": pos(0, 7) }));
    let labels: Vec<&str> = r["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Normal", "ReadOnly"]);
    // Hover and go to definition on a key.
    let keyed = "port = 9000\n";
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 4 }, "contentChanges": [{ "text": keyed }] }),
    );
    c.diagnostics(&doc);
    let h = c.request("textDocument/hover", json!({ "textDocument": { "uri": doc }, "position": pos(0, 1) }));
    let shown = h["contents"]["value"].as_str().unwrap();
    assert!(shown.contains("The port the server listens on.") && shown.contains("Default: `8080`"), "{shown}");
    let d = c.request("textDocument/definition", json!({ "textDocument": { "uri": doc }, "position": pos(0, 1) }));
    assert_eq!(d["uri"], uri(&root.join("src/main.dovy")), "{d}");
    assert_eq!(d["range"]["start"]["line"], 18, "{d}");
}

#[test]
fn configuration_keys_have_usages_renames_fixes_and_profiles() {
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, CONFIGURED).unwrap();
    std::fs::create_dir(root.join("config")).unwrap();
    let text = "[pool]\nmax-sise = 3\nmax-size = 50\n";
    let file = root.join("config/app.toml");
    let prod = root.join("config/app.prod.yaml");
    std::fs::write(&file, text).unwrap();
    std::fs::write(&prod, "pool:\n  max-size: 200\n").unwrap();
    let doc = uri(&file);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "toml", "version": 1, "text": text } }),
    );
    assert_eq!(c.diagnostics(&doc).len(), 1);
    // A quick fix renames the misspelled key.
    let r = c.request(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": doc }, "range": { "start": pos(1, 2), "end": pos(1, 2) }, "context": { "diagnostics": [] } }),
    );
    let actions = r.as_array().unwrap();
    assert_eq!(actions.len(), 1, "{r}");
    assert_eq!(actions[0]["edit"]["changes"][doc.as_str()][0]["newText"], "max-size", "{r}");
    // Hover lists the value each profile gives.
    let h = c.request("textDocument/hover", json!({ "textDocument": { "uri": doc }, "position": pos(2, 1) }));
    let shown = h["contents"]["value"].as_str().unwrap_or_else(|| panic!("{h}"));
    assert!(shown.contains("`app.toml`: `50`") && shown.contains("profile `prod` (`app.prod.yaml`): `200`"), "{shown}");
    assert!(shown.contains("APP_POOL_MAX_SIZE"), "{shown}");
    // Find usages from the field reaches both files.
    let main_doc = uri(&main);
    let col = CONFIGURED.lines().nth(11).unwrap().find("maxSize").unwrap() as u32;
    let r = c.request(
        "textDocument/references",
        json!({ "textDocument": { "uri": main_doc }, "position": pos(11, col + 1), "context": { "includeDeclaration": true } }),
    );
    let uris: Vec<&str> = r.as_array().unwrap().iter().map(|l| l["uri"].as_str().unwrap()).collect();
    assert!(uris.contains(&doc.as_str()) && uris.contains(&uri(&prod).as_str()), "{r}");
    // and from a key back to the field.
    let r = c.request(
        "textDocument/references",
        json!({ "textDocument": { "uri": doc }, "position": pos(2, 1), "context": { "includeDeclaration": true } }),
    );
    let uris: Vec<&str> = r.as_array().unwrap().iter().map(|l| l["uri"].as_str().unwrap()).collect();
    assert!(uris.contains(&main_doc.as_str()) && uris.contains(&uri(&prod).as_str()), "{r}");
    // Renaming the key renames the field and the key in every file.
    let p = c.request("textDocument/prepareRename", json!({ "textDocument": { "uri": doc }, "position": pos(2, 1) }));
    assert_eq!(p["placeholder"], "max-size", "{p}");
    let r = c.request(
        "textDocument/rename",
        json!({ "textDocument": { "uri": doc }, "position": pos(2, 1), "newName": "max-open" }),
    );
    let changes = &r["changes"];
    assert_eq!(changes[main_doc.as_str()][0]["newText"], "maxOpen", "{r}");
    assert_eq!(changes[uri(&prod).as_str()][0]["newText"], "max-open", "{r}");
    assert_eq!(changes[doc.as_str()][0]["newText"], "max-open", "{r}");
    // Renaming the field from the program does the same.
    let r = c.request(
        "textDocument/rename",
        json!({ "textDocument": { "uri": main_doc }, "position": pos(11, col + 1), "newName": "largest" }),
    );
    assert_eq!(r["changes"][uri(&prod).as_str()][0]["newText"], "largest", "{r}");
}

/// A name is renamed at its declaration, where it is read, in the
/// conditions and in the arguments given by name: the program of
/// `lsp/renames.dovy` still checks after the rename at each of its marks,
/// and the old name is gone from the code.
#[test]
fn a_rename_reaches_every_place_of_the_name() {
    let text = include_str!("lsp/renames.dovy");
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, text).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": text } }),
    );
    let errors: Vec<Value> = c.diagnostics(&doc).into_iter().filter(|d| d["severity"] == 1).collect();
    assert_eq!(errors, Vec::<Value>::new(), "the program checks");
    const MARK: &str = "/*@*/";
    let mut failed = Vec::new();
    for (nth, (at_mark, _)) in text.match_indices(MARK).enumerate() {
        let rest = &text[at_mark + MARK.len()..];
        let name = &rest[..rest.find(|c: char| !c.is_alphanumeric()).unwrap()];
        let new = if name.starts_with(char::is_uppercase) { format!("Zz{name}") } else { format!("zz{name}") };
        let place = at(text, MARK, nth, MARK.len() as u32);
        let r = c.request(
            "textDocument/rename",
            json!({ "textDocument": { "uri": doc }, "position": place, "newName": new }),
        );
        let mut edits: Vec<(usize, usize)> = r["changes"][doc.as_str()]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| (byte_of(text, &e["range"]["start"]), byte_of(text, &e["range"]["end"])))
            .collect();
        edits.sort_unstable();
        let mut renamed = text.to_string();
        for (s, e) in edits.iter().rev() {
            renamed.replace_range(s..e, &new);
        }
        std::fs::write(&main, &renamed).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_dovy")).args(["check"]).current_dir(&root).output().unwrap();
        if edits.is_empty() || !out.status.success() {
            failed.push(format!(
                "mark {nth}, `{name}`: {} edits, {r}\n{}",
                edits.len(),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

/// A function and a constant of another package are renamed in the imports
/// that name them too, from either file.
#[test]
fn a_rename_reaches_the_imports_of_the_name() {
    let (_dir, root) = project();
    std::fs::create_dir_all(root.join("src/shapes")).unwrap();
    let (main, other) = (root.join("src/main.dovy"), root.join("src/shapes/s.dovy"));
    let text = "import shapes.{LIMIT, mean}\n\nfun main() {\n    print(\"${mean(1)} $LIMIT\")\n}\n";
    let shapes = "pub const LIMIT: Int = 3\n\npub fun mean(x: Int): Int = x\n";
    std::fs::write(&main, text).unwrap();
    std::fs::write(&other, shapes).unwrap();
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    for (path, t) in [(&main, text), (&other, shapes)] {
        c.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri(path), "languageId": "dovy", "version": 1, "text": t } }),
        );
    }
    for (path, t, needle, skip, new) in [
        (&other, shapes, "fun mean", 4, "middle"),
        (&main, text, "mean}", 0, "middle"),
        (&main, text, "mean(1)", 0, "middle"),
        (&other, shapes, "const LIMIT", 6, "MOST"),
        (&main, text, "LIMIT,", 0, "MOST"),
    ] {
        let params =
            json!({ "textDocument": { "uri": uri(path) }, "position": at(t, needle, 0, skip), "newName": new });
        let r = c.answer("textDocument/rename", params);
        let count = |p: &std::path::Path| r["result"]["changes"][uri(p).as_str()].as_array().map_or(0, Vec::len);
        assert_eq!((count(&main), count(&other)), (2, 1), "{needle}: {r}");
    }
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

/// A rename that would bring an error is refused and says where; an error
/// the program had before does not stop one.
#[test]
fn a_rename_that_breaks_the_program_is_refused() {
    let text = include_str!("lsp/refused.dovy");
    let broken = format!("{text}\nfun wrong(): Int = twice(\"a\")\n");
    let (_dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, text).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": text } }),
    );
    c.diagnostics(&doc);
    let rename = |c: &mut Client, needle: &str, new: &str| {
        let place = at(text, needle, 0, 4);
        let params = json!({ "textDocument": { "uri": doc }, "position": place, "newName": new });
        c.answer("textDocument/rename", params)
    };
    let said = rename(&mut c, "fun fibonacci", "fib")["error"]["message"].as_str().unwrap_or_default().to_string();
    let start = "the program does not compile with the name `fib`: src/main.dovy:8:";
    assert!(said.starts_with(start) && said.contains("fibonacci"), "{said}");
    assert!(rename(&mut c, "fun twice", "double")["result"]["changes"].is_object());
    // A name the program already has.
    let taken = rename(&mut c, "fun twice", "main");
    assert!(taken["error"]["message"].is_string(), "{taken}");
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 2 }, "contentChanges": [{ "text": broken }] }),
    );
    assert!(c.diagnostics(&doc).iter().any(|d| d["severity"] == 1), "the program has an error");
    let found = rename(&mut c, "fun twice", "double");
    assert_eq!(found["result"]["changes"][doc.as_str()].as_array().map(Vec::len), Some(3), "{found}");
    assert!(rename(&mut c, "fun fibonacci", "main")["error"].is_object(), "a new error still refuses it");
    c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    assert!(c.child.wait().unwrap().success());
}

/// The byte of `text` at a position of the protocol, in ASCII lines.
fn byte_of(text: &str, at: &Value) -> usize {
    let line = at["line"].as_u64().unwrap() as usize;
    text.split_inclusive('\n').take(line).map(str::len).sum::<usize>() + at["character"].as_u64().unwrap() as usize
}

const PROOFS: &str = r#"type Port = Int where it in 1..65535

const LIMIT: Int = 100

/// Half of a count.
fun half(n: Int, by: Int): Int
    requires n > 0 and by > 0
    ensures result <= n {
    if by > 1 {
        return n - by * by
    }
    n / 2
}

pub fun open(port: Port) {
    print(port)
}

pub fun some(a: Int, b: Int, xs: List<Int>): Int {
    let q = a / b
    print(xs[a])
    print(half(a, 3))
    open(a)
    if xs[q] > 1 {
        print(half(4, 3))
    }
    for i in 0..<xs.count {
        print(xs[i] + q)
    }
    let whole = if b > 2 then xs[b] else 0
    LIMIT + whole
}

fun main() {
    print(some(3, 1, [1, 2, 3, 4]))
}
"#;

/// A client with `text` open as the program.
fn editing(text: &str) -> (tempfile::TempDir, Client, String) {
    let (dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, text).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    initialize(&mut c, &root);
    let open = json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": text } });
    c.notify("textDocument/didOpen", open);
    (dir, c, doc)
}

fn change(c: &mut Client, doc: &str, version: i64, text: &str) {
    let change = json!({ "textDocument": { "uri": doc, "version": version }, "contentChanges": [{ "text": text }] });
    c.notify("textDocument/didChange", change);
}

fn hovered(c: &mut Client, doc: &str, at: Value) -> String {
    let r = c.request("textDocument/hover", json!({ "textDocument": { "uri": doc }, "position": at }));
    r["contents"]["value"].as_str().unwrap_or("").to_string()
}

/// The hints that say what is checked: the line, the text and the reason.
fn checks(c: &mut Client, doc: &str) -> Vec<(u64, String, String)> {
    let end = json!({ "line": 1000, "character": 0 });
    let all = c.request(
        "textDocument/inlayHint",
        json!({ "textDocument": { "uri": doc }, "range": { "start": pos(0, 0), "end": end } }),
    );
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let hints = all.as_array().unwrap().iter().filter(|h| text(&h["label"]).starts_with("checked: "));
    hints.map(|h| (h["position"]["line"].as_u64().unwrap(), text(&h["label"]), text(&h["tooltip"]["value"]))).collect()
}

#[test]
fn hover_says_what_is_proved_and_what_is_checked() {
    let (_dir, mut c, doc) = editing(PROOFS);
    let mut said = |needle: &str, nth: usize, skip: u32| {
        let all = hovered(&mut c, &doc, at(PROOFS, needle, nth, skip));
        let of = |l: &&str| l.starts_with("Proved") || l.starts_with("Checked");
        all.lines().filter(of).collect::<Vec<_>>().join("\n")
    };
    assert_eq!(said("a / b", 0, 2), "Checked when the program runs: `b != 0`. Nothing is known of it here.");
    assert_eq!(said("a / b", 0, 0), said("a / b", 0, 4), "its operands say it too");
    // A constant divisor has nothing to prove: what the result is held to.
    let ends = said("n / 2", 0, 2);
    assert!(ends.starts_with("Proved, so not checked when the program runs: `ensures result <= n`, from "), "{ends}");
    assert_eq!(
        said("xs[a]", 0, 0),
        "Checked when the program runs: `0 <= a and a < xs.count`. Nothing is known of it here."
    );
    let whole = "Proved, so not checked when the program runs: `0 <= i and i < xs.count`, from ";
    assert!(said("xs[i]", 0, 3).starts_with(whole), "{}", said("xs[i]", 0, 3));
    // Arithmetic tells it on its operator alone.
    assert_eq!(said("xs[i] + q", 0, 8), "");
    assert_eq!(
        said("xs[i] + q", 0, 6),
        "Checked when the program runs: a result that fits its type. Nothing is known of it here."
    );
    let asks = "Checked when the program runs: `requires n > 0 and by > 0`. ";
    assert!(said("half(a, 3)", 0, 1).starts_with(asks), "{}", said("half(a, 3)", 0, 1));
    assert_eq!(
        said("half(4, 3)", 0, 1),
        "Proved, so not checked when the program runs: `requires n > 0 and by > 0`, known while compiling."
    );
    let port = "Checked when the program runs: a `Port`, which meets `it in 1..65535`. ";
    assert!(said("open(a)", 0, 5).starts_with(port), "{}", said("open(a)", 0, 5));
    // A name inside a block of a call says nothing of the call.
    assert_eq!(said("let q", 0, 4), "");
}

#[test]
fn only_written_conditions_that_stay_checked_are_shown_inline() {
    let (_dir, mut c, doc) = editing(PROOFS);
    let found = checks(&mut c, &doc);
    let line = |needle: &str| PROOFS[..PROOFS.find(needle).unwrap()].matches('\n').count() as u64;
    let places: Vec<(u64, &str)> = found.iter().map(|h| (h.0, h.1.as_str())).collect();
    let expected = [
        (line("n - by"), "checked: ensures result <= n"),
        (line("half(a, 3)"), "checked: n > 0 and by > 0"),
        (line("open(a)"), "checked: Port"),
    ];
    assert_eq!(places, expected);
    assert!(found[1].2.starts_with("Checked when the program runs: `requires n > 0"), "{}", found[1].2);
    // They move with the code around them, and go once a test is there.
    let moved = PROOFS.replace("/// Half", "// A line more.\n/// Half");
    change(&mut c, &doc, 2, &moved);
    let found = checks(&mut c, &doc);
    let places: Vec<(u64, &str)> = found.iter().map(|h| (h.0, h.1.as_str())).collect();
    assert_eq!(places, expected.map(|(l, t)| (l + 1, t)));
    let end = format!("`i < the end` (line {}).", line("for i") + 2);
    let n = hovered(&mut c, &doc, at(&moved, "xs[i]", 0, 3));
    assert!(n.ends_with(&end), "{n}");
    let n = hovered(&mut c, &doc, at(&moved, "a / b", 0, 2));
    assert!(n.contains("`b != 0`"), "{n}");
    change(&mut c, &doc, 3, &moved.replace("    open(a)", "    require(a is Port)\n    open(a)"));
    assert!(!checks(&mut c, &doc).iter().any(|h| h.1 == "checked: Port"));
}

#[test]
fn what_every_call_proves_changes_with_the_calls() {
    let text = "fun pick(xs: List<Int>, i: Int): Int {\n    xs[i]\n}\n\nfun main() {\n    let xs = [1, 2]\n    print(pick(xs, 1))\n}\n";
    let (_dir, mut c, doc) = editing(text);
    let of = |c: &mut Client, text: &str| hovered(c, &doc, at(text, "xs[i]", 0, 3));
    let all = of(&mut c, text);
    assert!(all.ends_with("`0 <= i and i < xs.count`, from the call (line 7)."), "{all}");
    let worse = text.replace("pick(xs, 1)", "pick(xs, 5)");
    change(&mut c, &doc, 2, &worse);
    let all = of(&mut c, &worse);
    assert!(all.contains("Checked when the program runs: `0 <= i and i < xs.count`"), "{all}");
}

#[test]
fn a_contract_is_shown_where_the_function_is() {
    let (_dir, mut c, doc) = editing(PROOFS);
    let header = "fun half(n: Int, by: Int): Int\n    requires n > 0 and by > 0\n    ensures result <= n";
    let of_call = hovered(&mut c, &doc, at(PROOFS, "half(4, 3)", 0, 1));
    assert!(of_call.starts_with(&format!("```dovy\n{header}\n```")), "{of_call}");
    assert!(of_call.ends_with("Half of a count."), "{of_call}");
    let of_type = hovered(&mut c, &doc, at(PROOFS, "open(a)", 0, 1));
    assert!(
        of_type.starts_with("```dovy\nfun open(port: Port)\ntype Port = Int where it in 1..65535\n```"),
        "{of_type}"
    );
    let help = c.request(
        "textDocument/signatureHelp",
        json!({ "textDocument": { "uri": doc }, "position": at(PROOFS, "half(4, 3)", 0, 8) }),
    );
    let sig = &help["signatures"][0];
    assert_eq!(sig["label"], "fun half(n: Int, by: Int): Int");
    assert_eq!(
        sig["documentation"]["value"],
        "```dovy\nrequires n > 0 and by > 0\nensures result <= n\n```\n\nHalf of a count."
    );
    // On the clause itself: where it is proved, and where it is not.
    let line = |needle: &str| PROOFS[..PROOFS.find(needle).unwrap()].matches('\n').count() + 1;
    let met = |c: &mut Client, needle: &str| hovered(c, &doc, at(PROOFS, needle, 0, 1));
    assert_eq!(
        met(&mut c, "requires n > 0"),
        format!(
            "```dovy\nrequires n > 0 and by > 0\n```\n\nProved for 1 call. Checked when the program runs for 1 call: line {}.",
            line("half(a, 3)")
        )
    );
    assert_eq!(
        met(&mut c, "ensures result"),
        format!(
            "```dovy\nensures result <= n\n```\n\nProved for 1 end. Checked when the program runs for 1 end: line {}.",
            line("n - by")
        )
    );
    let last = PROOFS.lines().count() as u32;
    assert_eq!(hovered(&mut c, &doc, pos(last, 0)), "", "at the end of the file");
    assert!(met(&mut c, "where it in").ends_with(&format!("for 1 value: line {}.", line("open(a)"))));
}

#[test]
fn a_clause_is_completed() {
    let (_dir, mut c, doc) = editing(PROOFS);
    let mut offered = |text: &str, version: i64, needle: &str| {
        change(&mut c, &doc, version, text);
        labels(&mut c, &doc, at(text, needle, 0, needle.len() as u32))
    };
    let has = |l: &[String], name: &str| l.iter().any(|x| x == name);
    let l = offered(PROOFS, 2, "requires n > 0 and b");
    for name in ["n", "by", "and", "or", "not", "is"] {
        assert!(has(&l, name), "{name}: {l:?}");
    }
    assert!(!has(&l, "let") && !has(&l, "while") && !has(&l, "result") && !has(&l, "LIMIT"), "{l:?}");
    let header = "fun third(n: Int): Int req\n\nfun main() {\n    print(1)\n}\n";
    let l = offered(header, 3, "Int req");
    assert!(has(&l, "requires") && has(&l, "ensures"), "{l:?}");
    let more =
        "fun third(n: Int): Int\n    requires n > 0\n    ens {\n    n / 3\n}\n\nfun main() {\n    print(third(3))\n}\n";
    let l = offered(more, 4, "    ens");
    assert!(has(&l, "ensures"), "{l:?}");
    let alias = "type Port = Int wh\n\nfun main() {\n    print(1)\n}\n";
    let l = offered(alias, 5, "Int wh");
    assert!(has(&l, "where"), "{l:?}");
    let l = offered(PROOFS, 6, "    print(xs[a");
    assert!(has(&l, "if") && !has(&l, "requires") && !has(&l, "where"), "{l:?}");
}

#[test]
fn a_test_is_written_before_what_is_not_proved() {
    let (_dir, mut c, doc) = editing(PROOFS);
    const TITLE: &str = "Test it first with `require`";
    let mut text = PROOFS.to_string();
    let wanted = [
        ("a / b", "require(b != 0)", "    let q"),
        ("xs[a]", "require(0 <= a and a < xs.count)", "    print(xs[a])"),
        ("half(a, 3)", "require(a > 0 and 3 > 0)", "    print(half(a"),
        ("xs[q]", "require(0 <= q and q < xs.count)", "    if xs[q]"),
    ];
    for (version, (needle, test, before)) in wanted.into_iter().enumerate() {
        let start = at(&text, needle, 0, 2);
        let all = actions(&mut c, &doc, start.clone(), start);
        assert!(all.iter().any(|x| x.0 == TITLE), "{needle}: {text}");
        let edits = find(&all, TITLE);
        let [(range, new)] = &edits[..] else { panic!("{edits:?}") };
        assert_eq!(new, &format!("    {test}\n"));
        let place = byte_of(&text, &range["start"]);
        assert!(text[place..].starts_with(before), "{}", &text[place..]);
        text.insert_str(place, new);
        change(&mut c, &doc, version as i64 + 2, &text);
        let now = hovered(&mut c, &doc, at(&text, needle, 0, 2));
        if needle == "a / b" {
            // The smallest `Int` over -1 is left.
            assert!(now.contains("program runs: a quotient that fits its type. Known here: `b != 0` (line"), "{now}");
        } else {
            assert!(now.contains("Proved, so not checked when the program runs"), "{needle}: {now}");
        }
        // Nothing is left to test.
        let start = at(&text, needle, 0, 2);
        assert!(!actions(&mut c, &doc, start.clone(), start).iter().any(|x| x.0 == TITLE), "{needle}");
    }
    // It would run where the index does not.
    let start = at(&text, "xs[b]", 0, 2);
    assert!(!actions(&mut c, &doc, start.clone(), start).iter().any(|x| x.0 == TITLE));
}

/// The call of a function that checks what it is given is not written as
/// its expression, which checks nothing.
#[test]
fn a_call_that_checks_is_not_inlined() {
    let text = "fun half(n: Int): Int requires n > 0 = n / 2\n\nfun twice(n: Int): Int = n * 2\n\nfun main() {\n    print(half(4) + twice(4))\n}\n";
    let (_dir, mut c, doc) = editing(text);
    let titles = |c: &mut Client, needle: &str| -> Vec<String> {
        let start = at(text, needle, 0, 1);
        actions(c, &doc, start.clone(), start).into_iter().map(|x| x.0).collect()
    };
    let on = titles(&mut c, "twice(4)");
    assert!(on.iter().any(|t| t == "Inline the call of `twice`"), "{on:?}");
    let on = titles(&mut c, "half(4)");
    assert!(!on.iter().any(|t| t.starts_with("Inline the call")), "{on:?}");
}

#[test]
fn a_constant_is_described_as_one() {
    let (_dir, mut c, doc) = editing(PROOFS);
    assert_eq!(hovered(&mut c, &doc, at(PROOFS, "LIMIT + whole", 0, 1)), "```dovy\nconst LIMIT: Int\n```");
    let text = "lazy let names: List<String> = [\"a\"]\n\nfun main() {\n    print(names)\n}\n";
    change(&mut c, &doc, 2, text);
    assert_eq!(hovered(&mut c, &doc, at(text, "print(names", 0, 7)), "```dovy\nlazy let names: List<String>\n```");
}

#[test]
fn a_variable_is_not_offered_for_its_own_value() {
    let text = "fun main() {\n    let first = 1\n    let second = \n}\n";
    let (_dir, mut c, doc) = editing(text);
    let end = at(text, "second = ", 0, 9);
    let l = labels(&mut c, &doc, end.clone());
    assert!(l.iter().any(|x| x == "first") && !l.iter().any(|x| x == "second"), "{l:?}");
    for (version, text) in
        ["    let second = fi\n}\n", "    let second = first + unknown\n    second\n}\n"].into_iter().enumerate()
    {
        let text = format!("fun main() {{\n    let first = 1\n{text}");
        change(&mut c, &doc, version as i64 + 2, &text);
        let l = labels(&mut c, &doc, at(&text, "second = f", 0, 10));
        assert!(!l.iter().any(|x| x == "second"), "{l:?}");
        let r = c.request(
            "textDocument/completion",
            json!({ "textDocument": { "uri": doc }, "position": at(&text, "\n}", 0, 0) }),
        );
        for i in r["items"].as_array().unwrap() {
            assert!(!i["detail"].as_str().unwrap_or("").contains("{error}"), "{i}");
        }
    }
}

/// A project with a package `shapes`, `text` open as its program, in an
/// editor that fills in arguments.
fn writing(text: &str) -> (tempfile::TempDir, Client, String) {
    let (dir, root) = project();
    let main = root.join("src/main.dovy");
    std::fs::write(&main, text).unwrap();
    std::fs::create_dir(root.join("src/shapes")).unwrap();
    std::fs::write(root.join("src/shapes/it.dovy"), SHAPES).unwrap();
    let doc = uri(&main);
    let mut c = Client::start(&root);
    let capabilities = json!({ "textDocument": { "completion": { "completionItem": { "snippetSupport": true } } } });
    c.request("initialize", json!({ "processId": null, "rootUri": uri(&root), "capabilities": capabilities }));
    c.notify("initialized", json!({}));
    let open = json!({ "textDocument": { "uri": doc, "languageId": "dovy", "version": 1, "text": text } });
    c.notify("textDocument/didOpen", open);
    (dir, c, doc)
}

fn completed(c: &mut Client, doc: &str, at: Value) -> Vec<Value> {
    let r = c.request("textDocument/completion", json!({ "textDocument": { "uri": doc }, "position": at }));
    r["items"].as_array().unwrap().clone()
}

/// `text` with `edits`, all of its own positions.
fn edited(text: &str, edits: &[(Value, String)]) -> String {
    let mut places: Vec<(usize, usize, &str)> =
        edits.iter().map(|(r, new)| (byte_of(text, &r["start"]), byte_of(text, &r["end"]), new.as_str())).collect();
    places.sort();
    let mut out = text.to_string();
    for (start, end, new) in places.into_iter().rev() {
        out.replace_range(start..end, new);
    }
    out
}

fn additional(item: &Value) -> Vec<(Value, String)> {
    let all = item["additionalTextEdits"].as_array().into_iter().flatten();
    all.map(|e| (e["range"].clone(), e["newText"].as_str().unwrap().to_string())).collect()
}

#[test]
fn an_import_typed_in_an_open_file_brings_its_package() {
    let text = "import dovy.math.{PI}\n\nfun main() {\n    print(PI)\n}\n";
    let (_dir, mut c, doc) = writing(text);
    let more = text.replace("import dovy.math.{PI}\n", "import dovy.math.{PI}\nimport dovy.format.json\n");
    let more = more.replace("print(PI)", "print(json.encode([PI]))");
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": doc, "version": 2 }, "contentChanges": [{ "text": more }] }),
    );
    assert_eq!(c.diagnostics(&doc), Vec::<Value>::new());
}

#[test]
fn completion_imports_documents_and_fills_in() {
    let (_dir, mut c, doc) = writing(TYPED);
    let mut offered = |needle: &str| completed(&mut c, &doc, after(TYPED, needle));
    fn named<'a>(l: &'a [Value], name: &str) -> &'a Value {
        l.iter().find(|i| i["label"] == name).unwrap_or_else(|| panic!("{name} among {l:?}"))
    }
    let has = |l: &[Value], name: &str| l.iter().any(|i| i["label"] == name);

    // A function: what it does, and the arguments it needs.
    let l = offered("let sum = ad");
    let add = named(&l, "add");
    assert_eq!(add["documentation"]["value"], "Adds two numbers.");
    assert_eq!((&add["insertText"], &add["insertTextFormat"]), (&json!("add(${1:first}, ${2:second})"), &json!(2)));
    let ready = named(&offered("let sure = rea"), "ready").clone();
    assert_eq!((&ready["insertText"], &ready["insertTextFormat"]), (&json!("ready()"), &Value::Null));
    assert_eq!(named(&offered("let most = LIM"), "LIMIT")["insertText"], Value::Null);
    // One that has its arguments already gets its name alone.
    assert_eq!(named(&offered("let again = ad"), "add")["insertText"], Value::Null);

    // What no import brings yet comes with its import, after what is here.
    let l = offered("let disc = Dis");
    let disc = named(&l, "Disc");
    assert_eq!((&disc["detail"], &disc["sortText"]), (&json!("import shapes.Disc"), &json!("2")));
    assert_eq!(disc["documentation"]["value"], "A disc of some radius.");
    let text = edited(TYPED, &additional(disc));
    assert!(text.starts_with("import dovy.math.{PI}\nimport shapes.Disc\n\nenum Mood"), "{text}");
    let l = offered("let text = enco");
    let encode: Vec<&Value> = l.iter().filter(|i| i["detail"] == "import dovy.format.json.encode").collect();
    assert_eq!(encode.len(), 1, "{l:?}");
    assert_eq!(encode[0]["insertText"], "encode($1)");
    let text = edited(TYPED, &additional(encode[0]));
    assert!(text.starts_with("import dovy.format.json.encode\nimport dovy.math.{PI}\n"), "{text}");
    let l = offered("let half = hal");
    assert!(has(&l, "halve") && !has(&l, "halved"), "{l:?}");
    // What an import brings is here.
    let l = offered("let pi = P");
    assert_eq!(named(&l, "PI")["additionalTextEdits"], Value::Null);

    let l = offered("let mood = Mood.");
    assert_eq!(named(&l, "Loud")["insertText"], "Loud(${1:level})");
    assert_eq!(named(&l, "Loud")["documentation"]["value"], "As loud as its level.");
    assert_eq!(named(&l, "Other")["insertText"], "Other($1)");
    assert_eq!(named(&l, "Calm")["insertText"], Value::Null);
    assert!(!has(&l, "Soft"), "{l:?}");
    let l = offered("let part = box.");
    assert_eq!(named(&l, "open")["insertText"], "open()");
    assert_eq!(named(&l, "open")["documentation"]["value"], "What is in it.");
    assert_eq!(named(&l, "twice")["insertText"], Value::Null);

    // A type's place takes types: those of the language and the parameters
    // around too, and no function.
    let l = offered("other: Bo");
    for name in ["Box", "Mood", "Int", "String", "Bool", "f32", "List", "T", "dyn", "any"] {
        assert!(has(&l, name), "{name} among {l:?}");
    }
    for name in ["add", "ready", "PI", "print", "let", "if", "halve"] {
        assert!(!has(&l, name), "{name} among {l:?}");
    }

    // Each word where it can stand.
    let words = |l: &[Value]| -> Vec<String> {
        l.iter().filter(|i| i["kind"] == 14).map(|i| i["label"].as_str().unwrap().to_string()).collect()
    };
    let all = |l: &[Value], here: &[&str], not: &[&str]| {
        let l = words(l);
        assert!(here.iter().all(|w| l.iter().any(|x| x == w)), "{here:?} among {l:?}");
        assert!(!not.iter().any(|w| l.iter().any(|x| x == w)), "{not:?} among {l:?}");
    };
    all(&offered("let sum = ad"), &["if", "match", "await", "not", "null"], &["let", "import", "enum", "and"]);
    all(&offered("print(1) a"), &["and", "or", "is", "as", "in"], &["let", "import", "match"]);
    all(&offered("    w"), &["while", "let", "var", "for", "return", "if", "assert"], &["import", "enum", "pub"]);
    let declaring = ["fun", "pub", "import", "enum", "class", "value", "trait", "type", "const", "open", "test"];
    all(&offered("\no"), &declaring, &["while", "return", "override", "and"]);

    let l = offered("@Giv");
    assert_eq!(additional(named(&l, "Given"))[0].1, "\nimport shapes.Given");
    assert!(has(&l, "Deprecated"));
}

/// The place after the first `needle` of `text`.
fn after(text: &str, needle: &str) -> Value {
    let end = text.find(needle).expect("the needle is there") + needle.len();
    let line = text[..end].matches('\n').count() as u32;
    pos(line, (end - text[..end].rfind('\n').map_or(0, |i| i + 1)) as u32)
}

#[test]
fn fixes_write_what_is_missing() {
    let (_dir, mut c, doc) = writing("fun main() {}\n");
    c.diagnostics(&doc);
    let mut version = 1;
    let mut done = Vec::new();
    for (text, needle, title, whole) in FIXED {
        version += 1;
        change(&mut c, &doc, version, text);
        let place = at(text, needle, 0, needle.len() as u32 - 1);
        let r = c.request(
            "textDocument/codeAction",
            json!({ "textDocument": { "uri": doc }, "range": { "start": place, "end": place }, "context": {} }),
        );
        let found = r.as_array().unwrap().iter().find(|a| a["title"] == *title);
        let found = found.unwrap_or_else(|| panic!("`{title}` for {text}: {r}"));
        // An editor shows a quick fix with its problem.
        assert_eq!((&found["kind"], found["diagnostics"].as_array().map(Vec::len)), (&json!("quickfix"), Some(1)));
        let edits = actions(&mut c, &doc, place.clone(), place);
        let fixed = edited(text, find(&edits, title));
        c.diagnostics(&doc);
        version += 1;
        change(&mut c, &doc, version, &fixed);
        let left: Vec<Value> = c.diagnostics(&doc).into_iter().filter(|d| d["severity"] == 1).collect();
        assert!(!whole || left.is_empty(), "{fixed}\n{left:?}");
        done.push(fixed);
    }
    let holds = |what: &str| assert!(done.iter().any(|t| t.contains(what)), "{what} in {}", done.join("\n---\n"));
    holds("// A program.\n\nimport shapes.halve\n\n/// Starts.\nfun main()");
    holds("import shapes.{Disc, disclose}\n");
    holds("    Mood.Loud(_) -> fail(\"not handled yet\")\n    Mood.Angry -> ");
    holds("    fun area(by: Int): Float {\n        fail(\"not written yet\")\n    }\n\n    get name: String {\n");
    holds("    static fun unit(): Self {\n");
    holds("= 1\n\n    fun all(): List<Int> {\n");
    holds("fun weigh(size: Int, value: String, value2: List<f64>, size2: Int): Int {\n    fail(\"not written yet\")");
    holds("fun known(value: Int): Bool {\n");
}

#[test]
fn imports_are_put_in_order() {
    let (_dir, mut c, doc) = writing(IMPORTS);
    let all = json!({ "start": pos(0, 0), "end": pos(0, 0) });
    let ask = |c: &mut Client, only: Value| {
        let context = json!({ "diagnostics": [], "only": only });
        c.request(
            "textDocument/codeAction",
            json!({ "textDocument": { "uri": doc }, "range": all, "context": context }),
        )
    };
    let r = ask(&mut c, json!(["source.organizeImports"]));
    let edits: Vec<(Value, String)> = r[0]["edit"]["changes"][&doc]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["range"].clone(), e["newText"].as_str().unwrap().to_string()))
        .collect();
    let text = edited(IMPORTS, &edits);
    let wanted =
        "import dovy.math.{E, PI}\nimport shapes.{Disc, disclose, halve}\n\n// Apart.\nimport dovy.format.json\n\n";
    assert!(text.starts_with(wanted), "{text}");
    // Asked for by its kind only, and not offered when nothing changes.
    let r = ask(&mut c, Value::Null);
    assert!(!r.as_array().unwrap().iter().any(|a| a["kind"] == "source.organizeImports"), "{r}");
    change(&mut c, &doc, 2, &text);
    assert_eq!(ask(&mut c, json!(["source.organizeImports"])), json!([]));
}

#[test]
fn parts_of_a_text_fold_and_selections_grow() {
    let (_dir, mut c, doc) = writing(FOLDED);
    let folds = c.request("textDocument/foldingRange", json!({ "textDocument": { "uri": doc } }));
    let line = |n: u64, e: u64| json!({ "startLine": n, "endLine": e });
    let kind = |n: u64, e: u64, k: &str| json!({ "startLine": n, "endLine": e, "kind": k });
    let wanted = [
        kind(0, 1, "comment"),
        kind(2, 3, "imports"),
        line(6, 8),
        line(9, 17),
        line(10, 14),
        line(11, 13),
        line(15, 16),
    ];
    assert_eq!(folds, json!(wanted));
    let places = [at(FOLDED, "a > b", 0, 0), at(FOLDED, "b\n    }", 0, 0)];
    let r = c.request("textDocument/selectionRange", json!({ "textDocument": { "uri": doc }, "positions": places }));
    assert_eq!(r.as_array().unwrap().len(), 2);
    let mut shown = Vec::new();
    let mut now = &r[0];
    while !now.is_null() {
        let (s, e) = (byte_of(FOLDED, &now["range"]["start"]), byte_of(FOLDED, &now["range"]["end"]));
        shown.push(&FOLDED[s..e]);
        now = &now["parent"];
    }
    assert_eq!(&shown[..2], ["a", "a > b"]);
    assert!(shown[2].starts_with("if a > b {") && shown[2].ends_with('}'), "{shown:?}");
    assert_eq!(shown.last(), Some(&FOLDED));
}

#[test]
fn completion_does_not_wait_for_the_check() {
    let text = lsp_writing::long_program();
    let (_dir, mut c, doc) = writing(&text);
    c.diagnostics(&doc);
    let (line, mut version) = (at(&text, "print(step1", 0, 0)["line"].as_u64().unwrap() as u32, 1);
    let mut typed = |c: &mut Client, line: u32, column: u32, new: &str| {
        version += 1;
        let range = json!({ "start": pos(line, column), "end": pos(line, column) });
        let changes = json!([{ "range": range, "text": new }]);
        let doc = json!({ "uri": doc, "version": version });
        c.notify("textDocument/didChange", json!({ "textDocument": doc, "contentChanges": changes }));
    };
    typed(&mut c, line, 0, "    let fresh = ori\n");
    let has = |l: &[Value], name: &str| l.iter().any(|i| i["label"] == name);
    let l = completed(&mut c, &doc, pos(line, 19));
    assert!(has(&l, "origin") && has(&l, "step7") && !has(&l, "fresh"), "{} items", l.len());
    // What the check has not seen yet, and the members of what it has.
    typed(&mut c, line, 19, "gin\n    fr");
    let l = completed(&mut c, &doc, pos(line + 1, 6));
    assert!(has(&l, "fresh"), "{} items", l.len());
    typed(&mut c, line + 1, 6, "esh\n    origin.");
    let l = completed(&mut c, &doc, pos(line + 2, 11));
    assert!(has(&l, "x") && has(&l, "y") && !has(&l, "step7"), "{l:?}");

    // What needs the check waits for it, unless the text changes or the
    // editor takes it back.
    c.id += 1;
    let hover = json!({ "textDocument": { "uri": doc }, "position": pos(line, 8) });
    c.write(json!({ "jsonrpc": "2.0", "id": c.id, "method": "textDocument/hover", "params": hover }));
    let first = c.id;
    typed(&mut c, line + 2, 11, "x");
    c.id += 1;
    c.write(json!({ "jsonrpc": "2.0", "id": c.id, "method": "textDocument/hover", "params": hover }));
    let second = c.id;
    c.notify("$/cancelRequest", json!({ "id": second }));
    let shown = hovered(&mut c, &doc, pos(line, 8));
    assert!(shown.contains("let fresh: Point"), "{shown}");
    let code = |c: &Client, id: i64| c.notes.iter().find(|m| m["id"] == id).map(|m| m["error"]["code"].clone());
    // Either was answered where the check was done first.
    assert!([Some(json!(-32801)), Some(Value::Null)].contains(&code(&c, first)), "{:?}", code(&c, first));
    assert!([Some(json!(-32800)), Some(Value::Null)].contains(&code(&c, second)), "{:?}", code(&c, second));
}

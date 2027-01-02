// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The driver of the compiler written in Dovy (`src/compiler/src/driver/`,
//! roadmap Phase 4 step 5) is checked against this one: `dovyc unit` must
//! lay out the unit of every project of the repository as `dovy unit`
//! does (the projects, their dependencies, the standard library's
//! packages pulled in by imports, every file with its package), write
//! the same lock file, and fail with the same message where `dovy` fails;
//! and with the first pass, collect the same signatures from it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Build `src/compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    // Tests run in parallel, and two builds of `src/compiler/` would share its
    // build directory.
    static BUILD: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = BUILD.lock().unwrap_or_else(|e| e.into_inner());
    let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .arg(root().join("src/compiler"))
        .arg("-o")
        .arg(&exe)
        .env("DOVY_VERIFY_MIR", "0")
        .output()
        .expect("runs dovy");
    assert!(
        out.status.success(),
        "the compiler written in Dovy does not build:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        if name == "target" || name == ".git" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            copy_tree(&path, &to.join(&name));
        } else {
            std::fs::copy(&path, to.join(&name)).unwrap();
        }
    }
}

fn locks(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            locks(&path, out);
        } else if entry.file_name() == "dovy.lock" {
            out.push(path);
        }
    }
}

/// Every file under `dir`, relative to it, with its text; the dumps of
/// the checker (`signatures.txt`, `problems.txt`, `warnings.txt`,
/// `schema-diff.txt`, `bodies.txt`, `test-bodies.txt`) are compared by the
/// `selfhost` test.
fn tree(dir: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else if !matches!(
                entry.file_name().to_str(),
                Some(
                    "signatures.txt"
                        | "problems.txt"
                        | "warnings.txt"
                        | "schema-diff.txt"
                        | "bodies.txt"
                        | "test-bodies.txt"
                )
            ) {
                // What the first pass and the checker collect is compared
                // apart: signatures below, bodies by `selfhost.rs`.
                let rel = path.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
                out.push((rel, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// What a run printed, without the `error: ` the two put first.
fn message(out: &std::process::Output) -> String {
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    text.lines().filter(|l| l.starts_with("error: ")).collect::<Vec<_>>().join("\n")
}

/// Run `dovy unit` and `dovyc unit` on `project` (relative to `work`),
/// each from the same lock files, and say how they differ.
fn compare(exe: &Path, work: &Path, project: &str, scratch: &Path) -> Result<(), String> {
    let mut lock_files = Vec::new();
    locks(work, &mut lock_files);
    let before: Vec<(PathBuf, Option<String>)> =
        lock_files.iter().map(|p| (p.clone(), std::fs::read_to_string(p).ok())).collect();
    let restore = |files: &[(PathBuf, Option<String>)]| {
        let mut now = Vec::new();
        locks(work, &mut now);
        for p in now {
            if !files.iter().any(|(f, _)| *f == p) {
                std::fs::remove_file(&p).unwrap();
            }
        }
        for (p, text) in files {
            if let Some(t) = text {
                std::fs::write(p, t).unwrap();
            }
        }
    };
    let rust_out = scratch.join("rust").join(project.replace('/', "_"));
    let dovy_out = scratch.join("dovy").join(project.replace('/', "_"));
    let rust = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .current_dir(work)
        .env("PWD", work)
        .args(["unit", project])
        .arg(&rust_out)
        .output()
        .expect("runs dovy");
    let mut rust_locks = Vec::new();
    locks(work, &mut rust_locks);
    let rust_locks: Vec<(PathBuf, String)> =
        rust_locks.into_iter().map(|p| (p.clone(), std::fs::read_to_string(&p).unwrap())).collect();
    restore(&before);
    let dovy = Command::new(exe)
        .current_dir(work)
        .env("PWD", work)
        .arg("unit")
        .arg(root().join("src/std"))
        .arg(project)
        .arg(&dovy_out)
        .output()
        .expect("runs dovyc");
    let mut dovy_locks = Vec::new();
    locks(work, &mut dovy_locks);
    let dovy_locks: Vec<(PathBuf, String)> =
        dovy_locks.into_iter().map(|p| (p.clone(), std::fs::read_to_string(&p).unwrap())).collect();
    restore(&before);
    if rust.status.success() != dovy.status.success() {
        return Err(format!(
            "{project}: dovy {} and dovyc {}:\n  rust: {}\n  dovy: {}",
            if rust.status.success() { "succeeds" } else { "fails" },
            if dovy.status.success() { "succeeds" } else { "fails" },
            message(&rust),
            message(&dovy)
        ));
    }
    if !rust.status.success() {
        let (r, d) = (message(&rust), message(&dovy));
        return if r == d { Ok(()) } else { Err(format!("{project}: different errors:\n  rust: {r}\n  dovy: {d}")) };
    }
    if rust_locks != dovy_locks {
        return Err(format!("{project}: the lock files differ:\n  rust: {rust_locks:?}\n  dovy: {dovy_locks:?}"));
    }
    // The driver joined to the first pass collects what `dovy unit`
    // collects into `signatures.txt`.
    let sigs = Command::new(exe)
        .current_dir(work)
        .env("PWD", work)
        .arg("project-signatures")
        .arg(root().join("src/std"))
        .arg(root().join("src/compiler-rs/dovy_hir/src"))
        .arg(project)
        .output()
        .expect("runs dovyc");
    restore(&before);
    let expected_sigs = std::fs::read_to_string(rust_out.join("signatures.txt")).unwrap_or_default();
    let got_sigs = String::from_utf8_lossy(&sigs.stdout);
    if expected_sigs.trim_end() != got_sigs.trim_end() {
        let line = expected_sigs.lines().zip(got_sigs.lines()).position(|(a, b)| a != b).unwrap_or(0);
        return Err(format!(
            "{project}: signatures line {}:\n  rust: {}\n  dovy: {}",
            line + 1,
            expected_sigs.lines().nth(line).unwrap_or("<end>"),
            got_sigs.lines().nth(line).unwrap_or("<end>")
        ));
    }
    let (expected, got) = (tree(&rust_out), tree(&dovy_out));
    if expected == got {
        return Ok(());
    }
    for ((ep, et), (gp, gt)) in expected.iter().zip(&got) {
        if ep != gp {
            return Err(format!("{project}: rust writes {ep}, dovy {gp}"));
        }
        if et != gt {
            let line = et.lines().zip(gt.lines()).position(|(a, b)| a != b).unwrap_or(0);
            return Err(format!(
                "{project}: {ep} line {}:\n  rust: {}\n  dovy: {}",
                line + 1,
                et.lines().nth(line).unwrap_or("<end>"),
                gt.lines().nth(line).unwrap_or("<end>")
            ));
        }
    }
    Err(format!("{project}: rust writes {} files, dovy {}", expected.len(), got.len()))
}

fn manifests(dir: &Path, base: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name() != "target" {
                manifests(&path, base, out);
            }
        } else if entry.file_name() == "dovy.toml" {
            let rel = dir.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push(if rel.is_empty() { ".".into() } else { rel });
        }
    }
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Small projects for what the repository's projects do not show: a
/// script, a project whose package hides a standard module, renamed
/// dependencies, a package-only library, foreign lock entries, and the
/// errors of a bad layout.
fn fixtures(dir: &Path) -> Vec<String> {
    let manifest = |name: &str, extra: &str| format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n{extra}");
    // A script: one file, its standard packages a project of their own.
    write(dir, "scripts/tool.dovy", "import time.{Date}\nimport json\nprint(\"hi\")\n");
    write(dir, "scripts/plain.dovy", "fun main() {\n    print(\"plain\")\n}\n");
    // A project named with a dash, a package `json` hiding the standard
    // one, test files left out, nested packages in path order.
    write(dir, "hide/dovy.toml", &manifest("hide-me", "migrated = true\n"));
    write(dir, "hide/src/main.dovy", "import json.Thing\nimport fs\nfun main() {}\n");
    write(dir, "hide/src/zeta.dovy", "import http.{Request}\n");
    write(dir, "hide/src/alpha.dovy", "pub import net.tls.{TlsConfig}\n");
    write(dir, "hide/src/json/thing.dovy", "pub value Thing(x: Int)\n");
    write(dir, "hide/src/json/thing_test.dovy", "import json.Thing\n");
    write(dir, "hide/src/orders/items/item.dovy", "import orders.Order\n");
    write(dir, "hide/src/orders/order.dovy", "import time\n");
    // Dependencies: two keys on one directory, one key used again for
    // another directory deeper down, which is renamed `util~2`.
    write(
        dir,
        "deps/app/dovy.toml",
        &manifest(
            "app",
            "\n[dependencies]\nutil = { path = \"../util\" }\nsame = { path = \"../util/\" }\nlib = { path = \"../lib\" }\n",
        ),
    );
    write(dir, "deps/app/src/main.dovy", "import util\nimport lib\nimport collections\nfun main() {}\n");
    write(dir, "deps/util/dovy.toml", &manifest("util", ""));
    write(dir, "deps/util/src/util.dovy", "pub fun help() {}\n");
    write(dir, "deps/lib/dovy.toml", &manifest("lib", "\n[dependencies]\nutil = { path = \"../other\" }\n"));
    write(dir, "deps/lib/src/lib.dovy", "import util\nimport math\n");
    write(dir, "deps/other/dovy.toml", &manifest("other", ""));
    write(dir, "deps/other/src/other.dovy", "import csv\n");
    // A lock file with an entry of a C library, kept as it is.
    write(
        dir,
        "deps/app/dovy.lock",
        "# Generated by `dovy`: the exact version of every dependency. Commit it.\n\n[[foreign]]\nkind     = \"c\"\nname     = \"zstd\"\nsource   = \"vcpkg\"\nversion  = \"1.5.6\"\n",
    );
    // A C library and a package without `main.dovy`.
    write(dir, "clib/dovy.toml", &manifest("clib", "\n[lib]\ntype = \"c\"\n"));
    write(dir, "clib/src/lib.dovy", "@Export\npub fun add(a: Int, b: Int): Int = a + b\n");
    write(dir, "pkgonly/dovy.toml", &manifest("pkgonly", ""));
    write(dir, "pkgonly/src/tools/tool.dovy", "pub fun tool() {}\n");
    // Errors.
    write(dir, "badpkg/dovy.toml", &manifest("badpkg", ""));
    write(dir, "badpkg/src/main.dovy", "fun main() {}\n");
    write(dir, "badpkg/src/Orders/o.dovy", "\n");
    write(dir, "nolib/dovy.toml", &manifest("nolib", "\n[lib]\ntype = \"python\"\n"));
    write(dir, "nolib/src/main.dovy", "fun main() {}\n");
    write(dir, "empty/dovy.toml", &manifest("empty", ""));
    write(dir, "clash/dovy.toml", &manifest("clash", "\n[dependencies]\nutil = { path = \"../deps/util\" }\n"));
    write(dir, "clash/src/main.dovy", "fun main() {}\n");
    write(dir, "clash/src/util/u.dovy", "\n");
    write(dir, "cycle/a/dovy.toml", &manifest("a", "\n[dependencies]\nb = { path = \"../b\" }\n"));
    write(dir, "cycle/a/src/main.dovy", "fun main() {}\n");
    write(dir, "cycle/b/dovy.toml", &manifest("b", "\n[dependencies]\nc = { path = \"../c\" }\n"));
    write(dir, "cycle/b/src/b.dovy", "\n");
    write(dir, "cycle/c/dovy.toml", &manifest("c", "\n[dependencies]\nb = { path = \"../b\" }\n"));
    write(dir, "cycle/c/src/c.dovy", "\n");
    write(dir, "missing/dovy.toml", &manifest("missing", "\n[dependencies]\ngone = { path = \"../nowhere\" }\n"));
    write(dir, "missing/src/main.dovy", "fun main() {}\n");
    write(dir, "badkey/dovy.toml", &manifest("badkey", "\n[dependencies]\nBad = { path = \"../deps/util\" }\n"));
    write(dir, "badkey/src/main.dovy", "fun main() {}\n");
    write(dir, "badlib/dovy.toml", &manifest("badlib", "\n[lib]\ntype = \"dynamic\"\n"));
    write(dir, "badlib/src/lib.dovy", "\n");
    write(dir, "noname/dovy.toml", "[package]\nversion = \"1.0.0\"\n");
    write(dir, "badversion/dovy.toml", &manifest("badversion", "").replace("0.1.0", "1.0"));
    write(
        dir,
        "both/dovy.toml",
        &manifest(
            "both",
            "\n[dependencies]\nu = { path = \"../deps/util\" }\n[dev-dependencies]\nu = { path = \"../deps/util\" }\n",
        ),
    );
    // Imports from other languages: a Protocol Buffers file with an
    // import, nested types, oneofs, maps and every kind of call, a missing
    // one, and one that does not parse.
    write(dir, "bind/proto/dovy.toml", &manifest("protoshop", ""));
    write(
        dir,
        "bind/proto/protos/shop.proto",
        r#"syntax = "proto3";
package shop.v1;
import "common.proto";
// c
message Order {
  string id = 1;
  repeated Line lines = 2;
  Status status = 3;
  map<string, int64> tags = 4;
  oneof payment { string card = 5; int64 cash = 6; Money money = 9; }
  optional int32 count = 7;
  repeated Status history = 8;
  map<int32, Line> byIndex = 10;
  Order parent = 11;
  message Line { string sku = 1; int32 quantity = 2 [packed = false]; repeated double prices = 3; }
  enum Status { STATUS_UNSPECIFIED = 0; STATUS_PLACED = 1; ALIAS = 1; }
}
service Shop { rpc Place (Order) returns (Order); rpc Watch (Order) returns (stream Order) {} rpc Upload (stream Order) returns (Order); rpc Chat (stream Order) returns (stream Order); }
"#,
    );
    write(
        dir,
        "bind/proto/protos/common.proto",
        r#"syntax = "proto3";
package shop.v1;
message Money { int64 cents = 1; string currency = 2; bytes raw = 3; }
enum Empty { EMPTY_NONE = 0; }
"#,
    );
    write(dir, "bind/proto/src/main.dovy", "import proto \"protos/shop.proto\"\nfun main() {}\n");
    write(dir, "bind/proto/src/more/more.dovy", "import proto \"protos/common.proto\" as money\n");
    write(dir, "bind/noproto/dovy.toml", &manifest("noproto", ""));
    write(dir, "bind/noproto/src/main.dovy", "import proto \"gone.proto\"\nfun main() {}\n");
    write(dir, "bind/badproto/dovy.toml", &manifest("badproto", ""));
    write(dir, "bind/badproto/x.proto", "syntax = \"proto3\";\nmessage X { int32 a = ; }\n");
    write(dir, "bind/badproto/src/main.dovy", "import proto \"x.proto\"\nfun main() {}\n");
    // OpenAPI documents, in YAML and in JSON, a Swagger 2.0 one, a
    // missing one and one that does not parse.
    write(dir, "bind/openapi/dovy.toml", &manifest("oashop", ""));
    write(
        dir,
        "bind/openapi/api/shop.yaml",
        r##"openapi: 3.0.3
info:
  title: Shop   API  # the shop
  version: "1.0"
  description: |
    Line one
    Line two
paths:
  /todos/{todo_id}:
    parameters:
      - name: todo_id
        in: path
        required: true
        schema: {type: integer}
      - $ref: '#/components/parameters/Trace'
    get:
      operationId: findTodo
      summary: >
        Finds a todo
        by id.
      responses:
        "200":
          description: ok
          content:
            application/json:
              schema:
                $ref: "#/components/schemas/Todo"
        "404":
          description: none
    delete:
      responses:
        "204": {description: gone}
        default:
          description: error
  /todos:
    get:
      parameters:
        - name: limit
          in: query
          schema:
            type: integer
            nullable: true
        - name: tags
          in: query
          required: true
          schema:
            type: array
            uniqueItems: true
            items: {type: string}
        - {name: X-Request-Id, in: header, schema: {type: string}}
        - name: match
          in: query
          schema: {type: string}
      responses:
        '200':
          content:
            application/json:
              schema:
                type: array
                items:
                  $ref: '#/components/schemas/Todo'
    post:
      operationId: create-todo
      requestBody:
        $ref: '#/components/requestBodies/NewTodo'
      responses:
        '201':
          content:
            application/json:
              schema:
                type: object
                properties:
                  id: {type: integer}
                  created_at: {type: string, format: date-time}
                required: [id]
        '500': {description: boom}
components:
  parameters:
    Trace:
      name: trace
      in: query
      schema: {type: boolean}
  requestBodies:
    NewTodo:
      content:
        application/vnd.api+json:
          schema:
            $ref: '#/components/schemas/NewTodo'
  schemas:
    Todo:
      description: A thing to do.
      type: object
      required: [id, title]
      properties:
        id:
          type: integer
        title:
          type: string
          description: "What to do"
        due_at: {type: string}
        done:
          type: [boolean, "null"]
        owner:
          $ref: '#/components/schemas/User'
        meta:
          type: object
          additionalProperties:
            type: number
        extra:
          type: object
        sub:
          type: object
          properties:
            note: {type: string}
        anyThing:
          anyOf:
            - type: string
            - type: "null"
        either:
          oneOf: [{type: string}, {type: integer}]
    NewTodo:
      type: object
      properties:
        title: {type: string}
    User:
      type: object
      properties:
        name: {type: string}
        friends:
          type: array
          items: {$ref: '#/components/schemas/User'}
    Status:
      type: string
      enum: [Open, Closed]
    lower_status:
      type: string
      enum: [open, closed]
    Ids:
      type: array
      items: {type: integer}
    Empty:
      type: object
    String:
      type: string
    Wrapped:
      allOf:
        - $ref: '#/components/schemas/User'
    Price:
      type: number
      format: 'double'
"##,
    );
    write(dir, "bind/openapi/src/main.dovy", "import openapi \"../api/shop.yaml\" as shop\nfun main() {}\n");
    write(dir, "bind/openapijson/dovy.toml", &manifest("oajson", ""));
    write(
        dir,
        "bind/openapijson/api.json",
        r##"{"openapi": "3.1.0", "info": {"title": "Té 😀", "version": "1"},
  "paths": {"/todos/{todo_id}": {"get": {"operationId": "findTodo",
    "parameters": [{"name": "todo_id", "in": "path", "required": true, "schema": {"type": "integer"}}],
    "responses": {"200": {"content": {"application/json": {"schema": {"$ref": "#/components/schemas/Todo"}}}}, "404": {"description": "none"}}}}},
  "components": {"schemas": {"Todo": {"type": "object", "required": ["id"], "properties": {"id": {"type": "integer"}, "due_at": {"type": "string"}, "$weird": {"type": "string"}}}}}}
"##,
    );
    write(dir, "bind/openapijson/src/main.dovy", "import openapi \"api.json\"\nfun main() {}\n");
    write(dir, "bind/swagger/dovy.toml", &manifest("swagger", ""));
    write(dir, "bind/swagger/api.yaml", "swagger: \"2.0\"\npaths: {}\n");
    write(dir, "bind/swagger/src/main.dovy", "import openapi \"api.yaml\"\nfun main() {}\n");
    write(dir, "bind/noopenapi/dovy.toml", &manifest("noopenapi", ""));
    write(dir, "bind/noopenapi/src/main.dovy", "import openapi \"gone.yaml\"\nfun main() {}\n");
    write(dir, "bind/badopenapi/dovy.toml", &manifest("badopenapi", ""));
    write(dir, "bind/badopenapi/api.yaml", "openapi: 3.1.0\ninfo:\n  title: x\n   bad: 1\n");
    write(dir, "bind/badopenapi/src/main.dovy", "import openapi \"api.yaml\"\nfun main() {}\n");
    // Python: `import py` with stubs (functions, classes, overloads,
    // tuples, a package and a stub-only package) and an extension module
    // whose `@Export` functions and values get their glue.
    write(
        dir,
        "bind/pyuse/dovy.toml",
        r##"[package]
name = "pyuse"
version = "0.1.0"
"##,
    );
    write(
        dir,
        "bind/pyuse/stubs/m.pyi",
        r##"import sys
from typing import overload

pi: float
e: Final = 2.7
names: list[str]
table: dict[str, list[float]]

def gcd(*integers: int) -> int: ...
def sqrt(x: float, /) -> float: ...
def isclose(
    a: float,
    b: float,
    *,
    rel_tol: float = 1e-09,
) -> bool: ...
@overload
def f(x: int) -> int: ...
@overload
def f(x: str) -> str: ...
def _hidden() -> None: ...
async def fetch(url: str) -> bytes: ...
def maybe(x: int | None = None, y: "str" = "a") -> Optional[int]: ...  # comment
def match(__a: int, b: tuple[int, str] = (1, "a")) -> None: ...
"##,
    );
    write(
        dir,
        "bind/pyuse/stubs/geo/__init__.pyi",
        r##"class Point:
    x: float
    y: float
    def __init__(self, x: float, y: float = 0.0) -> None: ...
    def norm(self) -> float: ...
    def moved(self, dx: float, dy: float) -> Point: ...
    @property
    def label(self) -> str: ...
    @staticmethod
    def parse(text: str) -> Point: ...
    @classmethod
    def polar(cls, r: float, a: float) -> Point: ...
    class Inner: ...

class Empty: ...

def origin() -> Point: ...
def divmod_(a: int, b: int) -> tuple[int, int]: ...
def pair() -> tuple[float, ...]: ...
"##,
    );
    write(
        dir,
        "bind/pyuse/stubs/numpy-stubs/linalg/__init__.pyi",
        r##"def inv(a: list[list[float]]) -> list[list[float]]: ...
"##,
    );
    write(
        dir,
        "bind/pyuse/src/main.dovy",
        r##"import py "m"
import py "geo" as g
import py "numpy.linalg" as la
import py "nostub"
fun main() {}
"##,
    );
    write(
        dir,
        "bind/pyext/dovy.toml",
        r##"[package]
name = "pyext"
version = "0.1.0"

[lib]
type = "python"
"##,
    );
    write(
        dir,
        "bind/pyext/src/lib.dovy",
        r##"@Export
pub value Point(x: f64, y: f64)

@Export("make_tags")
pub value Tags(names: List<String>, best: Point?)

@Export
pub fun add(a: Int, b: Int = 2, c: f64? = null): Int = a + b

@Export("norm")
pub fun normOf(p: Point): f64 = p.x

@Export
pub fun many(ps: List<Point>, scale: f64 = 1.0): List<Point> = ps

@Export
pub fun check(p: Point?): Result<Point?, String> = Ok(p)

@Export
pub fun nothing() {}

@Export
pub fun fails(): Result<Unit, String> = Ok(())
"##,
    );
    // C headers through clang, when it is installed: the system's, local
    // ones with enums, structs, macros and inline functions (whose shims
    // are compiled), and a missing one from a `[c-dependencies]` library
    // that is not installed, with its hint.
    let clang = std::process::Command::new("clang").arg("--version").output().is_ok_and(|o| o.status.success());
    if clang {
        write(
            dir,
            "bind/c/dovy.toml",
            &manifest("cbind", "\n[c-dependencies]\nzzz = { system = \"zzzlib\", header = \"zzz.h\" }\n"),
        );
        write(dir, "bind/c/include/c_import.h", include_str!("../../../../tests/conformance/run/c_import.h"));
        write(dir, "bind/c/include/c_inline.h", include_str!("../../../../tests/conformance/run/c_inline.h"));
        write(
            dir,
            "bind/c/src/main.dovy",
            "import c \"stdio.h\"\nimport c \"stdlib.h\"\nimport c \"string.h\"\nimport c \"include/c_import.h\" as local\nimport c \"include/c_inline.h\" as h\nfun main() {}\n",
        );
        write(dir, "bind/c/src/more/more.dovy", "import c \"stdio.h\"\n");
        write(
            dir,
            "bind/nolib/dovy.toml",
            &manifest("nolib", "\n[c-dependencies]\nzzz = { system = \"zzzlib\", header = \"zzz.h\" }\n"),
        );
        write(dir, "bind/nolib/src/main.dovy", "import c \"zzz.h\"\nfun main() {}\n");
    }
    // A C++ header through clang++, when it is installed: its classes and
    // functions, through shims compiled with it (chapter 15.6).
    let clangxx = std::process::Command::new("clang++").arg("--version").output().is_ok_and(|o| o.status.success());
    if clangxx {
        write(dir, "bind/cpp/dovy.toml", &manifest("cppbind", ""));
        write(dir, "bind/cpp/src/shapes.hpp", include_str!("../../../../tests/conformance/run/cpp_import.hpp"));
        write(dir, "bind/cpp/src/main.dovy", "import cpp \"shapes.hpp\" as shapes\nfun main() {}\n");
        // Enums, classes deriving from others, `std::shared_ptr` and
        // explicit instances of templates.
        write(dir, "bind/cpptypes/dovy.toml", &manifest("cpptypes", ""));
        write(dir, "bind/cpptypes/src/zoo.hpp", include_str!("../../../../tests/conformance/run/cpp_types.hpp"));
        write(dir, "bind/cpptypes/src/main.dovy", "import cpp \"zoo.hpp\" as zoo\nfun main() {}\n");
    }
    let mut list: Vec<String> = [
        "scripts/tool.dovy",
        "scripts/plain.dovy",
        "hide",
        "hide/src/orders",
        "deps/app",
        "clib",
        "pkgonly",
        "badpkg",
        "nolib",
        "empty",
        "clash",
        "cycle/a",
        "missing",
        "badkey",
        "badlib",
        "noname",
        "badversion",
        "both",
        "nothing/here",
        "bind/proto",
        "bind/noproto",
        "bind/badproto",
        "bind/openapi",
        "bind/openapijson",
        "bind/swagger",
        "bind/noopenapi",
        "bind/badopenapi",
        "bind/pyuse",
        "bind/pyext",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if clang {
        list.extend(["bind/c".to_string(), "bind/nolib".to_string()]);
    }
    if clangxx {
        list.push("bind/cpp".to_string());
        list.push("bind/cpptypes".to_string());
    }
    list
}

#[test]
fn dovyc_lays_out_the_units_of_dovy() {
    let dir = tempfile::tempdir().unwrap();
    // Without symbolic links in the path, which `dovy` resolves for path
    // dependencies and `dovyc` keeps.
    let base = std::fs::canonicalize(dir.path()).unwrap();
    // On Windows, without the `\\?\` of verbatim paths, which `Path`
    // does not split on `/`.
    let base = match base.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => base,
    };
    let exe = dovyc(&base);
    let work = base.join("repo");
    for part in ["src/packages", "src/compiler", "products/flow", "products/db", "products/ui", "tutorials"] {
        copy_tree(&root().join(part), &work.join(part));
    }
    std::fs::copy(root().join("dovy.toml"), work.join("dovy.toml")).unwrap();
    let mut projects = Vec::new();
    manifests(&work, &work, &mut projects);
    projects.sort();
    assert!(projects.len() >= 24, "only {} projects found", projects.len());
    projects.extend(fixtures(&work.join("fixtures")).into_iter().map(|p| format!("fixtures/{p}")));
    let scratch = base.join("out");
    let failures: Vec<String> = projects.iter().filter_map(|p| compare(&exe, &work, p, &scratch).err()).collect();
    assert!(failures.is_empty(), "{} of {} projects differ:\n{}", failures.len(), projects.len(), failures.join("\n"));
}

/// `dovyc` has the toolchain's version once, `TOOLCHAIN_VERSION` in
/// `driver/bill.dovy` (the bill, `dovyc lsp`'s `serverInfo` and the C build
/// cache keys read it), and it is the workspace version of Cargo.toml, the
/// `CARGO_PKG_VERSION` this compiler uses in the same places.
#[test]
fn dovyc_version_is_the_workspace_version() {
    let bill = std::fs::read_to_string(root().join("src/compiler/src/driver/bill.dovy")).unwrap();
    let line =
        bill.lines().find(|l| l.starts_with("pub const TOOLCHAIN_VERSION: String = ")).expect("TOOLCHAIN_VERSION");
    let version = line.rsplit('=').next().unwrap().trim().trim_matches('"');
    assert_eq!(
        version,
        env!("CARGO_PKG_VERSION"),
        "src/compiler/src/driver/bill.dovy: TOOLCHAIN_VERSION is not Cargo.toml's version"
    );
    for file in ["src/compiler/src/lsp.dovy", "src/compiler/src/driver/cbuild.dovy"] {
        let text = std::fs::read_to_string(root().join(file)).unwrap();
        assert!(text.contains("TOOLCHAIN_VERSION"), "{file} no longer reads TOOLCHAIN_VERSION");
    }
}

/// `dovy bind svd` writes the same package from both compilers (23.8): the
/// one recorded beside `chip.svd`, which `svd.rs` holds `dovy` to.
#[test]
fn dovyc_binds_a_chip_as_dovy_does() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("selfhost-svd");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dovyc(&dir);
    let board = root().join("tests/board");
    let out = Command::new(&exe)
        .args(["bind", "svd"])
        .arg(board.join("chip.svd"))
        .arg("-o")
        .arg(dir.join("chip"))
        .output()
        .expect("runs dovyc");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let made = std::fs::read_to_string(dir.join("chip/chip.dovy")).unwrap();
    assert_eq!(made, std::fs::read_to_string(board.join("chip.dovy.expected")).unwrap());
}

/// A `freestanding` project (23.8) has no heap and no tasks: both compilers
/// hold its `main` to that, naming the path, and leave its tests alone.
#[test]
fn both_compilers_hold_a_freestanding_program_to_it() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("selfhost-freestanding");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let exe = dovyc(&dir);
    // On Windows without the `\\?\` of verbatim paths, which take no `/`.
    let top = root().canonicalize().unwrap();
    let top = top.to_str().and_then(|s| s.strip_prefix(r"\\?\")).map(PathBuf::from).unwrap_or(top);
    let toml = |runtime: &str, rest: &str| {
        format!("[package]\nname = \"bare\"\nversion = \"0.1.0\"\n\n[profile]\nruntime = \"{runtime}\"\n{rest}")
    };
    let board = |rest: &str| toml("freestanding", &format!("\n[target.thumbv7em-none]\nchip = \"stm32f405\"\n{rest}"));
    let bare = std::fs::read_to_string(top.join("tests/board/bare.dovy")).unwrap();
    let list = "fun main() {\n    print([1, 2].count)\n}\n";
    let tests = "fun main() {}\n\ntest \"with a heap\" {\n    sleep(1ms)\n    assert([1, 2].count == 2)\n}\n";
    for (toml, source, says) in [
        (board("stack = \"8 KB\"\n"), bare.as_str(), ""),
        (board(""), "fun main() {\n    sleep(1ms)\n}\n", "has no tasks, but `main` may park: main → `sleep`"),
        (board(""), list, "has no heap, but `main` may allocate: main → "),
        (board(""), tests, ""),
        (toml("embedded", ""), list, ""),
        (toml("board", ""), list, "[profile] runtime = \"board\": write \"hosted\""),
        (board("stack = \"3 B\"\n"), list, "stack = \"3 B\": write a multiple of 1 KB up to 1024 KB"),
    ] {
        std::fs::write(dir.join("dovy.toml"), &toml).unwrap();
        std::fs::write(dir.join("src/main.dovy"), source).unwrap();
        let said = |mut c: Command| {
            let o = c.arg(".").current_dir(&dir).env("NO_COLOR", "1").output().expect("the compiler runs");
            (o.status.success(), String::from_utf8_lossy(&o.stderr).into_owned())
        };
        let mut rust = Command::new(env!("CARGO_BIN_EXE_dovy"));
        rust.arg("check");
        let mut own = Command::new(&exe);
        own.args(["check", "--std"])
            .arg(top.join("src/std"))
            .arg("--prelude")
            .arg(top.join("src/compiler-rs/dovy_hir/src"));
        let got = said(rust);
        assert!(got.0 == says.is_empty() && got.1.contains(says), "{toml}{source}\n{}", got.1);
        assert_eq!(got, said(own), "dovy, then dovyc:\n{toml}{source}");
    }
}

/// `dovyc` reads the standard library's files from `src/std/` in the order
/// `dovy` lists them, which is the order a unit holds them in.
#[test]
fn dovyc_lists_the_standard_library_as_dovy_does() {
    let quoted = |text: &str, start: &str, end: &str| -> Vec<(String, String)> {
        let from = text.find(start).expect("the list starts");
        let body = &text[from..from + text[from..].find(end).expect("the list ends")];
        let strings: Vec<&str> = body.split('"').skip(1).step_by(2).collect();
        strings.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0].to_string(), c[1].to_string())).collect()
    };
    let rust = std::fs::read_to_string(root().join("src/compiler-rs/dovy_cli/src/stdlib.rs")).unwrap();
    let dovy = std::fs::read_to_string(root().join("src/compiler/src/driver/stdlib.dovy")).unwrap();
    // In stdlib.rs every entry is (package, path, include_str!("...")).
    let rust_body = &rust[rust.find("const FILES").unwrap()..];
    let rust_body = &rust_body[..rust_body.find("];").unwrap()];
    let mut rust_list = Vec::new();
    for entry in rust_body.split('(').skip(1) {
        let s: Vec<&str> = entry.split('"').skip(1).step_by(2).collect();
        if s.len() >= 2 && !entry.trim_start().starts_with('"') {
            continue;
        }
        if s.len() >= 2 {
            rust_list.push((s[0].to_string(), s[1].to_string()));
        }
    }
    let dovy_list = quoted(&dovy, "STD_FILES", "\n]");
    assert!(rust_list.len() > 100, "only {} files read from stdlib.rs", rust_list.len());
    assert_eq!(
        rust_list, dovy_list,
        "src/compiler/src/driver/stdlib.dovy lists other files than src/compiler-rs/dovy_cli/src/stdlib.rs"
    );
}

/// Run `git` in `dir`, failing the test when it fails.
fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main", "-c", "tag.gpgSign=false"])
        .args(["-c", "commit.gpgSign=false"])
        .args(args)
        .output()
        .expect("runs git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repository at `dir` with one commit per `(manifest version, tag)`,
/// each tag annotated, and `deps` in every manifest.
fn tagged_repo(dir: &Path, name: &str, deps: &str, versions: &[(&str, &str)]) {
    std::fs::create_dir_all(dir.join("src")).unwrap();
    git_in(dir, &["init", "-q"]);
    for (version, tag) in versions {
        write(dir, "dovy.toml", &format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\n{deps}"));
        write(dir, "src/main.dovy", &format!("pub fun hello(): String = \"{name} {version}\"\n"));
        git_in(dir, &["add", "-A"]);
        git_in(dir, &["commit", "-q", "-m", version]);
        git_in(dir, &["tag", "-a", tag, "-m", tag]);
    }
}

/// What one run of `dovy unit` or `dovyc unit` gave: success, its error
/// and warning lines, the lock file and the layout, with its home
/// replaced by `HOME`.
fn resolved(cmd: &mut Command, app: &Path, home: &Path, out: &Path) -> (bool, String, String, String) {
    let run = cmd.current_dir(app).env("PWD", app).env("DOVY_HOME", home).output().expect("runs");
    let text = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    let said: Vec<&str> = text.lines().filter(|l| l.starts_with("error: ") || l.starts_with("warning: ")).collect();
    let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap_or_default();
    let layout = std::fs::read_to_string(out.join("layout.txt")).unwrap_or_default();
    let home = home.to_string_lossy().to_string();
    (run.status.success(), said.join("\n"), lock, layout.replace(&home, "HOME"))
}

/// A workspace keeps one lock file, at its root, for all its members
/// (chapter 12.6), and `dovyc` keeps it as `dovy` does: a package that
/// several members depend on has one version wherever their requirements
/// allow, it moves only when asked and as far as the others allow, what
/// no member uses any more leaves, the members' older lock files are the
/// starting point of the first one, and members whose requirements
/// exclude each other each keep a version. The tests of several members
/// are built at once and run one member after the other.
#[test]
fn dovyc_keeps_one_lock_file_for_a_workspace_as_dovy_does() {
    if cfg!(windows) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built = Command::new(&rust).args(["build", "plain.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    // A library with two versions.
    let lib = base.join("lib");
    std::fs::create_dir_all(lib.join("src")).unwrap();
    git_in(&lib, &["init", "-q"]);
    for (version, ten) in [("1.0.0", 10), ("1.1.0", 11)] {
        write(&lib, "dovy.toml", &format!("[package]\nname = \"nums\"\nversion = \"{version}\"\n"));
        write(&lib, "src/lib.dovy", &format!("pub fun ten(): Int = {ten}\n"));
        git_in(&lib, &["add", "-A"]);
        git_in(&lib, &["commit", "-q", "-m", version]);
        git_in(&lib, &["tag", "-a", &format!("v{version}"), "-m", version]);
    }
    let first = git_in(&lib, &["rev-parse", "v1.0.0^{commit}"]);
    let url = format!("file://{}", lib.display());
    // What each member asks of the library, `None` for nothing.
    let asks = |hello: Option<&str>, solo: Option<&str>| {
        for who in ["rust", "dovy"] {
            let ws = base.join(who).join("ws");
            let nums = |v: Option<&str>| match v {
                Some(v) => format!("nums = {{ git = \"{url}\", version = \"{v}\" }}\n"),
                None => String::new(),
            };
            let main = |v: Option<&str>| match v {
                Some(_) => "import nums.ten\n\nfun main() {\n    print(ten())\n}\n",
                None => "fun main() {\n    print(0)\n}\n",
            };
            write(&ws, "dovy.toml", "[workspace]\nmembers = [\"packages/*\", \"apps/*\"]\n");
            write(&ws, "packages/util/dovy.toml", "[package]\nname = \"util\"\n");
            write(&ws, "packages/util/src/lib.dovy", "pub fun twice(x: Int): Int = x * 2\n");
            write(
                &ws,
                "apps/hello/dovy.toml",
                &format!(
                    "[package]\nname = \"hello\"\n\n[dependencies]\nutil = {{ path = \"../../packages/util\" }}\n{}",
                    nums(hello)
                ),
            );
            write(&ws, "apps/hello/src/main.dovy", main(hello));
            write(&ws, "apps/solo/dovy.toml", &format!("[package]\nname = \"solo\"\n\n[dependencies]\n{}", nums(solo)));
            write(&ws, "apps/solo/src/main.dovy", main(solo));
        }
    };
    let run = |who: &str, member: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let at = base.join(who);
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        let dir = at.join("ws").join(member);
        let out = cmd
            .args(args)
            .current_dir(&dir)
            .env("PWD", &dir)
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", at.join("home"))
            .output()
            .expect("runs");
        let shown = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(&at.display().to_string(), "ROOT");
        (out.status.code(), shown(&out.stdout), shown(&out.stderr))
    };
    // Both compilers answer alike and leave the same lock file: what
    // they said, and the versions of the library the file holds.
    let same = |member: &str, args: &[&str]| -> (String, Vec<String>) {
        let (a, b) = (run("rust", member, args), run("dovy", member, args));
        assert_eq!(a, b, "{member} {args:?}: `dovy` (left) and `dovyc` (right) differ");
        assert_eq!(b.0, Some(0), "{member} {args:?}: {}", b.2);
        let lock = |who: &str| std::fs::read_to_string(base.join(who).join("ws/dovy.lock")).unwrap();
        let text = lock("dovy");
        assert_eq!(lock("rust"), text, "{member} {args:?}: the lock files of `dovy` (left) and `dovyc` (right)");
        assert!(text.contains("source   = \"path+packages/util\""), "{text}");
        for who in ["rust", "dovy"] {
            for own in ["apps/solo/dovy.lock", "packages/util/dovy.lock"] {
                assert!(!base.join(who).join("ws").join(own).exists(), "{who} wrote {own}");
            }
        }
        let versions = text
            .split("[[package]]")
            .filter(|entry| entry.contains("name     = \"nums\""))
            .flat_map(|entry| entry.lines().filter_map(|l| l.strip_prefix("version  = ")))
            .map(|v| v.trim_matches('"').to_string())
            .collect();
        (b.2, versions)
    };
    let prints = |member: &str, expected: &str| {
        for who in ["rust", "dovy"] {
            let (code, out, err) = run(who, member, &["run"]);
            assert_eq!((code, out.as_str()), (Some(0), expected), "{who} {member}: {err}");
        }
    };

    // One member alone settles the file for all: the version that every
    // member accepts, not the newest its own requirement allows.
    asks(Some("=1.0.0"), Some("1"));
    let (_, versions) = same("apps/solo", &["check"]);
    assert_eq!(versions, ["1.0.0"]);
    // All members at once, from the root.
    let (said, versions) = same("", &["build", "--jobs", "3"]);
    assert_eq!(versions, ["1.0.0"]);
    assert!(said.ends_with("Built ROOT/ws/apps/solo/target/dev/solo\n"), "{said}");
    prints("apps/solo", "10\n");
    // A requirement that widens moves nothing; `dovy update` does.
    asks(Some("1"), Some("1"));
    let (_, versions) = same("", &["build"]);
    assert_eq!(versions, ["1.0.0"]);
    let (_, versions) = same("apps/solo", &["update"]);
    assert_eq!(versions, ["1.1.0"]);
    prints("apps/hello", "11\n");
    // A member that now excludes the locked version brings all to one
    // they accept, and an update elsewhere stays within it.
    asks(Some("=1.0.0"), Some("1"));
    let (_, versions) = same("apps/hello", &["build"]);
    assert_eq!(versions, ["1.0.0"]);
    let (_, versions) = same("apps/solo", &["update"]);
    assert_eq!(versions, ["1.0.0"]);
    prints("apps/solo", "10\n");
    // Requirements that exclude each other: each keeps a version.
    asks(Some("=1.0.0"), Some("=1.1.0"));
    let (_, versions) = same("", &["build", "-j", "1"]);
    assert_eq!(versions, ["1.0.0", "1.1.0"]);
    prints("apps/hello", "10\n");
    prints("apps/solo", "11\n");
    // What no member depends on any more leaves the file.
    asks(None, None);
    let (_, versions) = same("apps/hello", &["build"]);
    assert!(versions.is_empty(), "{versions:?}");
    // A workspace whose members had lock files of their own starts from
    // what they pin, and says once, before anything else, that they are
    // no longer read.
    asks(Some("1"), Some("1"));
    for who in ["rust", "dovy"] {
        let ws = base.join(who).join("ws");
        std::fs::remove_file(ws.join("dovy.lock")).unwrap();
        write(
            &ws,
            "apps/hello/dovy.lock",
            &format!(
                "[[package]]\nname     = \"nums\"\nsource   = \"git+{url}\"\nversion  = \"1.0.0\"\ntag      = \"v1.0.0\"\ncommit   = \"{first}\"\n"
            ),
        );
    }
    let (said, versions) = same("", &["build", "--jobs", "3"]);
    assert_eq!(versions, ["1.0.0"]);
    assert!(
        said.starts_with("note: the workspace now keeps one lock file, ROOT/ws/dovy.lock; its members' own are no longer read and can be removed: apps/hello/dovy.lock\n"),
        "{said}"
    );
    let (said, _) = same("", &["build"]);
    assert!(!said.contains("note:"), "{said}");

    // The tests of several members are built at once and run one member
    // after the other, in the members' order whichever was built first:
    // the output is that of one member at a time, and no two members'
    // tests ever run together.
    for who in ["rust", "dovy"] {
        let ws = base.join(who).join("ws");
        let turns = ws.join("turns");
        for (member, sum) in [("packages/util", 2), ("apps/hello", 3), ("apps/solo", 2)] {
            let name = member.rsplit('/').next().unwrap();
            let note = |what: &str| {
                format!(
                    "    let _ = fs.File.append(\"{}\").orFail(\"opens\").writeLine(\"{name} {what}\")\n",
                    turns.display()
                )
            };
            write(
                &ws,
                &format!("{member}/src/turn_test.dovy"),
                &format!(
                    "import fs\n\ntest \"{name} takes its turn\" {{\n{}    sleep(300ms)\n{}    assert 1 + 1 == {sum}\n}}\n",
                    note("in"),
                    note("out")
                ),
            );
        }
    }
    let timeless = |text: &str| -> String {
        let mut out = String::new();
        for line in text.lines() {
            let line = match line.rfind("; ") {
                Some(at) if line.starts_with("test result: ") => &line[..at],
                _ => line,
            };
            let line = match (line.find(".dovy, "), line.ends_with(" ms)")) {
                (Some(at), true) => &line[..at],
                _ => line,
            };
            out.push_str(line);
            out.push('\n');
        }
        out
    };
    let mut seen = Vec::new();
    for args in [&["test", "--jobs", "1"][..], &["test"], &["test", "--no-run"], &["test", "-p", "util"]] {
        for who in ["rust", "dovy"] {
            let _ = std::fs::remove_file(base.join(who).join("ws/turns"));
            let (code, out, err) = run(who, "", args);
            let turns = std::fs::read_to_string(base.join(who).join("ws/turns")).unwrap_or_default();
            seen.push((code, timeless(&out), timeless(&err), turns));
        }
        let (rust, dovy) = (&seen[seen.len() - 2], &seen[seen.len() - 1]);
        assert_eq!(rust, dovy, "{args:?}: `dovy` (left) and `dovyc` (right) differ");
    }
    // One at a time and at once say the same, and fail alike.
    assert_eq!(seen[1], seen[3]);
    let (code, out, err, turns) = &seen[3];
    assert_eq!(*code, Some(1), "{err}");
    assert_eq!(
        turns, "util in\nutil out\nhello in\nhello out\nsolo in\nsolo out\n",
        "the members' tests ran together, or not in the members' order"
    );
    let said = format!("{out}{err}");
    for line in [
        "Testing ROOT/ws/packages/util",
        "Testing ROOT/ws/apps/hello",
        "FAIL test \"hello takes its turn\" (apps/hello/src/turn_test",
        "test result: FAILED. 0 passed, 1 failed",
        "test result: ok. 1 passed, 0 failed",
    ] {
        assert!(said.contains(line), "no `{line}` in:\n{said}");
    }
    assert_eq!(seen[5].0, Some(0), "{}", seen[5].2);
    assert_eq!(seen[5].3, "", "`--no-run` ran tests");
    assert_eq!(seen[7].0, Some(0), "{}", seen[7].2);
}

/// Requirements the lock file does not pin yet are resolved as `dovy`
/// resolves them: version tags listed and the newest that fits taken,
/// ranges, pre-releases, tags, branches and abbreviated commits, conflicts
/// explained, earlier choices undone when a later package rejects them,
/// packages in a directory of a repository, and the registry's index
/// (published versions only, yanked ones left out, named registries);
/// then the same projects again from the lock files written, with empty
/// caches, and with a lock file whose tag moved or whose checksum is wrong.
#[test]
fn dovyc_resolves_git_and_registry_dependencies_as_dovy_does() {
    if cfg!(windows) || Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let url = |name: &str| format!("file://{}", base.join(name).display());
    let lib = base.join("lib");
    tagged_repo(
        &lib,
        "lib",
        "",
        &[
            ("0.1.0", "v0.1.0"),
            ("0.2.0", "v0.2.0"),
            ("0.2.1", "v0.2.1"),
            ("0.2.9", "v0.3.0"),
            ("1.0.0", "v1.0.0"),
            ("1.1.0-beta.1", "v1.1.0-beta.1"),
        ],
    );
    write(&lib, "src/main.dovy", "pub fun hello(): String = \"tip\"\n");
    git_in(&lib, &["commit", "-q", "-am", "tip"]);
    let commit_of = |tag: &str| git_in(&lib, &["rev-parse", &format!("{tag}^{{commit}}")]);
    let older = git_in(&lib, &["rev-parse", "HEAD~3"]);
    tagged_repo(
        &base.join("pin"),
        "pin",
        &format!("[dependencies]\nlib = {{ git = \"{}\", version = \"=0.2.0\" }}\n", url("lib")),
        &[("1.0.0", "v1.0.0")],
    );
    let mono = base.join("mono");
    std::fs::create_dir_all(&mono).unwrap();
    git_in(&mono, &["init", "-q"]);
    write(&mono, "packages/core/dovy.toml", "[package]\nname = \"core\"\nversion = \"1.2.0\"\n");
    write(&mono, "packages/core/src/main.dovy", "pub fun c(): Int = 1\n");
    write(&mono, "packages/other/dovy.toml", "[package]\nname = \"other\"\nversion = \"2.0.0\"\n");
    write(&mono, "packages/other/src/main.dovy", "pub fun o(): Int = 2\n");
    write(&mono, "README", "mono\n");
    git_in(&mono, &["add", "-A"]);
    git_in(&mono, &["commit", "-q", "-m", "core"]);
    git_in(&mono, &["tag", "packages/core/v1.2.0"]);
    git_in(&mono, &["tag", "packages/other/v2.0.0"]);
    // The registry's index: 0.2.0 and 0.2.1 published, 1.0.0 yanked.
    let index = base.join("index");
    std::fs::create_dir_all(&index).unwrap();
    git_in(&index, &["init", "-q"]);
    let scratch = base.join("sums");
    for (version, yanked) in [("0.2.0", false), ("0.2.1", false), ("1.0.0", true)] {
        // The checksum, as `dovy` computes it.
        let app = scratch.join(version);
        write(
            &app,
            "dovy.toml",
            &format!(
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nlib = {{ git = \"{}\", version = \"={version}\" }}\n",
                url("lib")
            ),
        );
        write(&app, "src/main.dovy", "fun main() {\n}\n");
        let mut rust = Command::new(env!("CARGO_BIN_EXE_dovy"));
        rust.arg("unit").arg(&app).arg(app.join("out"));
        resolved(&mut rust, &app, &scratch.join("home"), &app.join("out"));
        let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
        let sum = lock.lines().find(|l| l.starts_with("checksum")).unwrap().split('"').nth(1).unwrap().to_string();
        write(
            &index,
            &format!("packages/li/lib/{version}.toml"),
            &format!(
                "name = \"lib\"\nversion = \"{version}\"\nrepository = \"{}\"\ntag = \"v{version}\"\ncommit = \"{}\"\nchecksum = \"{sum}\"\n{}",
                url("lib"),
                commit_of(&format!("v{version}")),
                if yanked { "yanked = true\n" } else { "" }
            ),
        );
    }
    git_in(&index, &["add", "-A"]);
    git_in(&index, &["commit", "-q", "-m", "index"]);
    let lib_url = url("lib");
    let cases: Vec<(&str, String)> = vec![
        ("minor", format!("lib = {{ git = \"{lib_url}\", version = \"0.2\" }}")),
        ("newest", format!("lib = {{ git = \"{lib_url}\" }}")),
        ("range", format!("lib = {{ git = \"{lib_url}\", version = \">=0.2.0, <1.0.0\" }}")),
        ("major", format!("lib = {{ git = \"{lib_url}\", version = \"1\" }}")),
        ("pre", format!("lib = {{ git = \"{lib_url}\", version = \"1.1.0-beta.1\" }}")),
        ("wrong-manifest", format!("lib = {{ git = \"{lib_url}\", version = \"0.3\" }}")),
        ("no-match", format!("lib = {{ git = \"{lib_url}\", version = \"5\" }}")),
        ("tag", format!("lib = {{ git = \"{lib_url}\", tag = \"v0.1.0\" }}")),
        ("branch", format!("lib = {{ git = \"{lib_url}\", branch = \"main\" }}")),
        ("rev", format!("lib = {{ git = \"{lib_url}\", rev = \"{}\" }}", &older[..10])),
        ("no-branch", format!("lib = {{ git = \"{lib_url}\", branch = \"gone\" }}")),
        (
            "conflict",
            format!(
                "pin = {{ git = \"{}\", version = \"1\" }}\nlib = {{ git = \"{lib_url}\", version = \"0.2.1\" }}",
                url("pin")
            ),
        ),
        (
            "backtrack",
            format!(
                "pin = {{ git = \"{}\", version = \"1\" }}\nlib = {{ git = \"{lib_url}\", version = \">=0.1.0, <0.3.0\" }}",
                url("pin")
            ),
        ),
        ("dir", format!("core = {{ git = \"{}\", dir = \"packages/core\", version = \"1\" }}", url("mono"))),
        // Two packages of one repository, with versions of their own.
        (
            "dirs",
            format!(
                "core = {{ git = \"{0}\", dir = \"packages/core\", version = \"1\" }}\nother = {{ git = \"{0}\", dir = \"packages/other\", version = \"2\" }}",
                url("mono")
            ),
        ),
        ("registry", "lib = \"0.2\"".to_string()),
        ("registry-yanked", "lib = \"1\"".to_string()),
        ("registry-missing", "nothere = \"1\"".to_string()),
        ("registry-named", "lib = { registry = \"acme\", version = \"0.2\" }".to_string()),
        ("registry-unknown", "lib = { registry = \"zzz\", version = \"0.2\" }".to_string()),
    ];
    let mut failures = Vec::new();
    let mut resolved_ok = 0;
    let mut check = |name: &str, manifest: &str, lock: Option<&str>| {
        let mut results = Vec::new();
        for who in ["rust", "dovy"] {
            let app = base.join("apps").join(format!("{name}-{who}"));
            let _ = std::fs::remove_dir_all(&app);
            write(&app, "dovy.toml", manifest);
            write(&app, "src/main.dovy", "fun main() {\n    print(\"x\")\n}\n");
            if let Some(l) = lock {
                write(&app, "dovy.lock", l);
            }
            let home = base.join("homes").join(format!("{name}-{who}"));
            let _ = std::fs::remove_dir_all(&home);
            let out = app.join("out");
            let mut cmd = if who == "rust" {
                let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
                c.arg("unit").arg(&app).arg(&out);
                c
            } else {
                let mut c = Command::new(&exe);
                c.arg("unit").arg(root().join("src/std")).arg(&app).arg(&out);
                c
            };
            cmd.env("DOVY_REGISTRY", url("index"));
            results.push(resolved(&mut cmd, &app, &home, &out));
        }
        if results[0] != results[1] {
            failures.push(format!("{name}:\n  rust: {:?}\n  dovy: {:?}", results[0], results[1]));
        }
        if results[0].0 && !results[0].2.is_empty() {
            resolved_ok += 1;
        }
        results.swap_remove(0)
    };
    for (name, deps) in &cases {
        let extra = if *name == "registry-named" {
            format!("[registries]\nacme = \"{}\"\n", url("index"))
        } else {
            String::new()
        };
        let manifest = format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n{extra}[dependencies]\n{deps}\n");
        let (ok, _, lock, _) = check(name, &manifest, None);
        assert!(ok || *name != "dirs", "two packages of one repository do not resolve");
        if ok && !lock.is_empty() {
            // From the lock file just written, with an empty cache.
            check(&format!("{name}-locked"), &manifest, Some(&lock));
            if *name == "minor" {
                let other = |hex: &str| format!("{}{}", if hex.starts_with('0') { '1' } else { '0' }, &hex[1..]);
                let tag = commit_of("v0.2.1");
                let moved = lock.replace(&tag, &other(&tag));
                check("moved-tag", &manifest, Some(&moved));
                let sum = lock.split("sha256:").nth(1).unwrap()[..64].to_string();
                let bad = lock.replace(&sum, &other(&sum));
                check("wrong-checksum", &manifest, Some(&bad));
            }
        }
    }
    assert!(failures.is_empty(), "{} cases differ:\n{}", failures.len(), failures.join("\n"));
    assert!(resolved_ok >= 20, "only {resolved_ok} cases resolved");
}

/// `dovyc update` moves packages as `dovy update` does (all of them, or
/// the named ones; version requirements to the newest tag that fits,
/// branches to their tip), says the same, and writes the same lock file;
/// and `--offline` gives the same answers from the cache, or the same
/// refusal without it.
#[test]
fn dovyc_updates_and_works_offline_as_dovy_does() {
    if cfg!(windows) || Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let url = |name: &str| format!("file://{}", base.join(name).display());
    let lib = base.join("lib");
    tagged_repo(&lib, "lib", "", &[("0.2.0", "v0.2.0")]);
    let tip = base.join("tip");
    tagged_repo(&tip, "tip", "", &[("1.0.0", "v1.0.0")]);
    // The runtime library `dovy build` writes beside its objects, for
    // `dovyc build` to link with.
    let hello = base.join("runtime");
    write(&hello, "hello.dovy", "fun main() {\n    print(\"hello\")\n}\n");
    let built =
        Command::new(env!("CARGO_BIN_EXE_dovy")).args(["build", "hello.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let runtime = hello.join(".dovy-build");
    let manifest = format!(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nlib = {{ git = \"{}\", version = \"0.2\" }}\ntip = {{ git = \"{}\", branch = \"main\" }}\n",
        url("lib"),
        url("tip")
    );
    for who in ["rust", "dovy"] {
        let app = base.join(format!("app-{who}"));
        write(&app, "dovy.toml", &manifest);
        write(&app, "src/main.dovy", "fun main() {\n    print(\"x\")\n}\n");
    }
    // One step by both compilers: what each said and the lock it left.
    let step = |what: &str, rust_args: &[&str], dovy_args: &[&str], fresh_home: bool| -> (bool, String, String) {
        let mut results = Vec::new();
        for who in ["rust", "dovy"] {
            let app = base.join(format!("app-{who}"));
            let home = base.join(format!("home-{who}{}", if fresh_home { "-empty" } else { "" }));
            let mut cmd = if who == "rust" {
                let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
                c.args(rust_args);
                c
            } else {
                let mut c = Command::new(&exe);
                c.args(dovy_args)
                    .env("DOVY_STD", root().join("src/std"))
                    .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                    .env("DOVY_RUNTIME_DIR", &runtime);
                c
            };
            let run = cmd.current_dir(&app).env("PWD", &app).env("DOVY_HOME", &home).output().expect("runs");
            let text = String::from_utf8_lossy(&run.stderr).to_string();
            let said: Vec<&str> = text
                .lines()
                .filter(|l| ["error: ", "warning: ", "Updated ", "Added "].iter().any(|p| l.starts_with(p)))
                .collect();
            let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap_or_default();
            results.push((run.status.success(), said.join("\n"), lock));
        }
        assert_eq!(results[0], results[1], "{what}: `dovy` (left) and `dovyc` (right) differ");
        results.pop().unwrap()
    };
    // Nothing locked yet: an update adds both.
    let first = step("first update", &["update"], &["update"], false);
    assert!(first.0 && first.1.contains("Added lib 0.2.0") && first.1.contains("Added tip "), "{first:?}");
    // Both repositories move.
    for (repo, name, version) in [(&lib, "lib", "0.2.1"), (&tip, "tip", "1.0.1")] {
        write(repo, "dovy.toml", &format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\n"));
        git_in(repo, &["commit", "-q", "-am", version]);
        git_in(repo, &["tag", "-a", &format!("v{version}"), "-m", version]);
    }
    // Offline, an update has only what the cache holds.
    step("offline update", &["--offline", "update"], &["update", "--offline"], false);
    // One package by name: the other stays.
    let one = step("update tip", &["update", "tip"], &["update", "tip"], false);
    assert!(one.0 && one.1.contains("Updated tip ") && !one.1.contains("lib"), "{one:?}");
    assert!(one.2.contains("tag      = \"v0.2.0\""), "{one:?}");
    // All of them.
    let all = step("update", &["update"], &["update"], false);
    assert!(all.0 && all.1.contains("Updated lib 0.2.0 -> 0.2.1"), "{all:?}");
    // Nothing left to move.
    let none = step("update again", &["update"], &["update"], false);
    assert!(none.0 && none.1.is_empty(), "{none:?}");
    // An offline build finds everything in the cache, and without the
    // cache it is refused as `dovy` refuses it.
    let offline = step(
        "offline build",
        &["--offline", "build", "-o", "app.out"],
        &["build", ".", "--offline", "-o", "app.out"],
        false,
    );
    assert!(offline.0, "{offline:?}");
    // A build from the cache keeps the commits of branches in the lock.
    assert_eq!(offline.2, none.2, "an offline build changed the lock file");
    let refused = step(
        "offline build without a cache",
        &["--offline", "build", "-o", "app.out"],
        &["build", ".", "--offline", "-o", "app.out"],
        true,
    );
    assert!(!refused.0 && refused.1.contains("offline"), "{refused:?}");
}

/// A program that takes two names from `learn` and one from scikit-learn.
const SCIENCE: &str = r#"import py "sklearn" as sk
import tensor.{tensor}

fun main() {
    let kinds = tensor([0.0, 1.0], [2])
    let groups = sk.KMeans(nClusters = 2)
    groups.fit(tensor([0.0, 5.0], [2, 1]))
    print(sk.accuracy_score(kinds, kinds))
    print(sk.SVC)
}
"#;

/// `run`, `new`, `tree`, `why` and `targets` say and do the same in
/// both compilers.
#[test]
fn dovyc_runs_creates_and_describes_projects_as_dovy_does() {
    if cfg!(windows) || Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let url = |name: &str| format!("file://{}", base.join(name).display());
    tagged_repo(&base.join("lib"), "lib", "", &[("0.2.0", "v0.2.0")]);
    tagged_repo(&base.join("tip"), "tip", "", &[("1.0.0", "v1.0.0")]);
    let hello = base.join("runtime");
    write(&hello, "hello.dovy", "fun main() {\n    print(\"hello\")\n}\n");
    let built =
        Command::new(env!("CARGO_BIN_EXE_dovy")).args(["build", "hello.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let runtime = hello.join(".dovy-build");
    // A project with a tagged package, a branch and a package beside it
    // that needs the tagged one too.
    let app = base.join("app");
    write(
        &app,
        "dovy.toml",
        &format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nlib = {{ git = \"{}\", version = \"0.2\" }}\ntip = {{ git = \"{}\", branch = \"main\" }}\nnear = {{ path = \"../near\" }}\n",
            url("lib"),
            url("tip")
        ),
    );
    write(
        &app,
        "src/main.dovy",
        "fun main(args: List<String>): Int {\n    print(\"app $args\")\n    printError(\"said\")\n    return args.count\n}\n",
    );
    write(
        &base.join("near"),
        "dovy.toml",
        &format!(
            "[package]\nname = \"near\"\nversion = \"0.1.0\"\n[dependencies]\nlib = {{ git = \"{}\", version = \"0.2\" }}\n",
            url("lib")
        ),
    );
    write(&base.join("near"), "src/near.dovy", "pub fun near(): Int = 1\n");
    write(&base, "one.dovy", "fun main(args: List<String>): Int {\n    print(\"one $args\")\n    return 4\n}\n");
    write(&base, "broken.dovy", "fun main() {\n    print(nothing)\n}\n");
    std::fs::create_dir_all(base.join("made-rust")).unwrap();
    std::fs::create_dir_all(base.join("made-dovy")).unwrap();
    let home = base.join("home");
    // What a command gave: its status, standard output and standard
    // error without the lines of a build's progress.
    let step = |cwd: [&Path; 2], args: &[&str]| -> (Option<i32>, String, String) {
        let mut results = Vec::new();
        for (who, at) in ["rust", "dovy"].iter().zip(cwd) {
            let mut cmd = if *who == "rust" {
                Command::new(env!("CARGO_BIN_EXE_dovy"))
            } else {
                let mut c = Command::new(&exe);
                c.env("DOVY_STD", root().join("src/std"))
                    .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                    .env("DOVY_RUNTIME_DIR", &runtime);
                c
            };
            let run = cmd
                .args(args)
                .current_dir(at)
                .env("PWD", at)
                .env("DOVY_HOME", &home)
                .env("NO_COLOR", "1")
                .env_remove("DOVY_PROFILE")
                .output()
                .expect("runs");
            let err = String::from_utf8_lossy(&run.stderr).to_string();
            results.push((run.status.code(), String::from_utf8_lossy(&run.stdout).to_string(), err));
        }
        assert_eq!(results[0], results[1], "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        results.pop().unwrap()
    };
    let both = [app.as_path(), app.as_path()];
    let tree = step(both, &["tree"]);
    assert!(
        tree.1.contains("├── lib v0.2.0 (") && tree.1.contains("(*)") && tree.1.contains("└── tip v1.0.0"),
        "{tree:?}"
    );
    let json = step(both, &["tree", "--json"]);
    assert!(json.1.starts_with("[{\"name\":\"lib\",\"root\":"), "{json:?}");
    // Python packages and the libraries of Dovy's own in their place (15.10).
    assert_eq!(step(both, &["tree", "--native"]).1, "no Python packages\n");
    let science = base.join("science");
    write(&science, "src/main.dovy", SCIENCE);
    for (dependency, shown) in [
        (
            "\">=1.5\"",
            "scikit-learn: `learn`, as learn.compat.sklearn\n    native   KMeans, accuracy_score\n    python   SVC\n",
        ),
        (
            "{ version = \"1.5\", native = \"learn\" }",
            "scikit-learn: `learn`, as learn.compat.sklearn\n    native   KMeans, accuracy_score\n    python   SVC\n",
        ),
        (
            "{ native = \"only\" }",
            "scikit-learn: `learn`, as learn.compat.sklearn\n    native   KMeans, accuracy_score\n    missing  SVC\n",
        ),
        (
            "{ native = false }",
            "scikit-learn: kept in Python; `learn` would replace it\n    python   KMeans, SVC, accuracy_score\n",
        ),
    ] {
        let manifest = format!(
            "[package]\nname = \"science\"\nversion = \"0.1.0\"\n\n[python-dependencies]\nscikit-learn = {dependency}\n"
        );
        write(&science, "dovy.toml", &manifest);
        let native = step([science.as_path(), science.as_path()], &["tree", "--native"]);
        assert_eq!((native.0, native.1.as_str()), (Some(0), shown), "{native:?}");
    }
    for (dependency, why) in [
        ("scikit-learn = { native = \"pandas\" }", "`pandas` does not replace it; `learn` does"),
        ("greet = { native = \"only\" }", "no library of Dovy's own replaces it yet"),
        ("scikit-learn = { native = true }", "`native` is \"only\", false, or the Dovy library"),
    ] {
        let manifest =
            format!("[package]\nname = \"science\"\nversion = \"0.1.0\"\n\n[python-dependencies]\n{dependency}\n");
        write(&science, "dovy.toml", &manifest);
        let native = step([science.as_path(), science.as_path()], &["tree", "--native"]);
        assert!(native.0 == Some(1) && native.2.contains(why), "{native:?}");
    }
    // `native = "only"`: nothing is installed, and what `learn` has runs.
    write(
        &science,
        "dovy.toml",
        "[package]\nname = \"science\"\nversion = \"0.1.0\"\n\n[python-dependencies]\nscikit-learn = { native = \"only\" }\n",
    );
    let gap = step([science.as_path(), science.as_path()], &["run"]);
    assert!(gap.0 == Some(1) && gap.2.contains("Dovy's own `sklearn` has no `SVC`"), "{gap:?}");
    write(&science, "src/main.dovy", &SCIENCE.replace("    print(sk.SVC)\n", ""));
    let ran = step([science.as_path(), science.as_path()], &["run"]);
    assert_eq!((ran.0, ran.1.as_str()), (Some(0), "1\n"), "{ran:?}");
    assert!(!science.join("target/python").exists() && !science.join("dovy.lock").exists());
    // A dependency whose `[provides]` names the Python package.
    let slugs = base.join("slugs");
    write(
        &slugs,
        "src/compat/slugify.dovy",
        "pub fun slugify(text: String): String = text.lower().replace(\" \", \"-\")\n",
    );
    write(
        &science,
        "src/main.dovy",
        "import py \"slugify\"\n\nfun main() {\n    print(slugify.slugify(\"Hello You\"))\n}\n",
    );
    let provides = "\n[provides]\npython = { package = \"python-slugify\", versions = \">=8\", module = \"slugify\", facade = \"compat\" }\n";
    write(
        &science,
        "dovy.toml",
        "[package]\nname = \"science\"\nversion = \"0.1.0\"\n\n[dependencies]\nslugs = { path = \"../slugs\" }\n\n[python-dependencies]\npython-slugify = { version = \">=8\", native = \"slugs\" }\n",
    );
    for (says, why) in [
        ("", "`slugs` does not say that it replaces it, in [provides] of its dovy.toml"),
        ("\n[provides]\nruby = 1\n", "unknown key `ruby`; it takes `python`"),
        ("\n[provides]\npython = { module = \"slugify\" }\n", "[provides] says which Python packages it replaces"),
        (provides, ""),
    ] {
        write(&slugs, "dovy.toml", &format!("[package]\nname = \"slugs\"\nversion = \"0.1.0\"\n{says}"));
        let tree = step([science.as_path(), science.as_path()], &["tree", "--native"]);
        match why {
            "" => assert_eq!(tree.1, "python-slugify: `slugs`, as slugs.compat\n    native   slugify\n", "{tree:?}"),
            _ => assert!(tree.0 == Some(1) && tree.2.contains(why), "{tree:?}"),
        }
    }
    let ran = step([science.as_path(), science.as_path()], &["run"]);
    assert_eq!((ran.0, ran.1.as_str()), (Some(0), "hello-you\n"), "{ran:?}");
    assert!(!science.join("target/python").exists());
    let why = step(both, &["why", "lib"]);
    assert_eq!(why.1, "app -> lib\napp -> near -> lib\n");
    assert_eq!(step(both, &["why", "nothing"]).0, Some(1));
    // A program's arguments, output and status.
    let ran = step(both, &["run", "--", "a", "b"]);
    assert_eq!((ran.0, ran.1.as_str()), (Some(2), "app [a, b]\n"), "{ran:?}");
    let here = [base.as_path(), base.as_path()];
    let one = step(here, &["run", "one.dovy", "--", "x"]);
    assert_eq!((one.0, one.1.as_str()), (Some(4), "one [x]\n"), "{one:?}");
    assert!(!base.join("one").exists() && !base.join(".dovy-build").exists(), "a run leaves nothing beside the file");
    let broken = step(here, &["run", "broken.dovy"]);
    assert!(broken.0 == Some(1) && broken.2.contains("cannot find"), "{broken:?}");
    // A new project, and the same name again.
    let made = [base.join("made-rust"), base.join("made-dovy")];
    let made = [made[0].as_path(), made[1].as_path()];
    let new = step(made, &["new", "My-App"]);
    assert_eq!(new.2, "Created My-App. Run it with: cd My-App && dovy run\n");
    assert_eq!(tree_of(made[0]), tree_of(made[1]));
    assert_eq!(step(made, &["new", "My-App"]).0, Some(1));
    let apps = [made[0].join("My-App"), made[1].join("My-App")];
    let greeted = step([apps[0].as_path(), apps[1].as_path()], &["run"]);
    assert_eq!((greeted.0, greeted.1.as_str()), (Some(0), "Hello, Dovy\n"), "{greeted:?}");
    // The targets: this machine's is ready in both.
    let line = |out: std::process::Output| {
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        (
            text.lines().next().map(str::to_string),
            text.lines().find(|l| l.contains("(this machine)")).map(str::to_string),
        )
    };
    let rust = line(Command::new(env!("CARGO_BIN_EXE_dovy")).arg("targets").output().unwrap());
    let dovy = line(Command::new(&exe).arg("targets").output().unwrap());
    assert!(rust.1.is_some(), "{rust:?}");
    assert_eq!(rust, dovy);
}

/// `add`, `remove`, `outdated`, `vendor` and `cache clean` leave the
/// same manifest, lock file and `vendor/` and say the same in both
/// compilers.
#[test]
fn dovyc_edits_the_dependencies_as_dovy_does() {
    if cfg!(windows) || Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let url = |name: &str| format!("file://{}", base.join(name).display());
    tagged_repo(
        &base.join("lib"),
        "lib",
        "",
        &[("0.2.0", "v0.2.0"), ("0.3.1", "v0.3.1"), ("1.0.0-rc.1", "v1.0.0-rc.1")],
    );
    tagged_repo(&base.join("tip"), "tip", "", &[("1.0.0", "v1.0.0")]);
    // The manifest both start from: comments and blank lines that an
    // edit must leave where they are.
    let manifest = "# The application.\n[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n# What it needs.\n[dependencies]\n# Beside it.\nnear = { path = \"../near\" } # local\n\n[features]\nfast = []\n\n# The end.\n";
    for who in ["rust", "dovy"] {
        let side = base.join(who);
        write(&side.join("app"), "dovy.toml", manifest);
        write(&side.join("app"), "src/main.dovy", "fun main() {\n    print(\"x\")\n}\n");
        write(&side.join("near"), "dovy.toml", "[package]\nname = \"near\"\nversion = \"0.1.0\"\n");
        write(&side.join("near"), "src/near.dovy", "pub fun near(): Int = 1\n");
    }
    // One command by both: its status and what it said, then the files
    // it left, each side's own directory written `SIDE`.
    let step = |args: &[&str]| -> (Option<i32>, String, String) {
        let mut results = Vec::new();
        for who in ["rust", "dovy"] {
            let side = base.join(who);
            let app = side.join("app");
            let mut cmd = if who == "rust" {
                Command::new(env!("CARGO_BIN_EXE_dovy"))
            } else {
                let mut c = Command::new(&exe);
                c.env("DOVY_STD", root().join("src/std"))
                    .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"));
                c
            };
            let run = cmd
                .args(args)
                .current_dir(&app)
                .env("PWD", &app)
                .env("DOVY_HOME", side.join("home"))
                .env("DOVY_REGISTRY", format!("file://{}", base.join("index").display()))
                .env("NO_COLOR", "1")
                .output()
                .expect("runs");
            let here = side.to_string_lossy().to_string();
            let said = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr))
                .replace(&here, "SIDE");
            let mut left = format!(
                "{}\n--- lock\n{}",
                std::fs::read_to_string(app.join("dovy.toml")).unwrap_or_default(),
                std::fs::read_to_string(app.join("dovy.lock")).unwrap_or_default()
            );
            if app.join("vendor").is_dir() {
                for (path, text) in tree_of(&app.join("vendor")) {
                    left.push_str(&format!("--- vendor/{path}\n{text}"));
                }
            }
            results.push((run.status.code(), said, left.replace(&here, "SIDE")));
        }
        assert_eq!(results[0], results[1], "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        results.pop().unwrap()
    };
    let lib = url("lib");
    let tip = url("tip");
    // The newest version that is not a pre-release, written as its line.
    let added = step(&["add", &lib]);
    assert_eq!((added.0, added.1.as_str()), (Some(0), "Added lib 0.3.1\n"), "{added:?}");
    assert!(
        added.2.contains(&format!("near = {{ path = \"../near\" }} # local\nlib = \"{lib}@0.3\"\n\n[features]")),
        "{added:?}"
    );
    assert_eq!(step(&["add", &lib]).0, Some(1));
    assert_eq!(step(&["remove", "lib"]).1, "Removed lib\n");
    // The same package from a registry, by its name alone, and found by
    // a word of its description.
    let field = |key: &str| {
        let line = added.2.lines().find(|l| l.starts_with(key)).unwrap_or_default();
        line.split('"').nth(1).unwrap_or_default().to_string()
    };
    let index = base.join("index");
    std::fs::create_dir_all(&index).unwrap();
    git_in(&index, &["init", "-q"]);
    write(
        &index,
        "packages/li/lib/0.3.1.toml",
        &format!(
            "name = \"lib\"\nversion = \"0.3.1\"\nrepository = \"{lib}\"\ntag = \"v0.3.1\"\ncommit = \"{}\"\nchecksum = \"{}\"\ndescription = \"A library of greetings, with a description long enough to be cut where the terminal ends, and then some more\"\nkeywords = [\"hello\"]\n",
            field("commit"),
            field("checksum")
        ),
    );
    git_in(&index, &["add", "-A"]);
    git_in(&index, &["commit", "-q", "-m", "index"]);
    let found = step(&["search", "Greetings", "hello"]);
    assert!(found.1.starts_with("lib   0.3.1       A library of greetings") && found.1.contains("...\n"), "{found:?}");
    assert!(step(&["search", "nothing"]).1.starts_with("No package matches `nothing` in "));
    let named = step(&["add", "lib"]);
    assert!(named.1 == "Added lib 0.3.1\n" && named.2.contains("\nlib = \"0.3\"\n"), "{named:?}");
    // Several projects at once, with one empty cache between them.
    for who in ["rust", "dovy"] {
        let several: Vec<_> = (0..6)
            .map(|i| {
                let app = base.join(who).join(format!("at-once-{i}"));
                write(&app, "dovy.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\n");
                write(&app, "src/main.dovy", "fun main() {\n}\n");
                let mut cmd = Command::new(if who == "rust" { Path::new(env!("CARGO_BIN_EXE_dovy")) } else { &exe });
                cmd.args(["add", "lib"])
                    .current_dir(&app)
                    .env("PWD", &app)
                    .env("DOVY_STD", root().join("src/std"))
                    .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                    .env("DOVY_HOME", base.join(who).join("home-at-once"))
                    .env("DOVY_REGISTRY", format!("file://{}", index.display()))
                    .env("NO_COLOR", "1")
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .expect("starts")
            })
            .collect();
        for one in several {
            let out = one.wait_with_output().unwrap();
            assert!(out.status.success(), "{who}, several `add` at once: {}", String::from_utf8_lossy(&out.stderr));
        }
    }
    assert_eq!(step(&["add", "lib@0.3", "--name", "same", "--features", "x"]).0, Some(0));
    assert_eq!(step(&["add", "lib@9"]).0, Some(1));
    assert_eq!(step(&["add", "unknown"]).0, Some(1));
    assert_eq!(step(&["remove", "same"]).0, Some(0));
    assert_eq!(step(&["remove", "lib"]).1, "Removed lib\n");
    // A requirement, a name, a branch, features, tests only.
    let old = step(&["add", &format!("{lib}@0.2"), "--name", "old", "--features", "a,b"]);
    assert!(old.1 == "Added old 0.2.0\n" && old.2.contains("features = [\"a\", \"b\"] }"), "{old:?}");
    let dev = step(&["add", &tip, "--branch", "main", "--dev"]);
    assert!(dev.0 == Some(0) && dev.2.contains("\n[dev-dependencies]\ntip = { git = "), "{dev:?}");
    assert_eq!(step(&["add", &format!("{tip}@1"), "--tag", "v1.0.0", "--name", "twice"]).0, Some(1));
    assert_eq!(step(&["add", &format!("{lib}@7"), "--name", "none"]).0, Some(1));
    assert_eq!(step(&["add", "--path", "../nowhere"]).0, Some(1));
    assert_eq!(step(&["add", "--path", "../near", "--name", "Near"]).0, Some(1));
    assert_eq!(step(&["add", "--path", "../near", "--name", "again"]).0, Some(0));
    // What could move, the sources in the project, and the cache.
    let outdated = step(&["outdated"]);
    assert!(outdated.1.contains("old              0.2.0      0.2.0      0.3.1"), "{outdated:?}");
    let vendored = step(&["vendor"]);
    assert!(
        vendored.1.contains("Vendored 2 packages into vendor/")
            && vendored.2.contains("--- vendor/old-0.2.0/.dovy-checksum"),
        "{vendored:?}"
    );
    assert!(step(&["cache", "clean"]).1.starts_with("Emptied SIDE"));
    assert!(!base.join("dovy/home/cache").exists());
    // Vendored sources build without the cache or the network.
    let offline = step(&["--offline", "tree"]);
    assert_eq!(offline.0, Some(0), "{offline:?}");
    assert_eq!(step(&["remove", "near"]).1, "Removed near\n");
    assert_eq!(step(&["remove", "again"]).0, Some(0));
    assert_eq!(step(&["remove", "tip"]).0, Some(0));
    assert_eq!(step(&["remove", "nothing"]).0, Some(1));
    let last = step(&["remove", "old"]);
    assert!(last.2.starts_with("# The application.\n[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n# What it needs.\n[dependencies]\n\n[features]\nfast = []\n\n[dev-dependencies]\n\n# The end.\n"), "{last:?}");
}

/// `doc --openapi` and `doc --graphql` write the same documents in both
/// compilers.
#[test]
fn dovyc_writes_api_documents_as_dovy_does() {
    if cfg!(windows) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    // The runtime library with `crypto`, which `web` needs.
    let hello = base.join("runtime");
    write(
        &hello,
        "hello.dovy",
        "import crypto\n\nfun main() {\n    print(crypto.sha256(Bytes.of([u8(1)])).count)\n}\n",
    );
    let built =
        Command::new(env!("CARGO_BIN_EXE_dovy")).args(["build", "hello.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let shop = base.join("shop");
    write(&shop, "dovy.toml", "[package]\nname = \"shop\"\nversion = \"2.1.0\"\nedition = \"2027\"\n");
    write(
        &shop,
        "src/main.dovy",
        "import web\n\nvalue Item(pub id: Int, pub name: String)\n\n@Controller(\"/items\")\nshared class Items() {\n    @Get(\"/{id}\")\n    fun find(id: Int): Item? = null\n}\n\nfun main() {\n    print(\"serving\")\n}\n",
    );
    write(
        &shop,
        "src/admin/admin.dovy",
        "import web\n\n@Controller(\"/admin\")\npub shared class Admin() {\n    @Get(\"/{id}\")\n    fun find(id: Int): String = \"x\"\n}\n",
    );
    let graph = base.join("graph");
    write(&graph, "dovy.toml", "[package]\nname = \"graph\"\nversion = \"1.0.0\"\nedition = \"2027\"\n");
    write(
        &graph,
        "src/main.dovy",
        "import graphql\nimport http\nimport json\n\nvalue Item(pub id: Int, pub name: String?)\n\n@GraphQL\nshared class Shop() {\n    @Query\n    fun items(first: Int = 10): List<Item> = []\n}\n\nfun main() {\n    print(\"serving\")\n}\n",
    );
    let step = |at: &Path, args: &[&str]| -> (Option<i32>, String, String) {
        let mut results = Vec::new();
        for who in ["rust", "dovy"] {
            let mut cmd = if who == "rust" {
                Command::new(env!("CARGO_BIN_EXE_dovy"))
            } else {
                let mut c = Command::new(&exe);
                c.env("DOVY_STD", root().join("src/std"))
                    .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                    .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
                c
            };
            let run = cmd
                .args(args)
                .current_dir(at)
                .env("PWD", at)
                .env("NO_COLOR", "1")
                .env("DOVY_VERIFY_MIR", "0")
                .output()
                .expect("runs");
            results.push((
                run.status.code(),
                String::from_utf8_lossy(&run.stdout).to_string(),
                String::from_utf8_lossy(&run.stderr).to_string(),
            ));
        }
        assert_eq!(results[0], results[1], "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        results.pop().unwrap()
    };
    let api = step(&shop, &["doc", "--openapi", "--title", "The \"shop\""]);
    assert!(api.0 == Some(0) && api.1.contains("\"/admin/{id}\"") && api.1.contains("The \\\"shop\\\""), "{api:?}");
    let sdl = step(&graph, &["doc", "--graphql"]);
    assert!(sdl.1.contains("type Query {\n  items(first: Int! = 10): [Item!]!\n}"), "{sdl:?}");
    assert_eq!(step(&shop, &["doc"]).0, Some(1));
    assert_eq!(step(&shop, &["doc", "--graphql"]).0, Some(1));
    assert_eq!(step(&graph, &["doc", "--openapi"]).0, Some(1));
}

/// `release` and `publish` commit, tag, refuse and write the same in
/// both compilers.
#[test]
fn dovyc_releases_and_publishes_as_dovy_does() {
    if cfg!(windows) || Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    // Every commit of the test at one time, by one author, so that both
    // sides make the same commits.
    let dated = |c: &mut Command| {
        for who in ["AUTHOR", "COMMITTER"] {
            c.env(format!("GIT_{who}_DATE"), "2026-01-02T03:04:05Z")
                .env(format!("GIT_{who}_NAME"), "t")
                .env(format!("GIT_{who}_EMAIL"), "t@t");
        }
    };
    let git = |at: &Path, args: &[&str]| -> String {
        let mut c = Command::new("git");
        c.current_dir(at).args(["-c", "init.defaultBranch=main", "-c", "commit.gpgSign=false"]).args(args);
        dated(&mut c);
        let out = c.output().expect("runs git");
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let v1 = "pub fun hello(name: String): String = \"hello $name\"\n\nfun inner(): Int = 1\n";
    for who in ["rust", "dovy"] {
        let side = base.join(who);
        let pkg = side.join("greet");
        write(
            &pkg,
            "dovy.toml",
            "[package]\nname = \"greet\"\nversion   = \"0.1.0\" # the version\ndescription = \"Greetings, \\\"hello\\\" first\"\nkeywords = [\"hello\", \"text\"]\nlicense = \"MIT\"\n",
        );
        write(&pkg, "src/greet.dovy", v1);
        git(&pkg, &["init", "-q"]);
        // The repository others fetch it from: the manifests stay the
        // same on both sides, and so do the commits.
        git(&pkg, &["remote", "add", "origin", &format!("file://{}", pkg.display())]);
        git(&pkg, &["add", "-A"]);
        git(&pkg, &["commit", "-q", "-m", "first"]);
        let index = side.join("index");
        write(&index, "README", "the index\n");
        git(&index, &["init", "-q"]);
        git(&index, &["add", "-A"]);
        git(&index, &["commit", "-q", "-m", "empty"]);
    }
    // One command by both: status, what it said, and what it left (the
    // manifest, the commits and the tags), each side's directory `SIDE`.
    let step = |args: &[&str]| -> (Option<i32>, String, String) {
        let mut results = Vec::new();
        for who in ["rust", "dovy"] {
            let side = base.join(who);
            let pkg = side.join("greet");
            let mut cmd = if who == "rust" {
                Command::new(env!("CARGO_BIN_EXE_dovy"))
            } else {
                let mut c = Command::new(&exe);
                c.env("DOVY_STD", root().join("src/std"))
                    .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"));
                c
            };
            dated(&mut cmd);
            let run = cmd
                .args(args)
                .current_dir(&pkg)
                .env("PWD", &pkg)
                .env("DOVY_HOME", side.join("home"))
                .env("DOVY_REGISTRY", format!("file://{}", side.join("index").display()))
                .env("NO_COLOR", "1")
                .output()
                .expect("runs");
            let here = side.to_string_lossy().to_string();
            let said =
                format!("{}--- err\n{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
            let mut left = std::fs::read_to_string(pkg.join("dovy.toml")).unwrap_or_default();
            left.push_str(&git(&pkg, &["log", "--format=%H %s"]));
            left.push_str(&git(&pkg, &["tag", "--list", "-n1"]));
            if side.join("index").join("packages").is_dir() {
                for (path, text) in tree_of(&side.join("index").join("packages")) {
                    left.push_str(&format!("--- {path}\n{text}"));
                }
            }
            results.push((run.status.code(), said.replace(&here, "SIDE"), left.replace(&here, "SIDE")));
        }
        assert_eq!(results[0], results[1], "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        results.pop().unwrap()
    };
    let each = |f: &dyn Fn(&Path)| {
        for who in ["rust", "dovy"] {
            f(&base.join(who));
        }
    };
    // The first release tags what is there; nothing before it is broken.
    assert_eq!(step(&["publish", "--index", "../index"]).0, Some(1), "no tag yet");
    let first = step(&["release", "0.1.0"]);
    assert!(first.0 == Some(0) && first.1.contains("Tagged v0.1.0\nPush it with"), "{first:?}");
    assert_eq!(step(&["release", "v0.1.0"]).0, Some(1), "not newer");
    assert_eq!(step(&["release", "soon"]).0, Some(1));
    // The entry of the tag, into a clone of the index.
    let entry = step(&["publish", "--index", "../index"]);
    assert!(entry.0 == Some(0) && entry.2.contains("--- gr/greet/0.1.0.toml\nname = \"greet\"\n"), "{entry:?}");
    assert!(
        entry.2.contains(
            "description = 'Greetings, \"hello\" first'\nkeywords = [\"hello\", \"text\"]\nlicense = \"MIT\"\n"
        ),
        "{entry:?}"
    );
    each(&|side| {
        git(&side.join("index"), &["add", "-A"]);
        git(&side.join("index"), &["commit", "-q", "-m", "greet 0.1.0"]);
    });
    assert!(step(&["publish"]).1.contains("greet 0.1.0 is already published"));
    assert_eq!(step(&["--offline", "publish"]).0, Some(1));
    // A change of the public API needs a new minor version before 1.0.
    each(&|side| write(&side.join("greet"), "src/greet.dovy", &v1.replace("name: String", "name: String, loud: Bool")));
    assert_eq!(step(&["release", "0.1.1"]).0, Some(1), "uncommitted changes");
    each(&|side| {
        git(&side.join("greet"), &["commit", "-q", "-am", "louder"]);
    });
    let broken = step(&["release", "0.1.1"]);
    assert!(broken.1.contains("would break the public API of 0.1.0, which needs version 0.2.0 or later:\n  hello: `pub fun hello ( name : String ) : String` is now"), "{broken:?}");
    let second = step(&["release", "0.2.0"]);
    assert!(
        second.0 == Some(0)
            && second.2.contains("version   = \"0.2.0\"\n")
            && second.2.contains(" Release greet 0.2.0\n"),
        "{second:?}"
    );
    // Private code and bodies may change in a patch.
    each(&|side| {
        let now = v1.replace("name: String", "name: String, loud: Bool").replace("= 1", "= 2");
        write(&side.join("greet"), "src/greet.dovy", &now);
    });
    assert_eq!(step(&["release", "0.2.1", "--allow-dirty"]).0, Some(0));
    // Printed with where to send it when no clone is given.
    let shown = step(&["publish"]);
    assert!(
        shown.1.starts_with("packages/gr/greet/0.2.1.toml:\n\nname = \"greet\"\nversion = \"0.2.1\"\n")
            && shown.1.contains("by pull request"),
        "{shown:?}"
    );
}

/// `check --compatibility` says the same of two versions in both compilers
/// (33.5), and `release` refuses, notes and takes the author's word as it
/// says.
#[test]
fn dovyc_compares_versions_as_dovy_does() {
    if cfg!(windows) || Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    // A package in a directory of its repository.
    let pkg = base.join("repo/shop");
    let git = |args: &[&str]| {
        let who =
            ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgSign=false", "-c", "tag.gpgSign=false"];
        let out = Command::new("git").current_dir(base.join("repo")).args(who).args(args).output().expect("runs git");
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let run = |program: &Path, args: &[&str]| {
        let mut c = Command::new(program);
        c.current_dir(&pkg).args(args);
        c.env("DOVY_STD", root.join("src/std")).env("DOVY_PRELUDE", root.join("src/compiler-rs/dovy_hir/src"));
        for who in ["AUTHOR", "COMMITTER"] {
            c.env(format!("GIT_{who}_NAME"), "t").env(format!("GIT_{who}_EMAIL"), "t@t");
        }
        let out = c.output().expect("runs");
        (out.status.code(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    };
    let rust = Path::new(env!("CARGO_BIN_EXE_dovy"));
    let both = |args: &[&str]| {
        let (want, got) = (run(rust, args), run(&exe, args));
        assert_eq!(want, got, "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        want
    };
    let v1 = r#"
pub shared class Stock(var left: Int) {
    pub fun take(n: Int): Bool {
        if left < n then return false
        left -= n
        return true
    }
}

pub shared class Ledger(var total: Int) {
    pub fun add(n: Int) {
        total += n
    }
}

@NoSuspend
pub fun price(n: Int): Int = n * 2

pub fun sell(stock: Stock, n: Int): Bool = stock.take(n)

pub fun note(ledger: Ledger, stock: Stock) {
    ledger.add(1)
}

pub fun twice(f: () -> Unit) {}

pub enum State { Open, Closed }

pub type Dozen = Int where it in 1..12

pub type Pack = Int where it in 1..99

pub trait Shape {
    fun area(): Int
}

pub class Box(pub var n: Int) {
    pub get double: Int = n * 2
}

pub fun part(of: Int, by: Int): Int
    requires by != 0
    ensures result >= 0
{
    return 1
}

pub trait Sized {
    fun size(): Int
}

extend Box: Sized {
    fun size(): Int = n
}

extend List<Int> {
    pub fun second(): Int = 2
}
"#;
    write(&pkg, "dovy.toml", "[package]\nname = \"shop\"\nversion = \"1.4.0\"\n");
    write(&pkg, "src/shop.dovy", v1);
    write(&base.join("repo"), ".gitignore", "target\n");
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "one"]);
    git(&["tag", "shop/v1.4.0"]);
    let same = "no breaking change since shop/v1.4.0\ncompared: signatures, annotations, contracts, and which functions park, take a lock, allocate, fail or copy a buffer; not what they compute\n";
    assert_eq!(both(&["check", "--compatibility", "1.4.0"]), (Some(0), same.to_string()));
    let unknown = both(&["check", "--compatibility", "v9"]);
    assert_eq!(unknown, (Some(1), "error: the repository has no tag `v9`; `git tag` lists those it has\n".to_string()));

    let v2 = v1
        .replace(
            "        total += n\n    }\n",
            "        total += n\n    }\n\n    pub fun move(s: Stock) {\n        if s.take(1) { total += 1 }\n    }\n",
        )
        .replace("@NoSuspend\n", "@NoFail\n")
        .replace("n * 2\n\n", "2\n\n")
        .replace("Bool = stock.take(n)", "Bool {\n    sleep(1ms)\n    return stock.take(n)\n}")
        .replace("    ledger.add(1)\n", "    ledger.add(1)\n    let _ = stock.take(1)\n")
        .replace("twice(f: () -> Unit) {}", "twice(f: () -> Unit) {\n    f()\n    f()\n}")
        .replace("Closed }", "Closed, Lost }")
        .replace("fun area(): Int\n", "fun area(): Int\n    fun name(): String\n")
        .replace("get double: Int = n", "get double: Int? = n")
        .replace("in 1..12", ">= 1 and it < 13")
        .replace("in 1..99", "in 10..99")
        .replace("fun second()", "fun third()")
        .replace("requires by != 0\n    ensures result >= 0", "requires by > 0\n    ensures result in 0..9")
        .replace("extend Box: Sized", "extend<T> List<T>: Sized")
        .replace("fun size(): Int = n", "fun size(): Int = 1");
    write(&pkg, "src/shop.dovy", &v2);
    let (code, told) = both(&["check", "--compatibility", "shop/v1.4.0"]);
    assert_eq!(code, Some(0), "{told}");
    let want = "\
breaking     Box: no longer implements `Sized`
             what uses one as `Sized` stops compiling
breaking     Box.double: `pub get double : Int` is now `pub get double : Int ?`
breaking     List<Int>.second: removed
breaking     Pack: the condition changed from `it in 1..99` to `it in 10..99`
             a caller that passes 1 compiled and is now refused
breaking     Shape.name: added to a trait, with no body
             what implements the trait must now have it
breaking     Stock: its lock is now taken while that of `Ledger` is held: Ledger.move holds Ledger and calls Stock.take
             a caller that takes them the other way round now has a cycle
breaking     note: now takes the lock of `Stock`: note → Stock.take
             a caller's own locks can now form a cycle with it
breaking     part: what it requires changed from `by != 0` to `by > 0`
             a call with `by` = -9223372036854775808 was accepted and is now refused
breaking     price: is no longer `@NoSuspend`
             a caller marked `@NoSuspend` stops compiling
breaking     sell: may now park: sell → `sleep`
             a caller that holds a lock, or is marked `@NoSuspend`, stops compiling
breaking     twice: now parks as `f` does
             a caller that holds a lock, or is marked `@NoSuspend`, stops compiling
note         State.Lost: added
             a `match` that names every case, with no `else`, stops compiling
note         sell: may now allocate: sell → sleep → __clockDrift → a new block (<prelude>:N)
             a caller marked `@NoAlloc` stops compiling
note         sell: may now copy a buffer: it calls a function value, which may copy anything (sell → sleep → ContextKey.get)
             a caller marked `@NoCopy` stops compiling
note         twice: may now copy a buffer: it calls a function value, which may copy anything
             a caller marked `@NoCopy` stops compiling
note         twice: now allocates as `f` does
             a caller marked `@NoAlloc` stops compiling
note         twice: now fails as `f` does
             a caller marked `@NoFail` stops compiling
compatible   Dozen: the condition changed from `it in 1..12` to `it >= 1 and it < 13`
             the two hold the same values
compatible   Ledger.move: added
compatible   List<Int>.third: added
compatible   List<T>: now implements `Sized`
compatible   part: what it ensures changed from `result >= 0` to `result in 0..9`
             everything it promised still holds
compatible   price: is now `@NoFail`
             it promises that it never fails
11 breaking changes: the next version is 2.0.0
compared: signatures, annotations, contracts, and which functions park, take a lock, allocate, fail or copy a buffer; not what they compute
";
    // The prelude's lines move as it is edited.
    let (before, after) = told.split_once("(<prelude>:").expect("a place in the prelude");
    let told = format!("{before}(<prelude>:N{}", after.trim_start_matches(|c: char| c.is_ascii_digit()));
    assert_eq!(told, want);
    git(&["commit", "-q", "-a", "-m", "two"]);
    let refused = both(&["release", "1.5.0"]);
    assert_eq!(refused.0, Some(1));
    assert!(
        refused.1.contains(
            "which needs version 2.0.0 or later:\n  Box: no longer implements `Sized`\n  Box.double: `pub get"
        ),
        "{refused:?}"
    );

    // What a caller has of types that are not public.
    let v3 = format!(
        "{v1}{}",
        r#"
class Socket : Closeable {
    pub fun close() {}
}

pub class Session(pub let user: Int) {
    let socket: Socket = Socket()
}

class Quiet : Show {
    override fun show(): String = "q"
}

pub value Card(n: Int, q: Quiet)

value Part(n: Int)

pub value Label(part: Part)

open class Base {
    pub fun walk() {}

    pub fun gone() {}
}

pub class Leaf : Base() {}

class Cursor(var n: Int) : Iterator<Int> {
    pub fun next(): Int? = null
}

pub class Rows(pub let n: Int) {
    pub fun iterator(): Cursor = Cursor(1)
}

pub trait Named {
    fun name(): String
}
"#
    );
    write(&pkg, "src/shop.dovy", &v3);
    git(&["commit", "-q", "-a", "-m", "private types"]);
    git(&["tag", "shop/v1.4.1"]);
    assert_eq!(both(&["check", "--compatibility", "1.4.1"]).1, same.replace("1.4.0", "1.4.1"));
    let v4 = v3
        .replace("fun close() {}", "fun close() {\n        sleep(1ms)\n    }")
        .replace("fun show(): String = \"q\"", "fun show(): String {\n        sleep(1ms)\n        return \"q\"\n    }")
        .replace("value Part(n: Int)", "value Part(n: Int, f: () -> Int)")
        .replace("\n    pub fun gone() {}\n", "")
        .replace("next(): Int? = null", "next(): Int? {\n        sleep(1ms)\n        return null\n    }")
        .replace("fun name(): String\n", "fun name(): String = \"\"\n");
    write(&pkg, "src/shop.dovy", &v4);
    let (_, told) = both(&["check", "--compatibility", "1.4.1"]);
    let broken: Vec<&str> = told.lines().filter(|l| l.starts_with("breaking ")).collect();
    let want = "\
breaking     Base.gone: removed
breaking     Card: showing one may now park: Card.show → Quiet.show → `sleep`
breaking     Cursor.next: may now park: Cursor.next → `sleep`
breaking     Label: can no longer be a key of a map
breaking     Label: can no longer be compared with `==`
breaking     Label: can no longer be given to another task
breaking     Named.name: now has a body
breaking     Part: can no longer be a key of a map
breaking     Part: can no longer be compared with `==`
breaking     Part: can no longer be given to another task
breaking     Quiet: showing one may now park: Quiet.show → `sleep`
breaking     Rows: a `for` over one may now park: Cursor.next → `sleep`
breaking     Session: letting go of one may now park: Socket.close → `sleep`";
    assert_eq!(broken.join("\n"), want, "{told}");
    assert!(told.contains("removed\n             callers have it through `Leaf`\n"), "{told}");
    git(&["tag", "-d", "shop/v1.4.1"]);

    // A note goes into the tag's message, and refuses nothing.
    write(&pkg, "src/shop.dovy", &v1.replace("Closed }", "Closed, Lost }"));
    git(&["commit", "-q", "-a", "-m", "three"]);
    // Each compiler releases from the same commit.
    let release = |args: &[&str], tag: &str| {
        let mut left = Vec::new();
        for program in [rust, &exe] {
            let said = run(program, args);
            left.push((said, git(&["tag", "--list", "--format=%(contents)", tag]), git(&["log", "-1", "--format=%s"])));
            git(&["tag", "-d", tag]);
            git(&["reset", "-q", "--hard", "HEAD~1"]);
        }
        assert_eq!(left[0], left[1], "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        left.pop().unwrap()
    };
    let noted = release(&["release", "1.5.0"], "shop/v1.5.0");
    let note = "Note: State.Lost: added; a `match` that names every case, with no `else`, stops compiling";
    assert!(noted.0.1.contains(note) && noted.1.trim_end().ends_with(note), "{noted:?}");

    // An old version that no longer compiles is not decided, until its
    // author answers for it.
    write(&pkg, "src/shop.dovy", &v1.replace("Int = n * 2\n\n", "Int = nn * 2\n\n"));
    git(&["commit", "-q", "-a", "-m", "four"]);
    git(&["tag", "shop/v1.6.0"]);
    write(&pkg, "src/shop.dovy", v1);
    git(&["commit", "-q", "-a", "-m", "five"]);
    let (_, told) = both(&["check", "--compatibility", "1.6.0"]);
    assert!(
        told.starts_with("not decided  shop: whether its functions newly park or take a lock: shop/v1.6.0 does not compile here\n             cannot find `nn`\nno breaking change since"),
        "{told}"
    );
    assert!(both(&["release", "1.6.1"]).1.contains("answer for it with `--compatible NAME`:\n  shop: whether"));
    let word = release(&["release", "1.6.1", "--compatible", "shop"], "shop/v1.6.1");
    assert!(word.1.contains("\nCompatible, by its author's word: shop: whether"), "{word:?}");
}

/// `sign` and `verify` read each other's keys and signatures, and
/// refuse the same things with the same words.
#[test]
fn dovyc_signs_and_verifies_as_dovy_does() {
    if cfg!(windows) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = std::path::PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let run = |tool: &Path, args: &[&str]| -> (Option<i32>, String) {
        let out = Command::new(tool).args(args).current_dir(&base).output().expect("runs");
        (out.status.code(), String::from_utf8_lossy(&out.stderr).to_string())
    };
    write(&base, "app", "the program\n");
    write(&base, "app.sbom.json", "{}\n");
    // A key pair from each, private to its owner.
    for (tool, key) in [(&rust, "key-rust"), (&exe, "key-dovy")] {
        let made = run(tool, &["sign", "--new-key", key]);
        assert_eq!(made, (Some(0), format!("Wrote the private key to {key} and the public key to {key}.pub\n")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(base.join(key)).unwrap().permissions().mode() & 0o777, 0o600, "{key}");
        }
        let public = std::fs::read_to_string(base.join(format!("{key}.pub"))).unwrap();
        assert!(public.starts_with("dovy public key\nml-dsa-65 ") && public.len() == 2684, "{}", public.len());
        assert_eq!(run(tool, &["sign", "--new-key", key]).0, Some(1), "never over an old key");
    }
    // Each signs with each key, and each verifies what the other signed.
    let verified = "Verified app, app.sbom.json: ML-DSA-65 and Ed25519 signatures match\n";
    for signer in [&rust, &exe] {
        for key in ["key-rust", "key-dovy"] {
            let signed = run(signer, &["sign", "app", "--key", key]);
            assert_eq!(signed.1, "Signed app, app.sbom.json with ML-DSA-65 and Ed25519 in app.sig\n");
            let text = std::fs::read_to_string(base.join("app.sig")).unwrap();
            assert!(
                text.starts_with("{\n  \"files\": [\n    {\n      \"name\": \"app\",\n      \"role\": \"output\","),
                "{text}"
            );
            let other = if key == "key-rust" { "key-dovy.pub" } else { "key-rust.pub" };
            for checker in [&rust, &exe] {
                assert_eq!(
                    run(checker, &["verify", "app", "--key", &format!("{key}.pub")]),
                    (Some(0), verified.to_string())
                );
                assert_eq!(
                    run(checker, &["verify", "app", "--key", key]).0,
                    Some(0),
                    "the private key holds the public one"
                );
                let wrong = run(checker, &["verify", "app", "--key", other]);
                assert_eq!(
                    wrong,
                    (Some(1), "error: the ML-DSA-65 signature of app does not match the key\n".to_string())
                );
            }
        }
    }
    // A key held elsewhere: a command that prints the two signatures.
    let sig: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(base.join("app.sig")).unwrap()).unwrap();
    write(
        &base,
        "signer.sh",
        &format!(
            "cat > asked.txt\necho ml-dsa-65 {}\necho ed25519 {}\n",
            sig["signatures"]["ml-dsa-65"].as_str().unwrap(),
            sig["signatures"]["ed25519"].as_str().unwrap()
        ),
    );
    for tool in [&rust, &exe] {
        std::fs::remove_file(base.join("app.sig")).unwrap();
        assert_eq!(run(tool, &["sign", "app", "--key-command", "sh signer.sh"]).0, Some(0));
        let asked = std::fs::read_to_string(base.join("asked.txt")).unwrap();
        assert!(
            asked.starts_with("dovy signature 1\noutput app sha256:") && asked.contains("\nsbom app.sbom.json sha256:"),
            "{asked}"
        );
        assert_eq!(run(&rust, &["verify", "app", "--key", "key-dovy.pub"]).0, Some(0));
        assert_eq!(run(&exe, &["verify", "app", "--key", "key-dovy.pub"]).0, Some(0));
    }
    // What both refuse, in the same words.
    let both = |args: &[&str]| {
        let (a, b) = (run(&rust, args), run(&exe, args));
        assert_eq!(a, b, "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        assert_eq!(a.0, Some(1), "{args:?}");
        a.1
    };
    both(&["sign", "app", "--key-command", "echo nothing"]);
    both(&["sign", "app", "--key-command", "exit 3"]);
    both(&["sign", "app", "--key", "key-dovy.pub"]);
    both(&["sign", "nothing", "--key", "key-dovy"]);
    both(&["sign", "app"]);
    both(&["verify", "nothing", "--key", "key-dovy.pub"]);
    both(&["verify", "app", "--key", "app"]);
    write(&base, "app.provenance.json", "{}\n");
    assert!(both(&["verify", "app", "--key", "key-dovy.pub"]).contains("is beside the output but not signed"));
    std::fs::remove_file(base.join("app.provenance.json")).unwrap();
    write(&base, "app.sbom.json", "{ }\n");
    assert!(both(&["verify", "app", "--key", "key-dovy.pub"]).contains("changed after it was signed"));
    write(&base, "app.sig", "{\"format\": \"other\"}\n");
    both(&["verify", "app", "--key", "key-dovy.pub"]);
}

/// The bill of materials, the provenance and the bill inside a program
/// (chapter 18.12) are the same documents from both compilers, but for
/// the hash of the program each built.
#[test]
fn dovyc_writes_the_bill_of_materials_as_dovy_does() {
    if cfg!(windows) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    // The runtime library with `crypto`, which the program uses.
    let hello = base.join("runtime");
    write(
        &hello,
        "hello.dovy",
        "import crypto\n\nfun main() {\n    print(crypto.sha256(Bytes.of([u8(1)])).count)\n}\n",
    );
    let built = Command::new(&rust).args(["build", "hello.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    write(&base, "util/dovy.toml", "[package]\nname = \"util\"\nversion = \"0.3.1\"\nlicense = \"MIT\"\n");
    // A call the optimizer keeps, so the release build has code of `util`
    // and of `app` for the size report to list.
    write(&base, "util/src/lib.dovy", "@NoInline\npub fun twice(x: Int): Int = x * 2\n");
    write(&base, "unused/dovy.toml", "[package]\nname = \"unused\"\nversion = \"1.0.0\"\n");
    write(&base, "unused/src/lib.dovy", "pub fun nothing(): Int = 0\n");
    let app = base.join("app");
    let manifest = "[package]\nname = \"app\"\nversion = \"2.0.0\"\nlicense = \"Apache-2.0\"\n\n[dependencies]\nutil = { path = \"../util\" }\nunused = { path = \"../unused\" }\n";
    write(&app, "dovy.toml", manifest);
    let source = "import util.twice\nimport crypto\n\n@NoInline\nfun shown(x: Int) {\n    print(twice(x))\n}\n\nfun main() {\n    shown(21)\n    print(crypto.hmac(\"k\".bytes(), \"a\".bytes()).hex())\n}\n";
    write(&app, "src/main.dovy", source);
    // `who` runs its compiler in the project; the outputs of the two go
    // side by side, in `out-rust` and `out-dovy`.
    let run = |who: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        let out = cmd
            .args(args)
            .current_dir(&app)
            .env("PWD", &app)
            .env("NO_COLOR", "1")
            .env("SOURCE_DATE_EPOCH", "1765324800")
            .output()
            .expect("runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).to_string(),
            String::from_utf8_lossy(&out.stderr).to_string(),
        )
    };
    let build = |who: &str, name: &str, more: &[&str]| {
        let output = format!("out-{who}/{name}");
        let mut args = vec!["build", "-o", &output];
        args.extend_from_slice(more);
        let (code, _, err) = run(who, &args);
        assert_eq!(code, Some(0), "{who} {args:?}: {err}");
    };
    // A record without what names one compiler's program: its hash, the
    // numbers made from it, and the folder it went to.
    let record = |who: &str, file: &str| -> serde_json::Value {
        let path = app.join(format!("out-{who}/{file}"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(text.ends_with("}\n"), "{file} of {who}");
        let mut v: serde_json::Value = serde_json::from_str(&text.replace(&format!("out-{who}/"), "out/")).unwrap();
        if let Some(root) = v.pointer_mut("/metadata/component").and_then(|c| c.as_object_mut()) {
            assert_eq!(root["hashes"][0]["content"].as_str().map(str::len), Some(64), "{file} of {who}");
            root.remove("hashes");
        }
        if let Some(root) = v.pointer_mut("/packages/0").and_then(|c| c.as_object_mut()) {
            assert!(root.remove("checksums").is_some(), "{file} of {who}");
        }
        if let Some(subject) = v.pointer_mut("/subject/0").and_then(|c| c.as_object_mut()) {
            assert!(subject.remove("digest").is_some(), "{file} of {who}");
        }
        let doc = v.as_object_mut().unwrap();
        doc.remove("serialNumber");
        doc.remove("documentNamespace");
        v
    };
    let same = |file: &str| -> serde_json::Value {
        let (a, b) = (record("rust", file), record("dovy", file));
        assert_eq!(a, b, "{file}: `dovy` (left) and `dovyc` (right) differ");
        b
    };
    // CycloneDX and the provenance of a dev build.
    for who in ["rust", "dovy"] {
        build(who, "app", &["--sbom", "--provenance"]);
    }
    let bom = same("app.sbom.json");
    let names: Vec<&str> = bom["components"].as_array().unwrap().iter().filter_map(|c| c["name"].as_str()).collect();
    for wanted in ["util", "dovy-std", "dovy-runtime", "SHA-256", "HMAC-SHA-256"] {
        assert!(names.contains(&wanted), "{wanted} in {names:?}");
    }
    assert!(!names.contains(&"unused"), "{names:?}");
    assert_eq!(bom["metadata"]["timestamp"], "2025-12-10T00:00:00Z");
    let provenance = same("app.provenance.json");
    let sources = provenance["predicate"]["buildDefinition"]["resolvedDependencies"].as_array().unwrap();
    assert!(sources.iter().any(|d| d["uri"] == "src/main.dovy") && sources.iter().any(|d| d["uri"] == "dovy.toml"));
    // The hash each wrote is its program's.
    for who in ["rust", "dovy"] {
        let program = std::fs::read(app.join(format!("out-{who}/app"))).unwrap();
        let hash = dovy_pkg::hex_digest(&program);
        for file in ["app.sbom.json", "app.provenance.json"] {
            let text = std::fs::read_to_string(app.join(format!("out-{who}/{file}"))).unwrap();
            assert!(text.contains(&hash), "{file} of {who} names another program");
        }
    }
    // The same build again leaves `dovyc`'s records as they are, and a
    // record taken away is written again.
    let first = std::fs::read_to_string(app.join("out-dovy/app.sbom.json")).unwrap();
    build("dovy", "app", &["--sbom", "--provenance"]);
    assert_eq!(std::fs::read_to_string(app.join("out-dovy/app.sbom.json")).unwrap(), first);
    std::fs::remove_file(app.join("out-dovy/app.sbom.json")).unwrap();
    build("dovy", "app", &["--sbom", "--provenance"]);
    assert_eq!(std::fs::read_to_string(app.join("out-dovy/app.sbom.json")).unwrap(), first);
    // SPDX, and a dev build that is not asked writes none.
    for who in ["rust", "dovy"] {
        build(who, "spdx", &["--sbom", "spdx"]);
        build(who, "plain", &[]);
        assert!(!app.join(format!("out-{who}/plain.sbom.json")).exists(), "{who}");
        assert!(!app.join(format!("out-{who}/spdx.provenance.json")).exists(), "{who}");
    }
    assert_eq!(same("spdx.sbom.json")["spdxVersion"], "SPDX-2.3");
    // A release build writes CycloneDX unasked, and none when told so.
    for who in ["rust", "dovy"] {
        build(who, "released", &["--release"]);
        build(who, "bare", &["--release", "--sbom", "none"]);
        assert!(!app.join(format!("out-{who}/bare.sbom.json")).exists(), "{who}");
    }
    let released = same("released.sbom.json");
    let mode = released["metadata"]["properties"].as_array().unwrap().iter().find(|p| p["name"] == "dovy:mode");
    assert_eq!(mode.map(|p| p["value"].clone()), Some(serde_json::json!("release")));
    // `sbom` prints the file beside a program, and says the same when
    // there is none.
    for who in ["rust", "dovy"] {
        let shown = run(who, &["sbom", &format!("out-{who}/app")]);
        assert_eq!(shown.0, Some(0), "{shown:?}");
        assert_eq!(shown.1, std::fs::read_to_string(app.join(format!("out-{who}/app.sbom.json"))).unwrap());
    }
    let none = run("rust", &["sbom", "out-rust/plain"]);
    assert_eq!(none.0, Some(1));
    assert_eq!(run("dovy", &["sbom", "out-rust/plain"]), none);
    let wrong = run("dovy", &["build", "--sbom", "xml"]);
    assert_eq!((wrong.0, wrong.2.as_str()), (Some(2), "error: --sbom xml: write `cyclonedx`, `spdx` or `none`\n"));
    // `--size-report` and `--timings` (chapters 23.7 and 21.3): the same
    // parts for the same reasons and the same phases; the bytes and the
    // times are each compiler's own.
    let numbers = |text: &str| -> String {
        let mut out = String::new();
        let mut digits = false;
        for c in text.chars() {
            if c.is_ascii_digit() || (digits && c == '.') {
                if !digits {
                    out.push('N');
                }
                digits = true;
            } else {
                digits = false;
                out.push(c);
            }
        }
        out
    };
    let mut reports = Vec::new();
    for who in ["rust", "dovy"] {
        let output = format!("out-{who}/sized");
        let (code, out, err) = run(who, &["build", "--release", "--size-report", "--timings", "-o", &output]);
        assert_eq!(code, Some(0), "{who}: {err}");
        let (head, rest) = out.split_once("\n\nBy part:\n").unwrap_or_else(|| panic!("{who}: {out}"));
        let (parts, largest) = rest.split_once("\n\nLargest symbols:\n").unwrap_or_else(|| panic!("{who}: {out}"));
        assert_eq!(numbers(head), "Size of `app`: N MB on disk, N MB of code and N KB of data (chapter N)", "{who}");
        // Each part with its reason, whatever its place by size.
        let mut lines: Vec<String> = parts
            .lines()
            .map(|l| {
                let name = l.trim_start().split("  ").next().unwrap_or("").to_string();
                let why = l.split_once(" functions").map(|(_, w)| w.to_string()).unwrap_or_default();
                assert!(l.starts_with("  ") && l.contains(" KB  ") || l.contains(" MB  "), "{who}: {l}");
                format!("{name}{why}")
            })
            .collect();
        lines.sort();
        assert!(lines.iter().any(|l| l == "package `util`") && lines.iter().any(|l| l == "program `app`"), "{lines:?}");
        assert_eq!(largest.lines().count(), 20, "{who}");
        assert!(largest.lines().all(|l| l.contains(" KB  ") && l.contains("  [")), "{who}: {largest}");
        // The columns are as wide as their numbers.
        let mut timed: Vec<String> = err
            .lines()
            .filter(|l| l.starts_with("  ") || l.starts_with("Timings"))
            .map(|l| numbers(l).split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        // The phases come longest first, which may differ between the two.
        let last = timed.len().saturating_sub(1);
        if last > 1 {
            timed[1..last].sort();
        }
        reports.push((lines, timed));
    }
    assert_eq!(reports[0], reports[1], "`dovy` (left) and `dovyc` (right) differ");
    assert_eq!(reports[0].1.first().map(String::as_str), Some("Timings of `app`:"));
    assert_eq!(reports[0].1.last().map(String::as_str), Some("total N ms N%"));
    // `[profile.release] size-budget`: a release build over it fails, a
    // dev build does not look.
    write(&app, "dovy.toml", &format!("{manifest}\n[profile.release]\nsize-budget = \"64 KB\"\n"));
    let over: Vec<_> = ["rust", "dovy"]
        .iter()
        .map(|who| {
            let (code, _, err) = run(who, &["build", "--release", "-o", &format!("out-{who}/sized")]);
            build(who, "plain", &[]);
            (code, numbers(&err))
        })
        .collect();
    assert_eq!(over[0], over[1]);
    assert_eq!(over[0].0, Some(1));
    assert!(over[0].1.contains("over its size budget of N bytes ([profile.release] size-budget)"), "{}", over[0].1);
    write(&app, "dovy.toml", &format!("{manifest}\n[profile.release]\nsize-budget = \"1.5 XB\"\n"));
    let bad = run("rust", &["build"]);
    assert_eq!(bad.0, Some(1));
    assert_eq!(run("dovy", &["build"]), bad);
    write(&app, "dovy.toml", manifest);
    // `--cpu` (chapter 23.4): `Simd<T, auto>` is as wide as the processor
    // named allows, in both, and the bill names the processor.
    if cfg!(target_arch = "x86_64") {
        write(
            &app,
            "src/main.dovy",
            "import crypto\n\n@Optimize\nfun total(xs: List<f32>): f32 {\n    var acc = Simd<f32, auto>.splat(0.0)\n    for v in xs.lanes(acc) {\n        acc = acc + v\n    }\n    return acc.sum()\n}\n\nfun main() {\n    let d = Simd<f64, auto>.splat(1.5)\n    print(\"${Simd<f32, auto>.splat(0.0).count} ${d.count}\")\n    var xs: List<f32> = []\n    for i in 0..<64 {\n        xs.add(f32(i))\n    }\n    print(total(xs))\n    print(crypto.sha256(\"a\".bytes()).count)\n}\n",
        );
        let lanes = |who: &str, name: &str, more: &[&str]| -> String {
            build(who, name, more);
            let ran = Command::new(app.join(format!("out-{who}/{name}"))).output().expect("runs");
            String::from_utf8_lossy(&ran.stdout).to_string()
        };
        for (name, more, wanted) in [
            ("base", &[][..], Some("4 2\n2016\n32\n")),
            ("v3", &["--cpu", "x86-64-v3", "--sbom"][..], Some("8 4\n2016\n32\n")),
            ("v3r", &["--release", "--cpu", "x86-64-v3"][..], Some("8 4\n2016\n32\n")),
            // This machine's processor: whatever it has, the same in both.
            ("native", &["--cpu", "native"][..], None),
        ] {
            // A processor without AVX2 cannot run what is built for it.
            if name.starts_with("v3") && !has_avx2() {
                continue;
            }
            let (a, b) = (lanes("rust", name, more), lanes("dovy", name, more));
            assert_eq!(a, b, "{more:?}: `dovy` (left) and `dovyc` (right) differ");
            if let Some(wanted) = wanted {
                assert_eq!(a, wanted, "{more:?}");
            }
            if name == "v3" {
                let bom = same("v3.sbom.json");
                let cpu = bom["metadata"]["properties"].as_array().unwrap().iter().find(|p| p["name"] == "dovy:cpu");
                assert_eq!(cpu.map(|p| p["value"].clone()), Some(serde_json::json!("x86-64-v3")));
            }
        }
        write(&app, "src/main.dovy", source);
    }
    // `[build] embed-sbom`: the bill inside the program, which each reads
    // in the other's program, and the program still runs.
    if cfg!(target_os = "linux") || cfg!(target_os = "macos") {
        write(&app, "dovy.toml", &format!("{manifest}\n[build]\nembed-sbom = true\n"));
        let mut shown = Vec::new();
        for who in ["rust", "dovy"] {
            build(who, "held", &[]);
            assert!(!app.join(format!("out-{who}/held.sbom.json")).exists(), "{who}");
            let ran = Command::new(app.join(format!("out-{who}/held"))).output().expect("runs");
            assert!(String::from_utf8_lossy(&ran.stdout).starts_with("42\n"), "{who}: {ran:?}");
            for reader in ["rust", "dovy"] {
                let out = run(reader, &["sbom", &format!("out-{who}/held")]);
                assert_eq!(out.0, Some(0), "{reader} reads {who}: {}", out.2);
                shown.push(out.1);
            }
        }
        assert!(shown[0].contains("\"bomFormat\": \"CycloneDX\"") && !shown[0].contains("\"hashes\""), "{}", shown[0]);
        assert!(shown.iter().all(|s| *s == shown[0]), "the four readings differ");
    }
}

/// A program that crosses machines, for the cluster manifest (29.8).
const BOOK: &str = r#"import cluster
import cluster.{Cluster, Node}

value Order(item: String, quantity: Int)

enum Status { Open, Shipped(at: Int) }

shared class Book {
    var orders: List<Order> = []

    pub fun place(order: Order): Int {
        orders.add(order)
        return orders.count
    }

    pub fun status(): Status = Status.Open

    pub fun total(): Int = orders.count
}

fun count(on: Cluster, node: Node): Int = on.run(node) { 1 }.ok() ?? 0

fun main() {}
"#;

/// `dovyc build` of what is not one program (chapters 12.5, 12.6, 15.2
/// and 29.8): a C library with its header, a package without a main,
/// the members of a workspace that `--group` and `-p` choose, each with
/// its cluster manifest. The same words and the same files as `dovy`.
#[test]
fn dovyc_builds_libraries_and_members_as_dovy_does() {
    if cfg!(windows) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    // The runtime libraries, without and with `crypto`.
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    write(
        &hello,
        "hello.dovy",
        "import crypto\n\nfun main() {\n    print(crypto.sha256(Bytes.of([u8(1)])).count)\n}\n",
    );
    for file in ["plain.dovy", "hello.dovy"] {
        let built = Command::new(&rust).args(["build", file]).current_dir(&hello).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    }
    // The same projects for each compiler, in `rust` and `dovy`.
    for who in ["rust", "dovy"] {
        let at = base.join(who);
        write(&at, "ml/dovy.toml", "[package]\nname = \"mathlib\"\n\n[lib]\ntype = \"c\"\n");
        write(
            &at,
            "ml/src/lib.dovy",
            "import c \"shapes.h\"\n\n@Export\nfun add(a: Int, b: Int): Int = a + b\n\n@Export(\"ml_length\")\nfun length(text: c.Str): c.Int {\n    var n = 0\n    unsafe {\n        let p = text.bytes()\n        while p.offset(n).read() != 0 {\n            n += 1\n        }\n    }\n    return i32(n)\n}\n\n// Parks, on a fiber of the pool when the caller is a C thread.\n@Export\nfun total(n: Int): Int {\n    var sum = 0\n    for i in 0..<n {\n        sum = sum + i\n    }\n    sleep(1ms)\n    return sum\n}\n\n@Layout(C)\nvalue Stats(count: i64, mean: f64)\n\n@Export\nfun stats(a: f64, b: f64): Stats = Stats(2, (a + b) / 2.0)\n\n// Structs by value both ways, through a C function pointer too.\n@Export\nfun scale(v: shapes.vec3, k: f64): shapes.vec3 {\n    sleep(1ms)\n    return shapes.vec3(v.x * k, v.y * k, v.z * k)\n}\n\n@Export\nfun apply(f: (@Convention(C) (shapes.vec3) -> shapes.vec3)?, v: shapes.vec3): shapes.vec3 {\n    if f != null {\n        return unsafe { f(v) }\n    }\n    return v\n}\n\n// Enums both ways: a C one, and one of the library's.\n@Export\nfun next(c: shapes.color): shapes.color = match c {\n    shapes.color.RED -> shapes.color.BLUE\n    shapes.color.BLUE -> shapes.color.RED\n}\n\n@Layout(C)\npub enum Speed: u8 {\n    Fast = 1\n    Slow = 4\n}\n\n@Export\nfun slower(s: Speed): Speed = Speed.Slow\n",
        );
        write(
            &at,
            "ml/shapes.h",
            "typedef struct { double x, y, z; } vec3;\nvec3 vec3_add(vec3 a, vec3 b);\ntypedef enum { RED = 1, BLUE = 7 } color;\n",
        );
        write(
            &at,
            "ml/main.c",
            "#include <pthread.h>\n#include <stdio.h>\n#include \"mathlib.h\"\n\nstatic int64_t results[4];\n\nstatic double scaled[4];\n\nstatic vec3 neg(vec3 v) { return (vec3){-v.x, -v.y, -v.z}; }\n\nstatic void *worker(void *arg) {\n    intptr_t i = (intptr_t)arg;\n    results[i] = mathlib_total(10 * (i + 1));\n    scaled[i] = mathlib_scale((vec3){1, 2, 3}, (double)i).z;\n    return NULL;\n}\n\nint main(void) {\n    printf(\"%lld %d\\n\", (long long)mathlib_add(40, 2), ml_length(\"hello\"));\n    pthread_t t[4];\n    for (intptr_t i = 0; i < 4; i++) pthread_create(&t[i], NULL, worker, (void *)i);\n    for (int i = 0; i < 4; i++) pthread_join(t[i], NULL);\n    for (int i = 0; i < 4; i++) printf(\"%lld\\n\", (long long)results[i]);\n    printf(\"%lld\\n\", (long long)mathlib_total(100));\n    for (int i = 0; i < 4; i++) printf(\"%g \", scaled[i]);\n    Stats s = mathlib_stats(1.0, 2.0);\n    vec3 v = mathlib_apply(neg, (vec3){1, 2, 3});\n    vec3 w = mathlib_apply(NULL, (vec3){4, 5, 6});\n    printf(\"%lld %g %g %g %g %g\\n\", (long long)s.count, s.mean, v.x, v.z, w.x, w.z);\n    printf(\"%d %d %d\\n\", mathlib_next(RED), mathlib_next(BLUE), mathlib_slower(Speed_Fast));\n    return 0;\n}\n",
        );
        write(
            &at,
            "ws/dovy.toml",
            "[workspace]\nmembers = [\"packages/*\", \"apps/*\"]\n\n[workspace.groups]\nlibs = [\"packages/*\"]\napps = [\"apps/*\"]\ndefault = [\"apps\"]\n",
        );
        write(&at, "ws/packages/util/dovy.toml", "[package]\nname = \"util\"\n");
        write(&at, "ws/packages/util/src/lib.dovy", "pub fun twice(x: Int): Int = x * 2\n");
        write(&at, "ws/packages/extra/dovy.toml", "[package]\nname = \"extra\"\n");
        write(&at, "ws/packages/extra/src/lib.dovy", "pub fun three(): Int = 3\n");
        write(
            &at,
            "ws/apps/hello/dovy.toml",
            "[package]\nname = \"hello\"\n\n[dependencies]\nutil = { path = \"../../packages/util\" }\n",
        );
        write(&at, "ws/apps/hello/src/main.dovy", "import util.twice\n\nfun main() {\n    print(twice(21))\n}\n");
        write(&at, "ws/apps/book/dovy.toml", "[package]\nname = \"book\"\n");
        write(&at, "ws/apps/book/src/main.dovy", BOOK);
        write(&at, "one/h.dovy", "fun main() {\n    print(\"hi\")\n}\n");
    }
    // `who` runs its compiler in `project`: the exit status, and both
    // outputs with the compiler's own folder named `ROOT`.
    let run = |who: &str, project: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let at = base.join(who);
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        let dir = at.join(project);
        let out = cmd.args(args).current_dir(&dir).env("PWD", &dir).env("NO_COLOR", "1").output().expect("runs");
        let shown = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(&at.display().to_string(), "ROOT");
        (out.status.code(), shown(&out.stdout), shown(&out.stderr))
    };
    // Both compilers answer `args` alike; what they said.
    let same = |project: &str, args: &[&str]| -> (Option<i32>, String) {
        let (a, b) = (run("rust", project, args), run("dovy", project, args));
        assert_eq!(a, b, "{project} {args:?}: `dovy` (left) and `dovyc` (right) differ");
        (b.0, b.2)
    };
    let file = |who: &str, rel: &str| -> String {
        let path = base.join(who).join(rel);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    let same_file = |rel: &str| -> String {
        let (a, b) = (file("rust", rel), file("dovy", rel));
        assert_eq!(a, b, "{rel}: `dovy` (left) and `dovyc` (right) differ");
        b
    };

    // A C library: the archive, the shared library and the header, in
    // the build's folder or where `-o` says.
    let (code, said) = same("ml", &["build"]);
    assert_eq!(code, Some(0), "{said}");
    let shared = if cfg!(target_os = "macos") { "libmathlib.dylib" } else { "libmathlib.so" };
    assert_eq!(
        said,
        format!(
            "Built ROOT/ml/target/dev/libmathlib.a\nBuilt ROOT/ml/target/dev/{shared}\nBuilt ROOT/ml/target/dev/include/mathlib.h\n"
        )
    );
    let header = same_file("ml/target/dev/include/mathlib.h");
    assert!(header.contains("vec3 mathlib_apply(vec3 (*f)(vec3), vec3 v);"), "{header}");
    same_file("ml/target/dev/mathlib.exports");
    let (code, said) = same("ml", &["build", "--release", "-o", "out"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("Built out/include/mathlib.h"), "{said}");
    same_file("ml/out/include/mathlib.h");
    // C calls the library `dovyc` built, linked either way.
    let ml = base.join("dovy/ml");
    let expected = "42 5\n45\n190\n435\n780\n4950\n0 3 6 9 2 1.5 -1 -3 4 6\n7 1 4\n";
    for (folder, how) in [("target/dev", "static"), ("out", "static"), ("target/dev", "shared")] {
        let lib = ml.join(folder);
        let program = ml.join(format!("main-{how}"));
        let mut cc = Command::new("cc");
        cc.arg(ml.join("main.c"))
            .arg(format!("-I{}", lib.join("include").display()))
            .arg(format!("-I{}", ml.display()));
        if how == "static" {
            cc.arg(lib.join("libmathlib.a"));
        } else {
            cc.arg(format!("-L{}", lib.display())).arg("-lmathlib").arg(format!("-Wl,-rpath,{}", lib.display()));
        }
        cc.arg("-o").arg(&program);
        if cfg!(target_os = "linux") {
            cc.args(["-lpthread", "-ldl", "-lm"]);
        }
        let out = cc.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let ran = Command::new(&program).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&ran.stdout), expected, "{folder} {how}");
    }
    let (code, said) = same("ml", &["run"]);
    assert_eq!(code, Some(1));
    assert!(said.contains("is a C library, which has nothing to run"), "{said}");

    // A workspace: its default group, a group of packages (checked, with
    // nothing to link), every member, one member.
    let (code, said) = same("ws", &["build"]);
    assert_eq!(code, Some(0), "{said}");
    assert_eq!(said, "Built ROOT/ws/apps/book/target/dev/book\nBuilt ROOT/ws/apps/hello/target/dev/hello\n");
    let (code, said) = same("ws", &["build", "--group", "libs"]);
    assert_eq!((code, said.as_str()), (Some(0), "Checked package `extra`\nChecked package `util`\n"));
    let (code, said) = same("ws", &["build", "--group", "libs,default"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.starts_with("Checked package `extra`\n"), "{said}");
    assert!(said.ends_with("Built ROOT/ws/apps/hello/target/dev/hello\n"), "{said}");
    let (code, said) = same("ws", &["build", "-p", "hello", "--release"]);
    assert_eq!((code, said.as_str()), (Some(0), "Built ROOT/ws/apps/hello/target/release/hello\n"));
    let (code, said) = same("ws", &["build", "-p", "hello"]);
    assert_eq!((code, said.as_str()), (Some(0), "Built ROOT/ws/apps/hello/target/dev/hello\n"));
    let (code, said) = same("ws", &["build", "--package", "util"]);
    assert_eq!((code, said.as_str()), (Some(0), "Checked package `util`\n"));
    let (code, said) = same("ws/packages/extra", &["build"]);
    assert_eq!((code, said.as_str()), (Some(0), "Checked package `extra`\n"));
    // Members are built several at once, and one at a time when asked:
    // the output is the same.
    let (code, together) = same("ws", &["build", "--group", "all", "--jobs", "4"]);
    assert_eq!(code, Some(0), "{together}");
    let (code, in_turn) = same("ws", &["build", "--group", "all", "-j", "1"]);
    assert_eq!(code, Some(0), "{in_turn}");
    assert_eq!(together, in_turn);
    assert_eq!(
        together,
        "Checked package `extra`\nChecked package `util`\nBuilt ROOT/ws/apps/book/target/dev/book\nBuilt ROOT/ws/apps/hello/target/dev/hello\n"
    );
    let (_, together) = same("ws", &["check", "--group", "all", "--jobs", "3"]);
    let (_, in_turn) = same("ws", &["check", "--group", "all", "--jobs", "1"]);
    assert_eq!(together, in_turn);
    // The members keep one cache of what they compiled, at the root.
    for (who, cache) in [("rust", "cache"), ("dovy", "dovyc-cache")] {
        let at = base.join(who).join("ws");
        assert!(at.join("target/dev").join(cache).is_dir(), "{who}: no shared cache");
        for member in ["apps/book", "apps/hello"] {
            assert!(at.join(member).join("target/dev").is_dir(), "{who}: {member} was not built");
            assert!(!at.join(member).join("target/dev").join(cache).exists(), "{who}: {member} has its own cache");
        }
    }
    // `check` covers the same members, naming each before its problems;
    // one member is checked as if alone.
    let (code, said) = same("ws", &["check"]);
    assert_eq!((code, said.as_str()), (Some(0), "Checking ROOT/ws/apps/book\nChecking ROOT/ws/apps/hello\n"));
    let (code, said) = same("ws", &["check", "--group", "all"]);
    assert_eq!(code, Some(0), "{said}");
    assert_eq!(said.matches("Checking ").count(), 4, "{said}");
    let (code, said) = same("ws", &["check", "-p", "util"]);
    assert_eq!((code, said.as_str()), (Some(0), ""));
    let (code, said) = same("ws", &["check", "-p", "hello", "--json"]);
    assert_eq!((code, said.as_str()), (Some(0), ""));
    for (args, why) in [
        (&["check", "--group", "nope"][..], "the workspace has no group `nope`"),
        (
            &["check", "--watch"][..],
            "`dovy check --watch` follows one program; choose a member of the workspace with `-p`",
        ),
        (
            &["check", "--json"][..],
            "`dovy check --json` follows one program; choose a member of the workspace with `-p`",
        ),
    ] {
        let (code, said) = same("ws", args);
        assert_eq!(code, Some(1), "{args:?}: {said}");
        assert!(said.contains(why), "{args:?}: {said}");
    }
    // A member with a mistake fails the check, and the others are still
    // checked.
    for who in ["rust", "dovy"] {
        write(&base.join(who), "ws/packages/extra/src/lib.dovy", "pub fun three(): Int = \"3\"\n");
    }
    let (code, said) = same("ws", &["check", "--group", "libs"]);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.starts_with("Checking ROOT/ws/packages/extra\nerror: expected `Int`, found `String`"), "{said}");
    assert!(said.ends_with("Checking ROOT/ws/packages/util\n"), "{said}");
    // A failing member does not stop the others, however many at once.
    for jobs in ["1", "4"] {
        let (code, said) = same("ws", &["build", "--group", "all", "--jobs", jobs]);
        assert_eq!(code, Some(1), "{said}");
        assert!(said.starts_with("error: expected `Int`, found `String`"), "{said}");
        assert!(said.ends_with("Built ROOT/ws/apps/hello/target/dev/hello\n"), "{said}");
    }
    for who in ["rust", "dovy"] {
        write(&base.join(who), "ws/packages/extra/src/lib.dovy", "pub fun three(): Int = 3\n");
    }
    // What every project shares is changed by one compiler at a time: a
    // project with a dependency waits for the lock of the shared folder,
    // and says so when the wait is long.
    for who in ["rust", "dovy"] {
        let home = base.join(who).join("home");
        std::fs::create_dir_all(&home).expect("home");
        let held = std::fs::File::options().create(true).append(true).open(home.join(".lock")).expect("lock");
        held.lock().expect("locked");
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        let dir = base.join(who).join("ws/apps/hello");
        let child = cmd
            .arg("check")
            .current_dir(&dir)
            .env("PWD", &dir)
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", &home)
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("starts");
        std::thread::sleep(std::time::Duration::from_millis(1800));
        held.unlock().expect("unlocked");
        let out = child.wait_with_output().expect("ends");
        let said = String::from_utf8_lossy(&out.stderr).replace(&home.display().to_string(), "HOME");
        assert_eq!(
            (out.status.code(), said.as_str()),
            (Some(0), "Waiting for another dovy that is using HOME\n"),
            "{who}"
        );
    }
    // What is refused.
    for args in [
        &["build", "--group", "nope"][..],
        &["build", "-p", "nope"],
        &["build", "--group", "all", "-o", "x"],
        &["build", "apps/hello/src/main.dovy", "-p", "hello"],
        &["run", "--group", "apps"],
        &["run", "-p", "util"],
    ] {
        let (code, said) = same("ws", args);
        assert_eq!(code, Some(1), "{args:?}: {said}");
        assert!(said.starts_with("error: "), "{args:?}: {said}");
    }
    let (code, said) = same("one", &["build", "--group", "all"]);
    assert_eq!(code, Some(1));
    assert!(said.contains("is in none"), "{said}");
    // One member is run.
    for who in ["rust", "dovy"] {
        let (code, out, err) = run(who, "ws", &["run", "-p", "hello"]);
        assert_eq!((code, out.as_str()), (Some(0), "42\n"), "{who}: {err}");
    }

    // The cluster manifest of each member is its own, written again by
    // a build that has nothing else to do.
    let mut saved = String::new();
    for _ in 0..2 {
        let (code, said) = same("ws", &["build", "--group", "apps", "--cluster-manifest"]);
        assert_eq!(code, Some(0), "{said}");
        let book = same_file("ws/apps/book/target/dev/book.cluster-manifest");
        assert!(
            book.contains("method Book.place(order: Order) -> Int\n") && book.contains("task t0() -> Int\n"),
            "{book}"
        );
        assert_eq!(same_file("ws/apps/hello/target/dev/hello.cluster-manifest"), "dovy-cluster-manifest 1\n");
        saved = book;
        std::fs::remove_file(base.join("dovy/ws/apps/book/target/dev/book.cluster-manifest")).unwrap();
        std::fs::remove_file(base.join("rust/ws/apps/book/target/dev/book.cluster-manifest")).unwrap();
    }

    // `cluster manifest` and `cluster check` (29.8): a program, a project
    // and a saved manifest, compared both ways.
    for who in ["rust", "dovy"] {
        let at = base.join(who).join("cl");
        write(&at, "old.dovy", BOOK);
        let new = BOOK
            .replace("value Order(item: String, quantity: Int)", "value Order(item: String, quantity: Int, rush: Bool)")
            .replace("Shipped(at: Int) }", "Shipped(at: Int), Lost }")
            .replace("pub fun total(): Int = orders.count", "pub fun count(): Int = orders.count");
        assert_ne!(new, BOOK);
        write(&at, "new.dovy", &new);
        write(&at, "saved.cluster-manifest", &saved);
    }
    let both = |args: &[&str]| -> (Option<i32>, String, String) {
        let (a, b) = (run("rust", "cl", args), run("dovy", "cl", args));
        assert_eq!(a, b, "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        b
    };
    let (code, out, _) = both(&["cluster", "manifest", "old.dovy"]);
    assert_eq!(code, Some(0));
    assert!(out.starts_with("dovy-cluster-manifest 1\nmethod Book.place(order: Order) -> Int\n"), "{out}");
    let (code, out, _) = both(&["cluster", "manifest", "../ws/apps/hello"]);
    assert_eq!((code, out.as_str()), (Some(0), "dovy-cluster-manifest 1\n"));
    let (code, out, _) = both(&["cluster", "check", "old.dovy", "new.dovy"]);
    assert_eq!(code, Some(1));
    assert_eq!(out.lines().count(), 4, "{out}");
    assert!(out.contains("type `Status` changed: old to new is compatible; new to old is not"), "{out}");
    let (code, out, _) = both(&["cluster", "check", "new.dovy", "saved.cluster-manifest"]);
    assert_eq!(code, Some(1));
    assert!(out.contains("method `Book.total` is new"), "{out}");
    let (code, out, _) = both(&["cluster", "check", "saved.cluster-manifest", "old.dovy"]);
    assert_eq!((code, out.as_str()), (Some(0), "the two builds agree on every remote method, task and value\n"));
    let (code, _, err) = both(&["cluster", "manifest"]);
    assert_eq!(code, Some(1));
    assert!(err.starts_with("error: no dovy.toml in"), "{err}");

    // A single file: beside the working directory's files, a release
    // build in `release`, or where `-o` says.
    let (code, said) = same("one", &["build", "h.dovy"]);
    assert_eq!((code, said.as_str()), (Some(0), "Built ROOT/one/h\n"));
    let (code, said) = same("one", &["build", "h.dovy", "--release", "--sbom", "none"]);
    assert_eq!((code, said.as_str()), (Some(0), "Built ROOT/one/release/h\n"));
    let (code, said) = same("one", &["build", "h.dovy", "-o", "out/x", "--cluster-manifest"]);
    assert_eq!((code, said.as_str()), (Some(0), "Built out/x\n"));
    assert_eq!(same_file("one/out/x.cluster-manifest"), "dovy-cluster-manifest 1\n");
    for who in ["rust", "dovy"] {
        for program in ["h", "release/h", "out/x"] {
            assert!(base.join(who).join("one").join(program).is_file(), "{who}: no {program}");
        }
    }
}

/// A project with migrations and a repository (chapter 24.6).
const TODOS: &str = r#"import sql
import sql.{Crud}

@Table("todos")
value Todo(@Id(generated = true) id: Int, title: String, done: Bool)

@Repository
trait TodoRepo : Crud<Todo, Int> {
    fun findByDoneFalse(): Result<List<Todo>>

    @Query("select id, title, done from todos where title like ? order by id")
    fun titled(pattern: String): Result<List<Todo>>
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.migrate("migrations")?
    let repo: any TodoRepo = TodoRepoImpl(db)
    repo.insert(Todo(0, "milk", false))?
    repo.insert(Todo(0, "bread", true))?
    print((repo.findByDoneFalse()?).map { it.title })
    print((repo.titled("b%")?).map { it.title })
    return Ok(())
}
"#;

/// `dovyc db` (chapter 24.6) answers as `dovy db` and leaves the same
/// files, and a build by `dovyc` checks the repositories against the
/// schema the migrations build, with the same errors.
#[test]
fn dovyc_manages_migrations_as_dovy_does() {
    if cfg!(windows) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built = Command::new(&rust).args(["build", "plain.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    // The standard library's SQL uses `crypto`: its runtime too.
    write(
        &hello,
        "sealed.dovy",
        "import crypto\n\nfun main() {\n    print(crypto.sha256(Bytes.of([u8(1)])).count)\n}\n",
    );
    let built = Command::new(&rust).args(["build", "sealed.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let first = "create table todos (id integer primary key, title text not null);\n";
    for who in ["rust", "dovy"] {
        let at = base.join(who);
        write(&at, "dovy.toml", "[package]\nname = \"todos\"\n");
        write(&at, "migrations/0001_create_todos.sql", first);
        write(&at, "migrations/0002_add_done.sql", "alter table todos add column done boolean;\n");
        write(&at, "src/main.dovy", TODOS);
    }
    // `who` runs its compiler in its project: the exit status and both
    // outputs, with the project's folder named `ROOT`.
    let run = |who: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let at = base.join(who);
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        let out = cmd.args(args).current_dir(&at).env("PWD", &at).env("NO_COLOR", "1").output().expect("runs");
        let shown = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(&at.display().to_string(), "ROOT");
        (out.status.code(), shown(&out.stdout), shown(&out.stderr))
    };
    // Both compilers answer `args` alike: the status and what was printed.
    let same = |args: &[&str]| -> (Option<i32>, String, String) {
        let (a, b) = (run("rust", args), run("dovy", args));
        assert_eq!(a, b, "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        b
    };
    // The same change to a file of both projects.
    let put = |rel: &str, text: &str| {
        for who in ["rust", "dovy"] {
            write(&base.join(who), rel, text);
        }
    };

    let (code, out, _) = same(&["db", "status"]);
    assert_eq!(code, Some(0));
    assert_eq!(
        out,
        " pending  migrations/0001_create_todos.sql\n pending  migrations/0002_add_done.sql\n\ntable todos (id, title, done)\n"
    );
    let (code, out, _) = same(&["db", "migrate"]);
    assert_eq!(code, Some(0));
    assert_eq!(out, "applied migrations/0001_create_todos.sql\napplied migrations/0002_add_done.sql\n");
    assert_eq!(same(&["db", "migrate"]).1, "nothing to apply: 2 migration(s), all applied\n");
    let (code, out, _) = same(&["db", "new", "Add due date"]);
    assert_eq!((code, out.as_str()), (Some(0), "created migrations/0003_add_due_date.sql\n"));
    put("migrations/0003_add_due_date.sql", "alter table todos add column due integer;\n");
    let (_, out, _) = same(&["db", "status"]);
    assert!(
        out.contains(" applied  migrations/0002_add_done.sql\n pending  migrations/0003_add_due_date.sql\n"),
        "{out}"
    );
    assert!(out.ends_with("table todos (id, title, done, due)\n"), "{out}");
    // An applied migration that changed is refused, and shown.
    put("migrations/0001_create_todos.sql", "create table todos (id integer primary key);\n");
    let (code, _, err) = same(&["db", "migrate"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("migrations/0001_create_todos.sql changed after it was applied"), "{err}");
    let (_, out, _) = same(&["db", "status"]);
    assert!(out.starts_with("changed since applied  migrations/0001_create_todos.sql\n"), "{out}");
    put("migrations/0001_create_todos.sql", first);

    let (code, out, _) = same(&["db", "queries"]);
    assert_eq!(code, Some(0));
    assert!(out.starts_with("TodoRepo\n  find\n    select id, title, done from todos where id = ?\n"), "{out}");
    assert!(out.contains("  titled\n    select id, title, done from todos where title like ? order by id\n"), "{out}");
    // The mapped types against the migrations: a column no longer
    // mapped, then new columns, a renamed one and new tables.
    let (code, out, _) = same(&["db", "diff"]);
    assert_eq!(code, Some(0));
    assert!(
        out.starts_with("created migrations/0004_update_schema.sql\n  -- `Todo` no longer maps the column `due`"),
        "{out}"
    );
    for who in ["rust", "dovy"] {
        for file in ["migrations/0003_add_due_date.sql", "migrations/0004_update_schema.sql", "target/db/applied"] {
            std::fs::remove_file(base.join(who).join(file)).unwrap();
        }
    }
    assert_eq!(same(&["db", "diff"]).1, "the migrations match the mapped types\n");
    let model = TODOS
        .replace(
            "value Todo(@Id(generated = true) id: Int, title: String, done: Bool)",
            "value Todo(@Id(generated = true) id: Int, @Renamed(\"title\") label: String, done: Bool, due: Int?, @Embedded owner: Owner, @ManyToMany(through = \"todo_tags\") tags: Rel<List<Tag>> = Rel())\n\nvalue Owner(name: String, email: String?)\n\n@Table(\"tags\")\nvalue Tag(@Id id: Int, label: String)",
        )
        .replace("import sql.{Crud}", "import sql.{Crud, Rel}");
    assert_ne!(model, TODOS);
    put("src/main.dovy", &model);
    let (code, _, err) = same(&["db", "diff", "tags and owners"]);
    assert_eq!(code, Some(0), "{err}");
    let written =
        |who: &str| std::fs::read_to_string(base.join(who).join("migrations/0003_tags_and_owners.sql")).unwrap();
    assert_eq!(written("rust"), written("dovy"));
    assert!(written("dovy").contains("create table todo_tags (todoId integer not null, tagId integer not null);\n"));
    assert!(written("dovy").contains("create index ix_todo_tags_todoid on todo_tags (todoId);\n"));
    assert!(written("dovy").contains("-- down\ndrop table tags;\n"));
    assert_eq!(same(&["db", "diff"]).1, "the migrations match the mapped types\n");
    for who in ["rust", "dovy"] {
        std::fs::remove_file(base.join(who).join("migrations/0003_tags_and_owners.sql")).unwrap();
    }
    // In a dialect's types.
    let (code, _, err) = same(&["db", "diff", "for postgres", "--dialect", "postgres"]);
    assert_eq!(code, Some(0), "{err}");
    let written = |who: &str| std::fs::read_to_string(base.join(who).join("migrations/0003_for_postgres.sql")).unwrap();
    assert_eq!(written("rust"), written("dovy"));
    assert!(written("dovy").contains("create table tags (id bigint primary key, label text not null);\n"));
    for who in ["rust", "dovy"] {
        std::fs::remove_file(base.join(who).join("migrations/0003_for_postgres.sql")).unwrap();
    }
    let (code, _, err) = same(&["db", "diff", "--dialect", "oracle"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("`oracle` is not a dialect"), "{err}");
    put("src/main.dovy", TODOS);

    // The development ledger: validate, undo, repair and baseline.
    assert_eq!(same(&["db", "migrate"]).0, Some(0));
    assert_eq!(
        same(&["db", "validate"]),
        (Some(0), "the development ledger matches the migrations\n".into(), String::new())
    );
    let (code, _, err) = same(&["db", "undo"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("has no `-- down` section"), "{err}");
    put(
        "migrations/0002_add_done.sql",
        "alter table todos add column done boolean;\n-- down\nalter table todos drop column done;\n",
    );
    let (code, out, _) = same(&["db", "undo"]);
    assert_eq!(
        (code, out.as_str()),
        (Some(0), "undid migrations/0002_add_done.sql (development ledger: run it with --url to change a database)\n")
    );
    let (code, _, _) = same(&["db", "migrate"]);
    assert_eq!(code, Some(0));
    put(
        "migrations/0001_create_todos.sql",
        "create table todos (id integer primary key, title text not null, done boolean);\n",
    );
    let (code, _, err) = same(&["db", "validate"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("does not match the migrations"), "{err}");
    let (code, out, _) = same(&["db", "repair"]);
    assert_eq!(code, Some(0));
    assert!(out.contains("took the new checksum of migrations/0001_create_todos.sql"), "{out}");
    assert_eq!(same(&["db", "repair"]).1, "nothing to repair\n");
    put("migrations/0001_create_todos.sql", first);
    same(&["db", "repair"]);
    for who in ["rust", "dovy"] {
        std::fs::remove_file(base.join(who).join("target/db/applied")).unwrap();
    }
    let (code, out, _) = same(&["db", "baseline", "1"]);
    assert_eq!(code, Some(0));
    assert!(out.starts_with("baselined at 1: 1 migration(s) taken as applied"), "{out}");
    let (_, out, _) = same(&["db", "status"]);
    assert!(out.contains(" pending  migrations/0002_add_done.sql\n"), "{out}");
    for who in ["rust", "dovy"] {
        std::fs::remove_file(base.join(who).join("target/db/applied")).unwrap();
    }
    put("migrations/0002_add_done.sql", "alter table todos add column done boolean;\n");

    // What is refused: a name with no letter, migrations that build no
    // schema.
    let (code, _, err) = same(&["db", "new", "___"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("is not a migration name"), "{err}");
    let (code, out, _) = same(&["db", "new", "Été 2026!"]);
    assert_eq!((code, out.as_str()), (Some(0), "created migrations/0003_t__2026.sql\n"));
    put("migrations/0009_bad.sql", "create table (x);\n");
    for args in [&["db", "status"][..], &["db", "migrate"], &["db", "diff"]] {
        let (code, _, err) = same(args);
        assert_eq!(code, Some(1), "{args:?}");
        assert!(err.contains("migrations/0009_bad.sql: `create table` without a name"), "{args:?}: {err}");
    }
    for who in ["rust", "dovy"] {
        std::fs::remove_file(base.join(who).join("migrations/0009_bad.sql")).unwrap();
        std::fs::remove_file(base.join(who).join("migrations/0003_t__2026.sql")).unwrap();
    }

    // A build checks the repositories against the schema: a column and a
    // table the migrations do not make, a field the table has not.
    for (from, to, said) in [
        (
            "where title like",
            "where titel like",
            "`titled`: the table `todos` has no column `titel`; did you mean `title`?",
        ),
        (
            "from todos where",
            "from todo where",
            "`titled`: no migration creates the table `todo`; did you mean `todos`?",
        ),
        ("done: Bool)", "done: Bool, due: Int)", "`Todo` has a field `due`, which the table `todos` has not"),
        ("@Table(\"todos\")", "@Table(\"tasks\")", "`Todo` is mapped to the table `tasks`, which no migration creates"),
        (
            "@Table(\"todos\")",
            "@Filter(\"open\", \"doen = false\")\n@Table(\"todos\")",
            "the condition of `@Filter` on `Todo`, `doen = false`: the table `todos` has no column `doen`; did you mean `done`?",
        ),
    ] {
        let changed = TODOS.replace(from, to);
        assert_ne!(changed, TODOS);
        put("src/main.dovy", &changed);
        let (code, _, err) = same(&["build"]);
        assert_eq!(code, Some(1), "{from}");
        assert!(err.contains(said), "{from}: {err}");
    }
    put("src/main.dovy", TODOS);
    for who in ["rust", "dovy"] {
        let (code, out, err) = run(who, &["run"]);
        assert_eq!((code, out.as_str()), (Some(0), "[milk]\n[bread]\n"), "{who}: {err}");
    }
}

/// The notebook kernel over `dovyc` (chapter 18.7): cells run once, in one
/// process that keeps their values, as `python.rs` checks over `dovy`.
#[test]
fn dovyc_keeps_a_notebook_in_one_process() {
    let python = ["python3", "python"]
        .into_iter()
        .find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()));
    let (Some(python), true) = (python, cfg!(any(target_os = "macos", all(target_os = "linux", target_env = "gnu"))))
    else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    // The runtime `dovyc` links is the one `dovy` embeds.
    write(&base, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built =
        Command::new(env!("CARGO_BIN_EXE_dovy")).args(["build", "plain.dovy"]).current_dir(&base).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    for mode in [&[][..], &["fallback"]] {
        let work = base.join(format!("work{}", mode.len()));
        std::fs::create_dir_all(&work).unwrap();
        let out = Command::new(python)
            .arg(root().join("src/compiler-rs/dovy_cli/tests/jupyter_session.py"))
            .arg(root().join("src/compiler/src/jupyter_kernel.py"))
            .arg(&work)
            .args(mode)
            .env("DOVY_EXE", &exe)
            .env("DOVY_STD", root().join("src/std"))
            .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
            .env("DOVY_RUNTIME_DIR", base.join(".dovy-build"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// `dovyc jupyter` (chapter 18.7) runs a notebook's cells as `dovy
/// jupyter` does: the same script, the same output for each cell, the
/// same cells kept, and the same kernel installed.
#[test]
fn dovyc_runs_notebook_cells_as_dovy_does() {
    if cfg!(windows) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built = Command::new(&rust).args(["build", "plain.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    // `who` runs its compiler with `input`: the exit status and both outputs.
    let run = |who: &str, args: &[&str], input: &str| -> (Option<i32>, String, String) {
        use std::io::Write;
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        let mut child = cmd
            .args(args)
            .current_dir(&base)
            .env("NO_COLOR", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("runs");
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        let shown = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(&format!("{who}-prefix"), "WHO-prefix");
        (out.status.code(), shown(&out.stdout), shown(&out.stderr))
    };
    // One cell through both compilers, each with its own notebook.
    let cell = |action: &str, code: &str| -> (Option<i32>, String, String) {
        let a = run("rust", &["jupyter", action, "--state", "rust-notebook"], code);
        let b = run("dovy", &["jupyter", action, "--state", "dovy-notebook"], code);
        assert_eq!(a, b, "{action} of {code:?}: `dovy` (left) and `dovyc` (right) differ");
        b
    };

    let (code, out, err) = cell("cell", "let x = 20\nfun twice(n: Int): Int = n * 2\nprint(\"hello\")\n");
    assert_eq!((code, out.as_str()), (Some(0), "hello\n"), "{err}");
    let (_, script, _) = cell("script", "let x = twice(x) + 2\nx\n");
    assert!(script.contains("jupyter.show(\nx\n)") && script.contains("if true {"), "{script}");
    let (code, out, err) = cell("cell", "let x = twice(x) + 2\nx\n");
    assert_eq!((code, out.as_str()), (Some(0), "42\n"), "{err}");
    // A cell that does not compile, one that does not parse and one that
    // fails while it runs are reported alike and are not kept.
    let (code, _, err) = cell("cell", "let y = missing\n");
    assert_eq!(code, Some(1));
    assert!(err.contains("cannot find `missing`"), "{err}");
    let (code, _, err) = cell("cell", "let = \n");
    assert_eq!(code, Some(1));
    assert!(err.contains("(cell 3, line 1)"), "{err}");
    assert_eq!(cell("cell", "print(1 / (x - x))\n").0, Some(1));
    assert_eq!(cell("cell", "  \n"), (Some(0), String::new(), String::new()));
    // A declaration made again replaces the earlier one in the cells run
    // again too; imports, types and extensions are kept.
    // One import, by whichever of its names each cell writes it: not kept.
    let (_, script, _) = cell(
        "script",
        "import dovy.jupyter\nimport json\nimport dovy.json\nimport dovy.format.json\nimport dovy.cache\nimport cache\nimport dovy.caching\n",
    );
    assert!(script.starts_with("import jupyter\nimport json\nimport dovy.cache\nimport cache\n\n"), "{script}");
    let (code, out, err) = cell("cell", "import dovy.jupyter\nimport dovy.math\nx - 1\n");
    assert_eq!((code, out.as_str()), (Some(0), "41\n"), "{err}");
    let (code, out, err) = cell("cell", "import math\nfun twice(n: Int): Int = n * 3\n\"${twice(x)}\"\n");
    assert_eq!((code, out.as_str()), (Some(0), "186\n"), "{err}");
    let more = "value P(a: Int)\nextend Int {\n    fun dbl(): Int = self * 2\n}\nfor i in 0..<2 {\n    print(i)\n}\n[P(1).a, 2].map { it.dbl() }\n";
    let (code, out, err) = cell("cell", more);
    assert_eq!((code, out.as_str()), (Some(0), "0\n1\n[2, 4]\n"), "{err}");
    let kept = |who: &str| -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = std::fs::read_dir(base.join(format!("{who}-notebook")))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "dovy"))
            .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
            .collect();
        files.sort();
        files
    };
    assert_eq!(kept("rust"), kept("dovy"));
    assert_eq!(kept("dovy").len(), 6, "five cells and the notebook's script");

    // The script an editor sees while a cell is written, which the kernel
    // gives `dovy lsp` for completion and inspection: the cursor's place
    // in characters, then the kept cells and the cell as typed.
    let view = |code: &str, cursor: usize| {
        let c = cursor.to_string();
        let a = run("rust", &["jupyter", "compose", "--state", "rust-notebook", "--cursor", &c], code);
        let b = run("dovy", &["jupyter", "compose", "--state", "dovy-notebook", &format!("--cursor={c}")], code);
        assert_eq!(a, b, "compose of {code:?}: `dovy` (left) and `dovyc` (right) differ");
        b
    };
    let (code, out, err) = view("import text\nlet é = x.\n", 22);
    assert_eq!(code, Some(0), "{err}");
    let (at, text) = out.split_once('\n').unwrap();
    assert!(text.starts_with("import text\nimport jupyter\n") && !text.contains("dovy-cell"), "{text}");
    assert!(text.chars().take(at.parse().unwrap()).collect::<String>().ends_with("if true {\nlet é = x."), "{text}");
    let (_, out, _) = view("import te", 9);
    let (at, text) = out.split_once('\n').unwrap();
    assert_eq!(text.chars().take(at.parse().unwrap()).collect::<String>(), "import te");
    assert_eq!(run("dovy", &["jupyter", "compose", "--state", "dovy-notebook"], "").0, Some(2));

    // The kernel installed: the same Python file, and a spec that names
    // the compiler that wrote it (and, for `dovyc`, where its library is).
    let a = run("rust", &["jupyter", "install", "--prefix", "rust-prefix"], "");
    let b = run("dovy", &["jupyter", "install", "--prefix=dovy-prefix"], "");
    assert_eq!(a, b);
    assert_eq!(a.1, "Installed the Dovy kernel in WHO-prefix/share/jupyter/kernels/dovy\n");
    let installed = |who: &str, name: &str| {
        std::fs::read_to_string(base.join(format!("{who}-prefix/share/jupyter/kernels/dovy")).join(name)).unwrap()
    };
    assert_eq!(installed("rust", "jupyter_kernel.py"), installed("dovy", "jupyter_kernel.py"));
    let spec = installed("dovy", "kernel.json");
    let places = format!(
        ", \"DOVY_STD\": \"{}\", \"DOVY_PRELUDE\": \"{}\", \"DOVY_RUNTIME_DIR\": \"{}\"",
        root().join("src/std").display(),
        root().join("src/compiler-rs/dovy_hir/src").display(),
        hello.join(".dovy-build").display()
    );
    assert!(spec.contains(&places), "{spec}");
    let as_rust = spec
        .replace(&places, "")
        .replace(&exe.display().to_string(), &rust.display().to_string())
        .replace("dovy-prefix", "rust-prefix");
    assert_eq!(as_rust, installed("rust", "kernel.json"));
    // What is not a `jupyter` command is a usage error for both.
    assert_eq!(run("rust", &["jupyter", "nope"], "").0, Some(2));
    assert_eq!(run("dovy", &["jupyter", "nope"], "").0, Some(2));
    assert_eq!(run("dovy", &["jupyter", "cell"], "").0, Some(2));
}

/// One side of a debug session: an adapter (`dovy dap` or `dovyc dap`),
/// the messages it sent and the requests made of it.
struct Debugging {
    child: std::process::Child,
    input: Option<std::process::ChildStdin>,
    messages: std::sync::mpsc::Receiver<serde_json::Value>,
    seq: i64,
    /// What the adapter said it can do.
    can: serde_json::Value,
}

impl Debugging {
    fn send(&mut self, command: &str, arguments: serde_json::Value) -> i64 {
        use std::io::Write;
        self.seq += 1;
        let body = serde_json::to_vec(
            &serde_json::json!({ "seq": self.seq, "type": "request", "command": command, "arguments": arguments }),
        )
        .unwrap();
        let input = self.input.as_mut().unwrap();
        write!(input, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        input.write_all(&body).unwrap();
        input.flush().unwrap();
        self.seq
    }

    fn wait(&self, what: &str, matches: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
        loop {
            let m = self
                .messages
                .recv_timeout(std::time::Duration::from_secs(120))
                .unwrap_or_else(|_| panic!("no {what} from the adapter"));
            if matches(&m) {
                return m;
            }
        }
    }

    /// The answer to a request, failed or not.
    fn answer(&mut self, command: &str, arguments: serde_json::Value) -> serde_json::Value {
        let seq = self.send(command, arguments);
        self.wait(command, |m| m["type"] == "response" && m["request_seq"] == seq)
    }

    fn request(&mut self, command: &str, arguments: serde_json::Value) -> serde_json::Value {
        let r = self.answer(command, arguments);
        assert_eq!(r["success"], true, "{command}: {r}");
        r["body"].clone()
    }

    /// Ends the session: the adapter's exit status. The adapter leaves
    /// even when lldb-dap does not.
    fn end(mut self) -> Option<i32> {
        self.send("disconnect", serde_json::json!({ "terminateDebuggee": true }));
        self.input.take();
        self.child.wait().unwrap().code()
    }
}

impl Drop for Debugging {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `dovyc dap` (chapter 20.2) serves a debug session as `dovy dap` does:
/// it builds the program a launch names, stops on a line, shows the stack
/// and Dovy values, lists parked fibers as threads, and answers a launch
/// of a program that does not compile with the same error.
#[test]
fn dovyc_serves_a_debug_session_as_dovy_does() {
    use serde_json::{Value, json};
    if cfg!(windows) {
        // The session is driven through lldb-dap, which reads DWARF.
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built = Command::new(&rust).args(["build", "plain.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    for who in ["rust", "dovy"] {
        let at = base.join(who);
        write(
            &at,
            "prog.dovy",
            "value Point(x: Int, y: Int)\n\nfun add(a: Int, b: Int): Int {\n    let sum = a + b\n    return sum\n}\n\nfun main() {\n    let name = \"Dovy\"\n    var total = 0\n    let p = Point(3, 4)\n    for i in 1..3 {\n        total = add(total, i)\n    }\n    print(\"$name $total ${p.x}\")\n}\n",
        );
        write(
            &at,
            "fibers.dovy",
            "fun waitFor(jobs: Channel<Int>): Int {\n    let job = jobs.receive() ?? 0\n    return job\n}\n\nfun stopHere(n: Int): Int = n + 1\n\nfun main() {\n    let jobs = Channel<Int>(capacity = 2)\n    let a = async { waitFor(jobs) }\n    let b = async { waitFor(jobs) }\n    sleep(50ms)\n    print(stopHere(1))\n    jobs.send(1)\n    jobs.send(2)\n    print(await a + await b)\n}\n",
        );
        write(&at, "bad.dovy", "fun main() {\n    print(missing)\n}\n");
    }
    // An adapter started and initialized, or None without `lldb-dap`.
    let start = |who: &str| -> Option<Debugging> {
        use std::io::{BufRead, BufReader, Read};
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        let mut child = cmd
            .arg("dap")
            .current_dir(base.join(who))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", base.join("home"))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let input = child.stdin.take();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let line = line.trim();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.strip_prefix("Content-Length:") {
                        length = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                if reader.read_exact(&mut body).is_err() || tx.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    return;
                }
            }
        });
        let mut s = Debugging { child, input, messages: rx, seq: 0, can: Value::Null };
        s.send(
            "initialize",
            json!({ "clientID": "dovy-test", "adapterID": "dovy", "pathFormat": "path", "linesStartAt1": true, "columnsStartAt1": true }),
        );
        let Ok(first) = s.messages.recv_timeout(std::time::Duration::from_secs(60)) else {
            let _ = s.child.kill();
            let mut err = String::new();
            s.child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
            assert!(err.contains("lldb-dap was not found"), "{who} dap stopped: {err}");
            return None;
        };
        assert_eq!(first["success"], true, "{first}");
        s.can = first["body"].clone();
        Some(s)
    };
    // The program `name` launched and stopped on `line`.
    let stopped = |who: &str, name: &str, line: u32| -> Option<(Debugging, Value)> {
        let mut s = start(who)?;
        let source = base.join(who).join(name).display().to_string();
        s.send("launch", json!({ "program": name, "cwd": base.join(who).display().to_string() }));
        s.wait("initialized", |m| m["event"] == "initialized");
        let bps =
            s.request("setBreakpoints", json!({ "source": { "path": source }, "breakpoints": [{ "line": line }] }));
        assert_eq!(bps["breakpoints"][0]["verified"], true, "{who}: {bps}");
        s.request("configurationDone", json!({}));
        let stop = s.wait("stopped", |m| m["event"] == "stopped");
        Some((s, stop))
    };

    // Under `DOVY_NATIVE=0` dovyc has clang compile its dev builds, whose
    // debug information holds the lines but not the variables: breakpoints
    // and stacks are compared there, and clang's mark on a frame's name
    // (`add [opt]`) is left out.
    let lines_only = std::env::var("DOVY_NATIVE").is_ok_and(|v| v == "0");
    if lines_only {
        // Not `eprintln!`, which a passing test's output keeps to itself.
        use std::io::Write as _;
        let _ = writeln!(
            std::io::stderr(),
            "::notice::SKIPPED here: the values dovyc's debugger shows; its dev builds have no variables under DOVY_NATIVE=0"
        );
    }
    let frame_name = |f: &Value| f["name"].as_str().unwrap().trim_end_matches(" [opt]").to_string();

    // A line, its stack and the values there.
    let values = |who: &str| -> Option<Vec<String>> {
        let (mut s, stop) = stopped(who, "prog.dovy", 5)?;
        let stack = s.request("stackTrace", json!({ "threadId": stop["body"]["threadId"] }));
        let mut seen = Vec::new();
        for frame in stack["stackFrames"].as_array().unwrap().iter().take(2) {
            seen.push(format!("{} {}", frame_name(frame), frame["line"]));
            if lines_only {
                continue;
            }
            let scopes = s.request("scopes", json!({ "frameId": frame["id"] }));
            let vars =
                s.request("variables", json!({ "variablesReference": scopes["scopes"][0]["variablesReference"] }));
            let mut locals: Vec<String> = vars["variables"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| v["name"] != "p")
                .map(|v| format!("{} = {}", v["name"].as_str().unwrap(), v["value"].as_str().unwrap()))
                .collect();
            locals.sort();
            seen.extend(locals);
        }
        assert_eq!(s.end(), Some(0), "{who}");
        Some(seen)
    };
    let Some(by_rust) = values("rust") else {
        eprintln!("skipped: lldb-dap is not installed");
        return;
    };
    let by_dovy = values("dovy").expect("lldb-dap was there for `dovy`");
    assert_eq!(by_rust, by_dovy);
    let expected: &[&str] = if lines_only {
        &["add 5", "main 13"]
    } else {
        &["add 5", "a = 0", "b = 1", "sum = 1", "main 13", "i = 1", "name = \"Dovy\"", "total = 0"]
    };
    assert_eq!(by_dovy, expected, "the stack and the values at the breakpoint");

    // Every collection, and the code that an annotation made: what shows,
    // what it opens to, what a watch and a condition are.
    let all = include_str!("debugger/collections.dovy");
    let built = "annotation Setter on Type {\n    comptime fun apply(target: TypeDecl) {\n        target.addMethod(quote {\n            pub fun rename(to: String): String {\n                let before = self.name\n                self.name = to\n                return before + to\n            }\n        })\n    }\n}\n\n@Setter\nclass Account(pub var name: String)\n\nfun main() {\n    print(Account(\"Ada\").rename(\"Grace\"))\n}\n";
    for who in ["rust", "dovy"] {
        write(&base.join(who), "all.dovy", all);
        write(&base.join(who), "built.dovy", built);
    }
    let line = |what: &str| all.lines().position(|l| l.contains(what)).unwrap() + 1;
    let shown = |who: &str| -> Vec<String> {
        let mut s = start(who).unwrap();
        let source = base.join(who).join("all.dovy").display().to_string();
        s.send("launch", json!({ "program": "all.dovy", "cwd": base.join(who).display().to_string() }));
        s.wait("initialized", |m| m["event"] == "initialized");
        s.request(
            "setBreakpoints",
            json!({ "source": { "path": source }, "breakpoints": [
                { "line": line("sum += line.price"), "condition": "line.count == 1 and lines.count == 2" },
                { "line": line("print(\"$sum") },
            ] }),
        );
        s.send("configurationDone", json!({}));
        let mut seen = Vec::new();
        for _ in 0..2 {
            let stop = s.wait("stopped", |m| m["event"] == "stopped");
            let thread = stop["body"]["threadId"].clone();
            let stack = s.request("stackTrace", json!({ "threadId": thread }));
            let frame = stack["stackFrames"][0].clone();
            seen.push(format!("{} {}", frame_name(&frame), frame["line"]));
            let scopes = s.request("scopes", json!({ "frameId": frame["id"] }));
            let mut open = vec![(scopes["scopes"][0]["variablesReference"].clone(), 0)];
            while let Some((reference, depth)) = open.pop() {
                let vars = s.request("variables", json!({ "variablesReference": reference }));
                let mut vars = vars["variables"].as_array().unwrap().clone();
                vars.sort_by_key(|v| v["name"].as_str().unwrap().to_string());
                // The entries of a `PersistentMap` have no order of their own.
                for v in vars.iter().filter(|v| v["name"] != "pmap").take(if depth == 0 { 99 } else { 6 }) {
                    seen.push(format!("{} = {} : {} as {}", v["name"], v["value"], v["type"], v["evaluateName"]));
                    if depth < 3 && v["variablesReference"].as_i64().unwrap() > 0 {
                        open.push((v["variablesReference"].clone(), depth + 1));
                    }
                }
            }
            for e in [
                "lines",
                "lines.count",
                "lines[1].name",
                "prices[\"tea\"] * 2.0",
                "percent == Discount.None",
                "nope",
                "lines[5]",
                "root.left",
                "none ?? \"x\"",
                "3 in numbers",
                "version",
            ] {
                let r = s.answer("evaluate", json!({ "expression": e, "frameId": frame["id"], "context": "watch" }));
                let opens = r["body"]["variablesReference"].as_i64().unwrap_or(0) > 0;
                seen.push(format!("{e} -> {} {} {} {opens}", r["success"], r["body"]["result"], r["message"]));
            }
            s.send("continue", json!({ "threadId": thread }));
        }
        assert_eq!(s.end(), Some(0), "{who}");
        seen
    };
    // The variables of a quote's code, one line after the other.
    let generated = |who: &str| -> Vec<String> {
        let (mut s, mut stop) = stopped(who, "built.dovy", 5).unwrap();
        let mut seen = Vec::new();
        for _ in 0..3 {
            let stack = s.request("stackTrace", json!({ "threadId": stop["body"]["threadId"] }));
            let frame = &stack["stackFrames"][0];
            let scopes = s.request("scopes", json!({ "frameId": frame["id"] }));
            let vars =
                s.request("variables", json!({ "variablesReference": scopes["scopes"][0]["variablesReference"] }));
            let mut at: Vec<String> = vars["variables"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| format!("{} = {}", v["name"], v["value"]))
                .collect();
            at.sort();
            seen.push(format!("{} {} {at:?}", frame_name(frame), frame["line"]));
            s.send("next", json!({ "threadId": stop["body"]["threadId"] }));
            stop = s.wait("stopped", |m| m["event"] == "stopped");
        }
        assert_eq!(s.end(), Some(0), "{who}");
        seen
    };
    if !lines_only {
        let (by_rust, by_dovy) = (shown("rust"), shown("dovy"));
        assert!(by_rust.len() > 200, "{by_rust:#?}");
        for (r, d) in by_rust.iter().zip(&by_dovy) {
            assert_eq!(r, d);
        }
        assert_eq!(by_rust.len(), by_dovy.len());
        let by_rust = generated("rust");
        assert!(by_rust[1].contains("before") && !by_rust[0].contains("before"), "{by_rust:?}");
        assert_eq!(by_rust, generated("dovy"));
    }

    // Parked fibers are threads, each with its Dovy stack (20.3): a
    // `fiber N` thread, or the carrier's own thread when the carrier,
    // with nothing else to run, waits on the parked fiber's stack.
    let fibers = |who: &str| -> Vec<Vec<String>> {
        let (mut s, _) = stopped(who, "fibers.dovy", 6).unwrap();
        let threads = s.request("threads", json!({}));
        let ids: Vec<Value> = threads["threads"].as_array().unwrap().iter().map(|t| t["id"].clone()).collect();
        let mut out = Vec::new();
        for id in ids {
            let stack = s.request("stackTrace", json!({ "threadId": id }));
            let waits: Vec<String> = stack["stackFrames"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| frame_name(f) == "waitFor")
                .map(|f| format!("waitFor {}", f["line"]))
                .collect();
            if !waits.is_empty() {
                out.push(waits);
            }
        }
        assert_eq!(s.end(), Some(0), "{who}");
        out
    };
    let (by_rust, by_dovy) = (fibers("rust"), fibers("dovy"));
    assert_eq!(by_rust, by_dovy);
    assert_eq!(by_dovy, [["waitFor 2"], ["waitFor 2"]]);

    // A program that does not compile: the launch fails with the same
    // answer, and the adapter goes on.
    let refused = |who: &str| -> Value {
        let mut s = start(who).unwrap();
        let r = s.answer("launch", json!({ "program": "bad.dovy", "cwd": base.join(who).display().to_string() }));
        assert_eq!(s.end(), Some(0), "{who}");
        json!([r["success"], r["message"], r["command"], r["body"]])
    };
    let (by_rust, by_dovy) = (refused("rust"), refused("dovy"));
    assert_eq!(by_rust, by_dovy);
    assert_eq!(by_dovy[0], false);
    assert_eq!(by_dovy[1], "the program does not compile; see the errors in the output");

    // The program stops where it fails, and a launch that names a test
    // debugs that test.
    for who in ["rust", "dovy"] {
        let at = base.join(who);
        write(&at, "failures.dovy", include_str!("debugger/failures.dovy"));
        write(&at.join("shop"), "dovy.toml", "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n");
        write(
            &at.join("shop/src"),
            "main.dovy",
            "fun third(items: List<Int>): Int {\n    return items[2]\n}\n\nfun main() {\n    print(third([1, 2, 3]))\n}\n\ntest \"adds\" {\n    assert(1 + 1 == 2)\n}\n\ntest \"takes the third\" {\n    let few = [1, 2]\n    assert(third(few) == 3)\n}\n",
        );
    }
    let failing = |who: &str, launch: Value, filters: Value| -> Vec<String> {
        let mut s = start(who).unwrap();
        // The members have no order.
        let mut seen: Vec<String> = s.can["exceptionBreakpointFilters"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|f| f.as_object().unwrap().iter().map(|(k, v)| format!("{k} {v}")))
            .collect();
        seen.sort();
        let seq = s.send("launch", launch);
        let first = s.wait("initialized", |m| m["event"] == "initialized" || m["request_seq"] == seq);
        if first["success"] == false {
            let message = first["message"].as_str().unwrap().replace(&base.join(who).display().to_string(), "");
            return vec![message];
        }
        s.request("setExceptionBreakpoints", json!({ "filters": filters }));
        s.send("configurationDone", json!({}));
        loop {
            let m = s.wait("stop", |m| ["stopped", "output", "terminated"].iter().any(|e| m["event"] == *e));
            if m["event"] == "terminated" {
                break;
            }
            let body = &m["body"];
            if m["event"] == "output" {
                // How a test ended, without its time.
                let text = body["output"].as_str().unwrap();
                seen.extend(
                    text.lines().filter(|l| l.starts_with("test `")).map(|l| l.split(" (").next().unwrap().to_string()),
                );
                continue;
            }
            let thread = json!({ "threadId": body["threadId"] });
            let info = s.request("exceptionInfo", thread.clone());
            let stack = s.request("stackTrace", thread.clone());
            let top = &stack["stackFrames"][0];
            let (reason, text) = (&body["reason"], &body["text"]);
            seen.push(format!("{reason} {text} {} {} {}", info["description"], frame_name(top), top["line"]));
            s.send("continue", thread);
        }
        assert_eq!(s.end(), Some(0), "{who}");
        seen
    };
    for (launch, filters, last) in [
        (
            json!({ "program": "failures.dovy" }),
            json!(["failures"]),
            "\"exception\" \"stack overflow\" \"stack overflow\" deep 1",
        ),
        (json!({ "program": "shop", "test": "takes the third" }), json!(["failures"]), "test `takes the third` failed"),
        (json!({ "program": "shop/src/main.dovy", "test": "" }), json!([]), "test `takes the third` failed"),
        (json!({ "program": "shop", "test": "nope" }), json!([]), "no test `nope` to debug in /shop"),
    ] {
        let of = |who: &str| {
            let mut launch = launch.clone();
            launch["cwd"] = json!(base.join(who).display().to_string());
            failing(who, launch, filters.clone())
        };
        let (by_rust, by_dovy) = (of("rust"), of("dovy"));
        assert_eq!(by_rust, by_dovy);
        assert_eq!(by_dovy.last().map(String::as_str), Some(last), "{by_dovy:?}");
    }
}

/// `dovyc migrate` (chapter 16) does what `dovy migrate` does: the same
/// porting kit, the same signatures and recorded tests from a profiled
/// run, and the same translation, with its retries, its departures from
/// the analyses, the functions left on the Python bridge and its report.
/// `tests/porting/migrate/fake_model.py` plays the model.
#[test]
fn dovyc_migrates_python_as_dovy_does() {
    if cfg!(windows) {
        return;
    }
    let python = ["python3", "python"].into_iter().find(|p| {
        Command::new(p)
            .args(["-c", "import sys; sys.exit(0 if sys.version_info >= (3, 12) else 1)"])
            .output()
            .is_ok_and(|o| o.status.success())
    });
    let Some(python) = python else {
        eprintln!("skipped: no Python 3.12 or newer");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built = Command::new(&rust).args(["build", "plain.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let source = root().join("tests/porting/migrate");
    // `who` runs its compiler beside the Python sources, `@` in an
    // argument being its own work directory: the exit status and both
    // outputs, with that directory named `WORK` and without the timings.
    let run = |who: &str, envs: &[(&str, &str)], args: &[&str]| -> (Option<i32>, String, String) {
        let work = base.join(who);
        std::fs::create_dir_all(&work).unwrap();
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        cmd.arg("migrate");
        for a in args {
            cmd.arg(a.replace('@', &work.display().to_string()));
        }
        let out = cmd
            .envs(envs.iter().copied())
            .current_dir(&source)
            .env("DOVY_PYTHON", python)
            .env("NO_COLOR", "1")
            .output()
            .expect("runs");
        let shown = |bytes: &[u8]| {
            String::from_utf8_lossy(bytes)
                .replace(&work.display().to_string(), "WORK")
                .lines()
                .map(|l| if l.starts_with("Run time") || l.starts_with("Peak memory") { "(measured)" } else { l })
                .collect::<Vec<_>>()
                .join("\n")
        };
        (out.status.code(), shown(&out.stdout), shown(&out.stderr))
    };
    let same = |envs: &[(&str, &str)], args: &[&str]| -> (Option<i32>, String, String) {
        let (a, b) = (run("rust", envs, args), run("dovy", envs, args));
        assert_eq!(a, b, "{args:?}: `dovy` (left) and `dovyc` (right) differ");
        b
    };
    // Every file of a directory both wrote, by its path, with the build's
    // own directories left out and the timings of a report dropped.
    fn files(dir: &Path, under: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        for p in entries {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                if !matches!(name.as_str(), "target" | ".dovy-build" | "__pycache__") {
                    files(&p, under, out);
                }
            } else if name != "dovy.lock" {
                let text: Vec<String> = String::from_utf8_lossy(&std::fs::read(&p).unwrap())
                    .lines()
                    .filter(|l| !l.starts_with("Run time") && !l.starts_with("Peak memory"))
                    .map(String::from)
                    .collect();
                out.push((p.strip_prefix(under).unwrap().display().to_string(), text.join("\n")));
            }
        }
    }
    let written = |name: &str| {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        files(&base.join("rust").join(name), &base.join("rust"), &mut a);
        files(&base.join("dovy").join(name), &base.join("dovy"), &mut b);
        assert!(!a.is_empty(), "{name} holds no file");
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x, y, "{name}: `dovy` (left) and `dovyc` (right) wrote different files");
        }
        assert_eq!(a.len(), b.len(), "{name}");
        b
    };

    // The kit, which `dovyc` reads beside its standard library.
    let (code, out, err) = same(&[], &["kit", "--from", "python", "--out", "@/kit"]);
    assert_eq!(code, Some(0), "{err}");
    let kit = written("kit");
    assert_eq!(out, format!("wrote the python porting kit ({} files) to WORK/kit", kit.len()));
    assert!(kit.iter().any(|f| f.0 == "kit/pairs/text.py") && kit.iter().any(|f| f.0 == "kit/spec/22-grammar.md"));
    assert_eq!(same(&[], &["kit", "--from", "cobol"]).0, Some(1));
    assert_eq!(same(&[], &["kit", "--from", "java"]).0, Some(1));

    // A profiled run: the signatures, the recorded types and tests.
    let profile = ["profile", "--from", "python", "--out", "@/types.json", "--tests", "@/recorded.dovy", "shop.py"];
    let (code, out, err) = same(&[], &profile);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("fun priceWithTax(price: f64, rate: f64): f64"), "{out}");
    assert!(err.contains("wrote 10 recorded tests to WORK/recorded.dovy"), "{err}");
    written(".");
    assert_eq!(same(&[], &["profile", "--from", "java", "shop.py"]).0, Some(1));

    // The translation, checked, tested and compared with the original.
    let model = format!("\"{python}\" -I fake_model.py");
    let translate = |out: &str, more: &[&str]| -> Vec<String> {
        let mut args: Vec<String> =
            ["--from", "python", "shop.py", "--model-command", &model, "--out"].iter().map(|s| s.to_string()).collect();
        args.push(format!("@/{out}"));
        args.extend(more.iter().map(|s| s.to_string()));
        args
    };
    let go = |envs: &[(&str, &str)], out: &str, more: &[&str]| {
        let args = translate(out, more);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        same(envs, &args)
    };
    let (code, out, err) = go(&[], "out", &["--types", "@/types.json", "--tests", "@/recorded.dovy", "--compare"]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(out.contains("the recorded tests pass; it prints what the original prints"), "{out}");
    assert!(out.contains("Recorded tests            10 of 10 passing"), "{out}");
    assert!(out.contains("Lines executed            100.0 %"), "{out}");
    written("out");
    // Answers that do not compile, that compute something else or that
    // depart from the analyses are translated again.
    let broken = [("FAKE_BREAK", "total"), ("FAKE_WRONG", "price_with_tax"), ("FAKE_DEPART", "Item,label")];
    let (code, _, err) = go(&broken, "fixed", &["--retries", "2", "--tests", "@/recorded.dovy"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains("(function total) again") && err.contains("(function price_with_tax) again"), "{err}");
    written("fixed");
    let (code, _, err) = go(&[("FAKE_DEPART", "Item")], "departed", &["--retries", "0"]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("departs from the analyses (above)"), "{err}");
    // Without retries what fails stays in Python, over the bridge;
    // `--strict` fails instead.
    let failing = [("FAKE_BREAK", "total"), ("FAKE_WRONG", "price_with_tax")];
    let kept = ["--retries", "0", "--tests", "@/recorded.dovy", "--types", "@/types.json", "--compare"];
    let (code, out, err) = go(&failing, "bridged", &kept);
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(err.contains("keeping shop.py:20 (function total) in Python"), "{err}");
    assert!(out.contains("Left on the Python bridge 28.6 %    (price_with_tax, total)"), "{out}");
    let bridged = written("bridged");
    assert!(bridged.iter().any(|f| f.0 == "bridged/python/shop_original.py"));
    let (code, _, err) =
        go(&[("FAKE_BREAK", "total")], "given-up", &["--retries", "0", "--strict", "--tests", "@/recorded.dovy"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("does not compile"), "{err}");
    // The prompts alone, and what is refused.
    let (code, out, err) =
        same(&[], &["--from", "python", "shop.py", "--out", "@/dry", "--dry-run", "--types", "@/types.json"]);
    assert_eq!((code, out.as_str()), (Some(0), "wrote 7 prompts to WORK/dry/prompts, in dependency order"), "{err}");
    assert_eq!(written("dry").len(), 8, "seven prompts and the manifest");
    assert_eq!(same(&[], &["shop.py"]).0, Some(1));
    assert_eq!(same(&[], &["--from", "java", "shop.py"]).0, Some(1));
    assert_eq!(same(&[], &["--from", "python", "--out", "@/none"]).0, Some(1));
    assert_eq!(same(&[], &["--from", "python", "nope.txt", "--out", "@/none"]).0, Some(1));
    assert_eq!(same(&[], &["--from", "python", "shop.py", "--out", "@/none"]).0, Some(1));
}

const LEDGER: &str = r#"shared class Ledger {
    var total = 0

    pub fun sum(): Int = total

    pub fun add(n: Int) {
        total += n
    }

    @ParksLocked
    pub fun settle(n: Int) {
        sleep(1ms)
        total += n
    }
}

shared class Audit(let ledger: Ledger) {
    var seen = 0

    pub fun record(n: Int) {
        seen += 1
        ledger.add(n)
    }
}

fun pause() {
    sleep(1ms)
}

fun slowly(l: Ledger) {
    pause()
    l.add(1)
}

fun each(xs: List<Int>, f: (Int) -> Unit) {
    for x in xs {
        f(x)
    }
}

@NoSuspend
fun plain(a: Int): Int = a + 1

fun main() {
    let l = Ledger()
    let a = Audit(l)
    a.record(2)
    l.settle(3)
    slowly(l)
    print(plain(l.sum()))
}
"#;

/// `dovyc check` with `--effects NAME` and `--watch` says what `dovy
/// check` says: what each function may do while it runs (chapter 9.9),
/// and, watching, the errors and the verdict after each change, the
/// second check reusing the bodies the change left alone (chapter 21.3).
#[test]
fn dovyc_explains_effects_and_watches_as_dovy_does() {
    if cfg!(windows) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built = Command::new(&rust).args(["build", "plain.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let command = |who: &str| -> Command {
        let work = base.join(format!("by-{who}"));
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        cmd.arg("check").current_dir(&work).env("NO_COLOR", "1").env("DOVY_VERIFY_MIR", "0");
        cmd
    };
    for who in ["rust", "dovyc"] {
        write(&base.join(format!("by-{who}")), "dovy.toml", "[package]\nname = \"ledger\"\nversion = \"0.1.0\"\n");
        write(&base.join(format!("by-{who}")), "src/main.dovy", LEDGER);
    }
    let run = |who: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let out = command(who).args(args).output().unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let same = |args: &[&str]| -> (Option<i32>, String, String) {
        let a = run("rust", args);
        let b = run("dovyc", args);
        assert_eq!(a, b, "`check {}` of dovy, then of dovyc", args.join(" "));
        b
    };
    assert_eq!(same(&[]), (Some(0), String::new(), String::new()));
    for name in ["sum", "add", "settle", "pause", "slowly", "plain", "main", "nope"] {
        let (status, out, _) = same(&["--effects", name]);
        assert_eq!(status, Some(0), "{name}");
        assert!(!out.is_empty(), "{name}");
    }
    let record = same(&["--effects=record"]).1;
    assert!(record.contains("  takes the lock of `Ledger`: Audit.record → Ledger.add\n"), "{record}");
    let settle = same(&["--effects", "settle"]).1;
    assert!(
        settle.contains("Ledger.settle\n  holds the lock of `Ledger`\n  may park: Ledger.settle → `sleep`\n"),
        "{settle}"
    );
    // A call that is not written, `show()` in a string, counts too.
    let shown = include_str!("effects/shown.dovy");
    for who in ["rust", "dovyc"] {
        write(&base.join(format!("by-{who}")), "shown.dovy", shown);
    }
    let shown = same(&["shown.dovy", "--effects", "label"]).1;
    assert!(shown.starts_with("label\n  may park: label → Slow.show → `sleep`\n"), "{shown}");
    assert!(same(&["--effects", "plain"]).1.contains("plain\n  @NoSuspend\n  never parks\n  never allocates\n"));
    assert_eq!(same(&["--effects", "nope"]).1, "no function with a body is called `nope`\n");
    // With no name, a line for each function with a mark or taking one.
    assert_eq!(
        same(&["--effects"]).1,
        "each: parks as `f` does, allocates as `f` does, fails as `f` does\nplain: @NoSuspend, never parks, never allocates, may fail\n"
    );
    // And what each line costs (33.1).
    let costly = include_str!("costs/report.dovy");
    for who in ["rust", "dovyc"] {
        write(&base.join(format!("by-{who}")), "costly.dovy", costly);
    }
    let asked = [
        "append",
        "all",
        "total",
        "More",
        "plain",
        "trims",
        "unread",
        "tell",
        "keyed",
        "spots",
        "Spot.show",
        "halved",
        "checks",
        "early",
        "below",
        "guarded",
        "counted",
        "List.map",
        "nope",
    ];
    for name in asked {
        assert_eq!(same(&["costly.dovy", "--costs", name]).0, Some(0), "{name}");
    }
    for name in ["all", "even", "diamond", "String.split"] {
        assert_eq!(same(&["costly.dovy", "--deep", "--costs", name]).0, Some(0), "{name}");
    }
    for name in ["append", "all", "trims", "tell", "keyed", "List.map", "String.split"] {
        assert_eq!(same(&["costly.dovy", "--counts", "--costs", name]).0, Some(0), "{name}");
    }
    // The code an annotation makes, and lines written again before they
    // are read.
    for (file, text, name) in [
        ("owned.dovy", include_str!("../../../../tests/conformance/run/security_owned.dovy"), "countByItem"),
        ("events.dovy", include_str!("../../../../tests/conformance/run/transactional_events.dovy"), "place"),
        ("wraps.dovy", include_str!("../../../../tests/conformance/run/type_wraps.dovy"), "cancel"),
        ("budget.dovy", include_str!("../../../../tests/conformance/run/autodiff_budget.dovy"), "main"),
    ] {
        for who in ["rust", "dovyc"] {
            write(&base.join(format!("by-{who}")), file, text);
        }
        assert_eq!(same(&[file, "--costs", name]).0, Some(0), "{file}");
    }
    for (file, text, name) in [
        ("made.dovy", include_str!("costs/made.dovy"), "all"),
        ("fused.dovy", include_str!("../../../../tests/conformance/run/fused_kernels.dovy"), "main"),
    ] {
        for who in ["rust", "dovyc"] {
            write(&base.join(format!("by-{who}")), file, text);
        }
        assert_eq!(same(&[file, "--costs", name, "--deep"]).0, Some(0), "{file}");
    }
    // And which conditions are proved, and by what (32.12).
    let listing = include_str!("facts/listing.dovy");
    for who in ["rust", "dovyc"] {
        write(&base.join(format!("by-{who}")), "listing.dovy", listing);
    }
    for args in
        [&["listing.dovy", "--facts"][..], &["listing.dovy", "--facts", "sort"], &["--facts=nope", "listing.dovy"]]
    {
        assert_eq!(same(args).0, Some(0), "{args:?}");
    }
    // The same as data.
    for who in ["rust", "dovyc"] {
        write(&base.join(format!("by-{who}")), "data.dovy", include_str!("facts/data.dovy"));
        write(&base.join(format!("by-{who}")), "limits.dovy", include_str!("facts/limits.dovy"));
        write(&base.join(format!("by-{who}")), "callers.dovy", include_str!("facts/callers.dovy"));
        write(&base.join(format!("by-{who}")), "given.dovy", include_str!("facts/given.dovy"));
        write(&base.join(format!("by-{who}")), "assigned.dovy", include_str!("facts/assigned.dovy"));
    }
    for args in [
        &["data.dovy", "--facts", "--json"][..],
        &["data.dovy", "--facts=half", "--json"],
        &["limits.dovy", "--facts", "--json"],
        &["callers.dovy", "--facts"],
        &["given.dovy", "--facts"],
        &["given.dovy", "--facts", "--json"],
        &["assigned.dovy", "--facts"],
    ] {
        assert_eq!(same(args).0, Some(0), "{args:?}");
    }
    // Each says in its own words how the command is used.
    assert_eq!(run("rust", &["--costs"]).0, Some(2));
    assert_eq!(run("dovyc", &["--costs"]).0, Some(2));

    // Watching: the first check, one after an edit that leaves two
    // errors, one after an edit that mends them.
    let broken = LEDGER.replace("a.record(2)", "a.record(\"two\")\n    print(nope)");
    let mended = LEDGER.replace("a.record(2)", "a.record(4)");
    let watched = |who: &str| -> String {
        let log = base.join(format!("{who}.log"));
        let mut child = command(who)
            .arg("--watch")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        let verdicts = |n: usize| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(180);
            loop {
                let text = std::fs::read_to_string(&log).unwrap_or_default();
                if text.lines().filter(|l| l.starts_with("[ledger] ")).count() >= n && text.ends_with('\n') {
                    return;
                }
                if std::time::Instant::now() > until {
                    panic!("{who} gave no verdict {n}:\n{text}");
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        };
        verdicts(1);
        std::fs::write(base.join(format!("by-{who}")).join("src/main.dovy"), &broken).unwrap();
        verdicts(2);
        std::fs::write(base.join(format!("by-{who}")).join("src/main.dovy"), &mended).unwrap();
        verdicts(3);
        child.kill().unwrap();
        let _ = child.wait();
        std::fs::write(base.join(format!("by-{who}")).join("src/main.dovy"), LEDGER).unwrap();
        std::fs::read_to_string(&log).unwrap()
    };
    // Without the time: both check and reuse the same bodies.
    let verdicts_only = |text: &str| -> String {
        text.lines()
            .map(|l| if l.starts_with("[ledger] ") { l.split(", in ").next().unwrap_or(l) } else { l })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let a = watched("rust");
    let b = watched("dovyc");
    assert_eq!(verdicts_only(&a), verdicts_only(&b), "dovy:\n{a}\ndovyc:\n{b}");
    let lines: Vec<&str> = b.lines().filter(|l| l.starts_with("[ledger] ")).collect();
    assert_eq!(lines.len(), 3, "{b}");
    assert!(lines[0].starts_with("[ledger] no errors; "), "{b}");
    assert!(lines[1].starts_with("[ledger] 2 errors; "), "{b}");
    assert!(lines[2].starts_with("[ledger] no errors; "), "{b}");
    assert!(b.contains("error: cannot find `nope`\n"), "{b}");
    // "N bodies checked, M reused, in T ms".
    for (text, who) in [(&a, "dovy"), (&b, "dovyc")] {
        for (i, line) in text.lines().filter(|l| l.starts_with("[ledger] ")).enumerate() {
            let words: Vec<&str> = line.split(';').nth(1).unwrap_or("").split_whitespace().collect();
            let checked: usize = words[0].parse().unwrap_or_else(|_| panic!("{line}"));
            let reused: usize = words[3].parse().unwrap_or_else(|_| panic!("{line}"));
            assert!(words[5] == "in" && words[7] == "ms", "{line}");
            if i == 0 {
                assert_eq!(reused, 0, "{who}: {line}");
            } else {
                assert!(reused > 4 * checked, "{who} reuses what the change left alone: {line}");
            }
        }
    }
}

const ENDING: &str = r#"import os
import os.{Shutdown}

fun main(args: List<String>) {
    if args.contains("deaf") {
        print("ready")
        sleep(30s)
        return
    }
    print(os.shutdownAsked() == null)
    // A time limit ends the wait, and a fiber cancelled while it waits
    // leaves it.
    print(timeout(50ms) { os.awaitShutdown() } == null)
    let given = async { os.awaitShutdown() }
    sleep(20ms)
    given.cancel()
    // Every fiber that waits is woken by the one request.
    let others = [async { os.awaitShutdown() }, async { os.awaitShutdown() }]
    print("ready")
    let by = os.awaitShutdown()
    print(if by == Shutdown.Interrupt then "the user asked" else "the system asked")
    print(os.shutdownAsked() == by)
    for other in others {
        print((await other) == by)
    }
    if args.contains("hang") {
        print("hanging")
        sleep(30s)
    }
    print("ended in order")
}
"#;

const SERVING: &str = r#"import http.{HttpError, Response, Router, Server}
import os.{Shutdown}

fun main(args: List<String>): Result<Unit, HttpError> {
    let router = Router().get("/slow") { _ ->
        sleep(700ms)
        Response.text("answered")
    }
    print("serving")
    let by = Server(host = "127.0.0.1", port = args[args.count - 1].toInt() ?? 0).serveUntilShutdown(router)?
    print(if by == Shutdown.Interrupt then "stopped by the user" else "stopped by the system")
    return Ok(Unit)
}
"#;

const RELOADING: &str = r#"import os
import os.{Signal}

fun main() {
    let reloads = os.signals(Signal.Hangup)
    let logs = os.signals(Signal.User1)
    let again = os.signals(Signal.Hangup)
    print(reloads.arrived())
    // A time limit ends the wait.
    print(timeout(50ms) { logs.next() } == null)
    let reloading = async {
        var n = 0
        while true {
            reloads.next()
            n += 1
            print("reload $n")
            if n == 2 {
                // An arrival while the program is busy is told next.
                print("busy")
                sleep(400ms)
            }
        }
    }
    let reopening = async {
        while true {
            logs.next()
            print("logs reopened")
        }
    }
    print("ready")
    let by = os.awaitShutdown()
    reloading.cancel()
    reopening.cancel()
    print(again.arrived())
    print(again.arrived())
    print("ended in order")
}
"#;

/// Ending in order (chapter 17.12): a program built by either compiler
/// hears `SIGTERM` and `SIGINT` once it listens and ends by itself, a
/// second request ends one that hangs, a program that does not listen
/// ends at the first, a program takes `SIGHUP` and `SIGUSR1` as events
/// (`os.signals`), and an HTTP server asked to end answers the
/// request it has.
#[test]
fn programs_end_in_order_when_asked() {
    if !cfg!(unix) {
        return;
    }
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::Stdio;
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let work = base.join("ending");
    write(&work, "ending.dovy", ENDING);
    write(&work, "serving.dovy", SERVING);
    write(&work, "reloading.dovy", RELOADING);
    // The runtime `dovyc` links, with the component a server needs.
    let built =
        Command::new(&rust).args(["build", "serving.dovy", "-o", "serving-rust"]).current_dir(&work).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let build = |who: &str, name: &str| -> PathBuf {
        let out = work.join(format!("{name}-{who}"));
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", work.join(".dovy-build"));
            c
        };
        let built =
            cmd.arg("build").arg(format!("{name}.dovy")).arg("-o").arg(&out).current_dir(&work).output().unwrap();
        assert!(built.status.success(), "{who} builds {name}:\n{}", String::from_utf8_lossy(&built.stderr));
        out
    };
    let send = |signal: &str, id: u32| {
        let sent = Command::new("kill").arg(format!("-{signal}")).arg(id.to_string()).status().unwrap();
        assert!(sent.success(), "kill -{signal} {id}");
    };
    // The program started with `args`, once it has printed `until`: the
    // child and the lines read so far.
    let started = |program: &Path, args: &[&str], until: &str| {
        // Every caller waits for the child it is given.
        #[allow(clippy::zombie_processes)]
        let mut child = Command::new(program).args(args).stdout(Stdio::piped()).spawn().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut seen = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 {
                let status = child.wait();
                panic!("{} ended before `{until}` ({status:?}):\n{seen}", program.display());
            }
            seen.push_str(&line);
            if line.trim_end() == until {
                return (child, reader, seen);
            }
        }
    };
    for who in ["rust", "dovyc"] {
        let ending = build(who, "ending");
        for (signal, by) in [("TERM", "the system asked"), ("INT", "the user asked")] {
            let (mut child, mut reader, mut seen) = started(&ending, &[], "ready");
            // A program that waits to be asked is woken by the request:
            // it does not look again and again, so none of its threads
            // runs meanwhile.
            if cfg!(target_os = "linux") {
                let switches = |id: u32| -> u64 {
                    let mut all = 0;
                    for task in std::fs::read_dir(format!("/proc/{id}/task")).unwrap().flatten() {
                        let status = std::fs::read_to_string(task.path().join("status")).unwrap_or_default();
                        for line in status.lines().filter(|l| l.contains("ctxt_switches")) {
                            all += line.split_whitespace().last().unwrap().parse::<u64>().unwrap();
                        }
                    }
                    all
                };
                std::thread::sleep(std::time::Duration::from_millis(300));
                let before = switches(child.id());
                std::thread::sleep(std::time::Duration::from_millis(600));
                let ran = switches(child.id()) - before;
                assert!(ran < 6, "{who}: a waiting program ran {ran} times in 600 ms");
            }
            send(signal, child.id());
            reader.read_to_string(&mut seen).unwrap();
            let status = child.wait().unwrap();
            assert_eq!(status.code(), Some(0), "{who} {signal}: {seen}");
            assert_eq!(seen, format!("true\ntrue\nready\n{by}\ntrue\ntrue\ntrue\nended in order\n"), "{who} {signal}");
        }
        // Asked twice while it hangs: ended by the second, as a program
        // that never listened.
        let (mut child, mut reader, mut seen) = started(&ending, &["hang"], "ready");
        send("TERM", child.id());
        loop {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).unwrap() > 0, "{who} ended before it hangs:\n{seen}");
            seen.push_str(&line);
            if line.trim_end() == "hanging" {
                break;
            }
        }
        send("TERM", child.id());
        reader.read_to_string(&mut seen).unwrap();
        let status = child.wait().unwrap();
        assert_eq!(signal_of(status), Some(15), "{who} asked twice: {seen}");
        assert_eq!(seen, "true\ntrue\nready\nthe system asked\ntrue\ntrue\ntrue\nhanging\n", "{who}");
        // A program that does not listen ends at the first request.
        let (mut child, mut reader, mut seen) = started(&ending, &["deaf"], "ready");
        send("TERM", child.id());
        reader.read_to_string(&mut seen).unwrap();
        assert_eq!(signal_of(child.wait().unwrap()), Some(15), "{who} deaf");
        assert_eq!(seen, "ready\n", "{who}");

        // Signals as events: each arrival is told to the fiber that
        // waits for that signal, one that comes while the program is
        // busy is told next, an object that did not ask yet still has
        // its arrival, and the program does not end until it is asked.
        let reloading = build(who, "reloading");
        let (mut child, mut reader, mut seen) = started(&reloading, &[], "ready");
        let mut until = |what: &str, seen: &mut String| {
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0, "{who} ended before `{what}`:\n{seen}");
                seen.push_str(&line);
                if line.trim_end() == what {
                    return;
                }
            }
        };
        send("HUP", child.id());
        until("reload 1", &mut seen);
        send("USR1", child.id());
        until("logs reopened", &mut seen);
        send("HUP", child.id());
        until("busy", &mut seen);
        send("HUP", child.id());
        until("reload 3", &mut seen);
        send("TERM", child.id());
        until("ended in order", &mut seen);
        assert_eq!(child.wait().unwrap().code(), Some(0), "{who}: {seen}");
        assert_eq!(
            seen,
            "false\ntrue\nready\nreload 1\nlogs reopened\nreload 2\nbusy\nreload 3\ntrue\nfalse\nended in order\n",
            "{who}"
        );

        // A server asked to end while it answers: the answer arrives,
        // then the server ends by itself.
        let serving = build(who, "serving");
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let (mut child, mut reader, mut seen) = started(&serving, &[&port.to_string()], "serving");
        let mut conn = None;
        for _ in 0..200 {
            match std::net::TcpStream::connect(("127.0.0.1", port)) {
                Ok(c) => {
                    conn = Some(c);
                    break;
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(25)),
            }
        }
        let mut conn = conn.unwrap_or_else(|| panic!("{who}: the server does not listen on {port}"));
        conn.set_read_timeout(Some(std::time::Duration::from_secs(30))).unwrap();
        conn.write_all(b"GET /slow HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        send("TERM", child.id());
        let mut answer = String::new();
        let _ = conn.read_to_string(&mut answer);
        assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("answered"), "{who}: {answer:?}");
        reader.read_to_string(&mut seen).unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(0), "{who}: {seen}");
        assert_eq!(seen, "serving\nstopped by the system\n", "{who}");
        assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err(), "{who}: still listening");
    }
}

/// `dovyc task`, `dovyc run --watch` and `dovyc test --watch` do what
/// those of `dovy` do (chapters 18.1, 18.7 and 19.12): the tasks of a
/// project and of the workspace around it, listed and run; a program
/// built and started again at each change, asked to end first, kept
/// running when the build fails, and ended with the compiler; the tests
/// run again at each change.
#[test]
fn dovyc_runs_tasks_and_watches_runs_as_dovy_does() {
    if !cfg!(unix) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built = Command::new(&rust).args(["build", "plain.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let command = |who: &str, sub: &str| -> Command {
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        cmd.current_dir(base.join(format!("by-{who}")).join(sub)).env("NO_COLOR", "1").env_remove("DOVY_TASK_CHAIN");
        cmd
    };
    let version = |n: usize| {
        format!(
            "import os\n\nfun main(args: List<String>) {{\n    print(\"version {n} $args\")\n    \
             os.awaitShutdown()\n    print(\"version {n} ends in order\")\n}}\n"
        )
    };
    for who in ["rust", "dovyc"] {
        let work = base.join(format!("by-{who}"));
        write(
            &work,
            "dovy.toml",
            "[workspace]\nmembers = [\"app\"]\n\n[tasks]\nall = \"task greet\"\ngreet = [\"run\", \"app/tools/greet.dovy\", \"--\", \"two words\"]\n",
        );
        write(
            &work,
            "app/dovy.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[tasks]\ndev = \"run --watch\"\n\
             greet = \"run tools/greet.dovy -- near\"\nround = \"task again\"\nagain = \"task round\"\n",
        );
        write(&work, "app/src/main.dovy", &version(1));
        write(&work, "app/tools/greet.dovy", "fun main(args: List<String>) {\n    print(\"greetings $args\")\n}\n");
    }
    let run = |who: &str, sub: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let out = command(who, sub).arg("task").args(args).output().unwrap();
        let home = base.join(format!("by-{who}")).display().to_string();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).replace(&home, "WORK"),
            String::from_utf8_lossy(&out.stderr).replace(&home, "WORK"),
        )
    };
    let same = |sub: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let a = run("rust", sub, args);
        let b = run("dovyc", sub, args);
        assert_eq!(a, b, "`task {}` in {sub:?} of dovy, then of dovyc", args.join(" "));
        b
    };
    // In the member: its tasks, and those of the workspace it does not
    // name itself.
    assert_eq!(
        same("app", &[]).1,
        "again  dovy task round\nall    dovy task greet\ndev    dovy run --watch\n\
         greet  dovy run tools/greet.dovy -- near\nround  dovy task again\n"
    );
    assert_eq!(same("app", &["greet"]), (Some(0), "greetings [near]\n".to_string(), String::new()));
    assert_eq!(same("app/src", &["greet", "--", "more"]).1, "greetings [near, more]\n");
    // The workspace's own task runs in the workspace, where `greet` is
    // the workspace's.
    assert_eq!(same("app", &["all"]).1, "greetings [two words]\n");
    assert_eq!(same("", &[]).1, "all    dovy task greet\ngreet  dovy run app/tools/greet.dovy -- two words\n");
    assert_eq!(
        same("app", &["nope"]),
        (Some(1), String::new(), "error: no task `nope`; the tasks are: again, all, dev, greet, round\n".to_string())
    );
    assert_eq!(same("app", &["round"]).2, "error: the task `round` runs itself: round → again → round\n");
    write(&base, "bare/readme.txt", "");
    for who in ["rust", "dovyc"] {
        let out = command(who, "..").current_dir(base.join("bare")).arg("task").output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{who}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("or above it; tasks are declared under `[tasks]`"));
        write(&base.join(format!("by-{who}")), "odd/dovy.toml", "[package]\nname = \"odd\"\n\n[tasks]\ndev = 3\n");
    }
    let (status, _, err) = same("odd", &["dev"]);
    assert_eq!(status, Some(1));
    assert!(err.contains("[tasks] dev is a `dovy` command: a string such as \"run --watch\""), "{err}");

    // `run --watch`, started as the task `dev` with an argument for the
    // program.
    let watched = |who: &str| -> (String, String) {
        let app = base.join(format!("by-{who}")).join("app");
        let (out, err) = (base.join(format!("{who}.out")), base.join(format!("{who}.err")));
        let mut child = command(who, "app")
            .args(["task", "dev", "--", "--", "given"])
            .stdin(std::process::Stdio::null())
            .stdout(std::fs::File::create(&out).unwrap())
            .stderr(std::fs::File::create(&err).unwrap())
            .spawn()
            .unwrap();
        // Until `file` holds `text` `times` times.
        let until = |file: &Path, text: &str, times: usize| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(240);
            loop {
                let now = std::fs::read_to_string(file).unwrap_or_default();
                if now.matches(text).count() >= times {
                    return;
                }
                if std::time::Instant::now() > end {
                    let (o, e) = (std::fs::read_to_string(&out), std::fs::read_to_string(&err));
                    panic!("{who}: no `{text}` ({times}) in {}:\n{o:?}\n{e:?}", file.display());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        };
        // A whole file at once, as editors write them.
        let edit = |rel: &str, text: &str| {
            let fresh = app.join("fresh.tmp");
            std::fs::create_dir_all(app.join(rel).parent().unwrap()).unwrap();
            std::fs::write(&fresh, text).unwrap();
            std::fs::rename(&fresh, app.join(rel)).unwrap();
        };
        until(&out, "version 1 [given]\n", 1);
        until(&err, "[app] started\n", 1);
        edit("src/main.dovy", &version(2));
        until(&out, "version 2 [given]\n", 1);
        until(&err, "[app] restarted\n", 1);
        edit("src/main.dovy", &version(2).replace("print(\"version 2 $args\")", "print(nope)"));
        until(&err, "[app] not restarted: the build failed; the last build keeps running\n", 1);
        edit("src/main.dovy", "fun main() {\n    print(\"version 3 leaves\")\n}\n");
        until(&err, "[app] ended with status 0; waiting for a change\n", 1);
        edit("config/application.toml", "greeting = \"hello\"\n");
        until(&err, "[app] ended with status 0; waiting for a change\n", 2);
        edit("src/main.dovy", &version(4));
        until(&out, "version 4 [given]\n", 1);
        until(&err, "[app] restarted\n", 4);
        // The compiler that watches is the one asked to end: the task's
        // process waits for it, and the program ends in order first.
        let watcher = Command::new("pgrep").args(["-P", &child.id().to_string()]).output().unwrap();
        let watcher = String::from_utf8_lossy(&watcher.stdout).trim().to_string();
        assert!(!watcher.is_empty() && !watcher.contains('\n'), "{who}: the task runs one compiler: {watcher:?}");
        assert!(Command::new("kill").args(["-TERM", &watcher]).status().unwrap().success());
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(143), "{who}");
        (std::fs::read_to_string(&out).unwrap(), std::fs::read_to_string(&err).unwrap())
    };
    let a = watched("rust");
    let b = watched("dovyc");
    assert_eq!(a, b, "dovy, then dovyc");
    assert_eq!(
        b.0,
        "version 1 [given]\nversion 1 ends in order\nversion 2 [given]\nversion 2 ends in order\n\
         version 3 leaves\nversion 3 leaves\nversion 4 [given]\nversion 4 ends in order\n"
    );
    assert!(b.1.contains("error: cannot find `nope`\n"), "{}", b.1);

    // `test --watch` from the workspace: the tests of its member run
    // again at each change of the program or of the tests, and a program
    // that does not compile is a run that failed.
    let tested = |who: &str| -> String {
        let work = base.join(format!("by-{who}"));
        let app = work.join("app");
        let twice = |by: &str| format!("fun twice(n: Int): Int = n * {by}\n");
        write(&app, "src/twice.dovy", &twice("2"));
        write(&app, "src/twice_test.dovy", "test \"twice doubles\" {\n    assert twice(2) == 4\n}\n");
        let seen = base.join(format!("{who}.tests"));
        let both = std::fs::File::create(&seen).unwrap();
        let mut child = command(who, "")
            .args(["test", "--watch"])
            .stdin(std::process::Stdio::null())
            .stdout(both.try_clone().unwrap())
            .stderr(both)
            .spawn()
            .unwrap();
        let until = |times: usize| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(240);
            while std::fs::read_to_string(&seen).unwrap_or_default().matches("; waiting for a change\n").count() < times
            {
                if std::time::Instant::now() > end {
                    let _ = Command::new("kill").arg(child.id().to_string()).status();
                    panic!("{who}: run {times} did not end:\n{:?}", std::fs::read_to_string(&seen));
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        };
        let edit = |rel: &str, text: &str| {
            let fresh = app.join("fresh.tmp");
            std::fs::write(&fresh, text).unwrap();
            std::fs::rename(&fresh, app.join(rel)).unwrap();
        };
        until(1);
        edit("src/twice.dovy", &twice("3"));
        until(2);
        edit("src/twice.dovy", &twice(""));
        until(3);
        edit("src/twice.dovy", &twice("2"));
        until(4);
        edit("src/twice_test.dovy", "test \"twice doubles twice\" {\n    assert twice(twice(1)) == 4\n}\n");
        until(5);
        assert!(Command::new("kill").args(["-TERM", &child.id().to_string()]).status().unwrap().success());
        assert_eq!(child.wait().unwrap().code(), None, "{who}: ended by the signal");
        // Without the times and the side's directory.
        let text = std::fs::read_to_string(&seen).unwrap().replace(&format!("by-{who}"), "by");
        let mut plain = String::new();
        for line in text.lines() {
            let line = match (line.starts_with("test result:"), line.starts_with("FAIL test")) {
                (true, _) => line.split(';').next().unwrap(),
                (_, true) => line.split(" (").next().unwrap(),
                _ => line,
            };
            plain.push_str(line);
            plain.push('\n');
        }
        plain
    };
    let a = tested("rust");
    let b = tested("dovyc");
    assert_eq!(a, b, "dovy, then dovyc");
    let runs: Vec<&str> = b.lines().filter(|l| l.starts_with("[tests]") || l.starts_with("test result")).collect();
    assert_eq!(
        runs,
        [
            "test result: ok. 1 passed, 0 failed",
            "[tests] passed; waiting for a change",
            "[tests] change seen, running",
            "test result: FAILED. 0 passed, 1 failed",
            "[tests] failed; waiting for a change",
            "[tests] change seen, running",
            "[tests] failed; waiting for a change",
            "[tests] change seen, running",
            "test result: ok. 1 passed, 0 failed",
            "[tests] passed; waiting for a change",
            "[tests] change seen, running",
            "test result: ok. 1 passed, 0 failed",
            "[tests] passed; waiting for a change",
        ],
        "{b}"
    );
    assert!(b.contains("FAIL test \"twice doubles\"\n") && b.contains("error: expected an expression\n"), "{b}");
    // `--watch` has nothing to watch when nothing runs.
    for who in ["rust", "dovyc"] {
        let out = command(who, "app").args(["test", "--watch", "--no-run"]).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{who}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

/// Scripts (chapter 18.7) in `dovyc` as in `dovy`: the dependencies a
/// script declares in the comments at its top are resolved and locked in
/// `FILE.dovy.lock` beside it, the mistakes those lines can hold are
/// reported with their line, the build of a script is kept between runs
/// and made again when the script or a dependency changes, and `fmt`
/// formats a file with statements at its top.
/// Features of dependencies (chapter 12.7): each package of a build has
/// its own features, chosen by the packages that depend on it, and both
/// compilers choose, report and rebuild alike.
#[test]
fn dovyc_gives_dependencies_their_features_as_dovy_does() {
    if !cfg!(unix) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built = Command::new(&rust).args(["build", "plain.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    // The runtime with `crypto`, which `net.tls` needs when its feature is on.
    write(
        &hello,
        "sealed.dovy",
        "import crypto\n\nfun main() {\n    print(crypto.sha256(Bytes.of([u8(1)])).count)\n}\n",
    );
    let built = Command::new(&rust).args(["build", "sealed.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let app_manifest = |features: &str, lib: &str| {
        format!(
            "[package]\nname = \"app\"\n\n[features]\n{features}\n\n[dependencies]\nlib = {{ path = \"../lib\"{lib} }}\n\
             mid = {{ path = \"../mid\" }}\n"
        )
    };
    let usual = app_manifest("web = [\"lib/tls\"]\nextra = []", ", default-features = false");
    for who in ["rust", "dovyc"] {
        let work = base.join(format!("by-{who}"));
        write(&work, "app/dovy.toml", &usual);
        write(
            &work,
            "app/src/main.dovy",
            "import lib.summary\nimport mid.viaMid\n\nconst WEB: Bool = Feature.enabled(\"web\")\n\nfun main() {\n    print(summary())\n    print(viaMid())\n    \
             print(\"app: web=$WEB\")\n}\n\ntest \"the web brings tls\" {\n    \
             assert summary().contains(\"tls\") == WEB\n}\n",
        );
        write(
            &work,
            "lib/dovy.toml",
            "[package]\nname = \"lib\"\n\n[features]\ndefault = [\"json\"]\njson = []\ntls = [\"fast\"]\nfast = []\nslow = []\nweb = []\n",
        );
        write(
            &work,
            "lib/src/lib.dovy",
            "@When(feature = \"tls\")\npub fun secure(): String = \"tls\"\n\n@When(not feature(\"tls\"))\n\
             pub fun secure(): String = \"plain\"\n\nconst JSON: Bool = Feature.enabled(\"json\")\n\
             const FAST: Bool = Feature.enabled(\"fast\")\nconst SLOW: Bool = Feature.enabled(\"slow\")\n\
             const WEB: Bool = Feature.enabled(\"web\")\n\n\
             pub fun summary(): String = \"lib: ${secure()} json=$JSON fast=$FAST slow=$SLOW web=$WEB\"\n",
        );
        write(
            &work,
            "mid/dovy.toml",
            "[package]\nname = \"mid\"\n\n[dependencies]\nlib = { path = \"../lib\", features = [\"fast\"] }\n",
        );
        write(
            &work,
            "mid/src/lib.dovy",
            "import lib.summary\n\npub fun viaMid(): String = \"mid sees \" + summary()\n",
        );
        write(
            &work,
            "alone/dovy.toml",
            "[package]\nname = \"alone\"\n\n[dependencies]\nlib = { path = \"../lib\", default-features = false }\n",
        );
        write(&work, "alone/src/main.dovy", "import lib.summary\n\nfun main() {\n    print(summary())\n}\n");
        write(
            &work,
            "script.dovy",
            "//! dep: lib = { path = \"lib\", features = [\"slow\"], default-features = false }\nimport lib.summary\n\n\
             print(summary())\n",
        );
        write(&work, "fresh/dovy.toml", "[package]\nname = \"fresh\"\n");
        write(&work, "fresh/src/main.dovy", "fun main() {}\n");
    }
    let run = |who: &str, sub: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        let work = base.join(format!("by-{who}"));
        let out = cmd
            .current_dir(work.join(sub))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", base.join(format!("home-{who}")))
            .args(args)
            .output()
            .unwrap();
        let home = work.display().to_string();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).replace(&home, "WORK"),
            String::from_utf8_lossy(&out.stderr).replace(&home, "WORK"),
        )
    };
    let same = |sub: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let a = run("rust", sub, args);
        let b = run("dovyc", sub, args);
        assert_eq!(a, b, "`{}` in {sub:?} by dovy, then by dovyc", args.join(" "));
        b
    };
    let said = |sub: &str, args: &[&str]| -> String {
        let (status, out, err) = same(sub, args);
        assert_eq!(status, Some(0), "`{}` in {sub:?}: {err}", args.join(" "));
        out
    };
    let refused = |sub: &str, args: &[&str]| -> String {
        let (status, _, err) = same(sub, args);
        assert_eq!(status, Some(1), "`{}` in {sub:?}: {err}", args.join(" "));
        err
    };
    let set = |manifest: &str| {
        for who in ["rust", "dovyc"] {
            write(&base.join(format!("by-{who}")), "app/dovy.toml", manifest);
        }
    };

    // `mid` asks `lib` for `fast` and its defaults; the application asks
    // for neither, and `lib` is built once, with what both ask for. A
    // package reads its own features: `web` is the application's.
    assert_eq!(
        said("app", &["run"]),
        "lib: plain json=true fast=true slow=false web=false\nmid sees lib: plain json=true fast=true slow=false web=false\n\
         app: web=false\n"
    );
    // A feature of the application enables one of `lib`; the build kept
    // from the run before is not taken for this one.
    let web = "lib: tls json=true fast=true slow=false web=false\nmid sees lib: tls json=true fast=true slow=false web=false\n\
               app: web=true\n";
    assert_eq!(said("app", &["--features", "web", "run"]), web);
    assert_eq!(said("app", &["run", "--features=web,extra", "--no-default-features"]), web);
    // The test compares `lib` as built with the application's choice.
    for who in ["rust", "dovyc"] {
        for args in [&["test", "--features", "web"][..], &["test"]] {
            let (status, _, err) = run(who, "app", args);
            assert!(status == Some(0) && err.contains("1 passed, 0 failed"), "{who} {args:?}: {err}");
        }
    }
    same("app", &["check", "--features", "web"]);
    // Alone, `default-features = false` leaves the defaults out; so do
    // the dependency lines of a script.
    assert_eq!(said("alone", &["run"]), "lib: plain json=false fast=false slow=false web=false\n");
    assert_eq!(said("", &["run", "script.dovy"]), "lib: plain json=false fast=false slow=true web=false\n");

    // What cannot be: a feature nobody declares, at each place it can be
    // asked for, and entries that are not lists of names.
    assert_eq!(
        refused("app", &["--features", "nope", "run"]),
        "error: the feature `nope` is not declared in [features]; the features are extra, web\n"
    );
    set(&app_manifest("web = [\"lib/nope\"]", ""));
    // A feature left off asks nothing.
    said("app", &["build"]);
    assert_eq!(
        refused("app", &["build", "--features", "web"]),
        "error: the package `lib` has no feature `nope`; its features are fast, json, slow, tls, web\n"
    );
    set(&app_manifest("web = []", ", features = [\"zip\"]"));
    assert!(refused("app", &["build"]).contains("the package `lib` has no feature `zip`; its features are"));
    set(&app_manifest("web = [\"libx/tls\"]", ""));
    assert_eq!(
        refused("app", &["build"]),
        "error: [features] web: `libx/tls` names a feature of `libx`, which is not a dependency of this package\n"
    );
    set(&app_manifest("web = [\"tls\"]", ""));
    assert_eq!(
        refused("app", &["build"]),
        "error: [features] web: `tls` is not a feature of this package; declare it with `tls = []`\n"
    );
    set(&app_manifest("web = [\"lib/t s\"]", ""));
    assert!(refused("app", &["build"]).contains("`t s` in `lib/t s` is not the name of a feature"));
    for (entry, said) in [
        (", features = \"tls\"", "dependency `lib`: `features` must be a list like `[\"tls\"]`"),
        (", features = [3]", "dependency `lib`: `features` lists names as strings"),
        (", features = [\"a b\"]", "dependency `lib`: `a b` is not the name of a feature"),
        (", default-features = 1", "dependency `lib`: `default-features` is `true` or `false`"),
    ] {
        set(&app_manifest("web = []", entry));
        assert_eq!(refused("app", &["build"]), format!("error: {said}\n"), "{entry}");
    }
    let mid = "[package]\nname = \"mid\"\n\n[dependencies]\nlib = { path = \"../lib\", features = [\"quick\"] }\n";
    for who in ["rust", "dovyc"] {
        write(&base.join(format!("by-{who}")), "mid/dovy.toml", mid);
    }
    set(&usual);
    assert!(refused("app", &["build"]).contains("the package `lib` has no feature `quick`"));

    // An import left out by `@When` brings nothing: a header for another
    // system is not read, and `net.tls` comes only with its feature.
    let elsewhere = if cfg!(target_os = "linux") { "windows" } else { "linux" };
    let guarded = format!(
        "@When(os = \"{elsewhere}\")\nimport c \"not_on_this_system.h\" as other\n\n@When(feature = \"web\")\n\
         import net.tls.{{TlsConfig}}\n\nconst WEB: Bool = Feature.enabled(\"web\")\n\nfun main() {{\n    print(\"web=$WEB\")\n}}\n"
    );
    for who in ["rust", "dovyc"] {
        write(
            &base.join(format!("by-{who}")),
            "guarded/dovy.toml",
            "[package]\nname = \"guarded\"\n\n[features]\nweb = []\n",
        );
        write(&base.join(format!("by-{who}")), "guarded/src/main.dovy", &guarded);
    }
    assert_eq!(said("guarded", &["run"]), "web=false\n");
    let (status, out, _) = same("guarded", &["run", "--features", "web"]);
    assert_eq!((status, out.as_str()), (Some(0), "web=true\n"));

    // A feature the package does not declare is an error wherever its code
    // asks for it: in `@When`, both ways, in a constant and in a dependency.
    let typo = |project: &str, file: &str, text: &str| {
        for who in ["rust", "dovyc"] {
            write(&base.join(format!("by-{who}")), &format!("{project}/{file}"), text);
        }
    };
    let main = "fun main() {}\n";
    for asked in [
        "@When(feature = \"wbe\")\nfun a() {}\n\n",
        "@When(not feature(\"wbe\"))\nfun a() {}\n\n",
        "const WBE: Bool = Feature.enabled(\"wbe\")\n\n",
    ] {
        typo("guarded", "src/main.dovy", &format!("{asked}{main}"));
        let err = refused("guarded", &["build"]);
        assert!(err.contains("`wbe` is not a feature of this package: its only one is `web`"), "{asked}: {err}");
    }
    typo("guarded", "dovy.toml", "[package]\nname = \"guarded\"\n");
    typo("guarded", "src/main.dovy", &format!("@When(feature = \"web\")\nfun a() {{}}\n\n{main}"));
    let err = refused("guarded", &["build"]);
    assert!(err.contains("`web` is not a feature of this package: declare it in [features] of dovy.toml"), "{err}");

    // An optional dependency is a feature by its key: left out, with what
    // only it brings, until something enables it, and locked either way.
    let optional = "[package]\nname = \"app\"\n\n[features]\nall = [\"opt\", \"web\"]\nweb = [\"lib/tls\"]\n\
                    far = [\"opt/far\"]\n\n[dependencies]\nlib = { path = \"../lib\" }\nmid = { path = \"../mid\" }\n\
                    opt = { path = \"../opt\", optional = true }\n";
    let main = "import lib.summary\n\n@When(feature = \"opt\")\nimport opt.hello\n\n\
                const OPT: Bool = Feature.enabled(\"opt\")\n\n@When(feature = \"opt\")\nfun extra(): String = hello()\n\n\
                @When(not feature(\"opt\"))\nfun extra(): String = \"without\"\n\nfun main() {\n    \
                print(\"${summary().contains(\"tls\")} $OPT ${extra()}\")\n}\n";
    for who in ["rust", "dovyc"] {
        let work = base.join(format!("by-{who}"));
        write(&work, "mid/dovy.toml", "[package]\nname = \"mid\"\n\n[dependencies]\nlib = { path = \"../lib\" }\n");
        write(&work, "app/src/main.dovy", main);
        write(
            &work,
            "opt/dovy.toml",
            "[package]\nname = \"opt\"\n\n[features]\nfar = [\"deep/far\"]\n\n[dependencies]\ndeep = { path = \"../deep\" }\n",
        );
        write(&work, "opt/src/lib.dovy", "import deep.depth\n\npub fun hello(): String = \"opt over ${depth()}\"\n");
        write(&work, "deep/dovy.toml", "[package]\nname = \"deep\"\n\n[features]\nfar = []\n");
        write(
            &work,
            "deep/src/lib.dovy",
            "const FAR: Bool = Feature.enabled(\"far\")\n\npub fun depth(): String = \"deep far=$FAR\"\n",
        );
    }
    set(optional);
    assert_eq!(said("app", &["run"]), "false false without\n");
    let lock = std::fs::read_to_string(base.join("by-dovyc/app/dovy.lock")).unwrap();
    assert!(lock.contains("name     = \"opt\"") && lock.contains("name     = \"deep\""), "{lock}");
    assert_eq!(said("app", &["run", "--features", "opt"]), "false true opt over deep far=false\n");
    assert_eq!(said("app", &["run", "--features", "all"]), "true true opt over deep far=false\n");
    assert_eq!(said("app", &["run", "--features", "far"]), "false true opt over deep far=true\n");
    assert_eq!(said("app", &["run"]), "false false without\n");
    // The graph shows them all, and says which the features asked leave out.
    let shown = said("app", &["tree"]);
    assert!(shown.contains("└── opt (../opt) (optional, left out)\n    └── deep (../deep)\n"), "{shown}");
    let shown = said("app", &["tree", "--features", "all"]);
    assert!(shown.contains("└── opt (../opt) (optional)\n") && !shown.contains("left out"), "{shown}");
    let listed = said("app", &["tree", "--json"]);
    assert!(listed.contains("\"name\":\"mid\",") && listed.matches("\"used\":false").count() == 2, "{listed}");
    assert_eq!(said("app", &["tree", "--json", "--features", "opt"]).matches("\"used\":true").count(), 4);
    for who in ["rust", "dovyc"] {
        assert_eq!(std::fs::read_to_string(base.join(format!("by-{who}/app/dovy.lock"))).unwrap(), lock, "{who}");
        write(
            &base.join(format!("by-{who}")),
            "app/src/main.dovy",
            &main.replacen("@When(feature = \"opt\")\nimport", "import", 1),
        );
    }
    assert_eq!(
        refused("app", &["build"]),
        "error: `opt` is an optional dependency, and this build leaves it out\n --> src/main.dovy:3:8\n  |\n\
         3 | import opt.hello\n  |        ^^^^^^^^^\n  |\n\
         help: enable it with the feature `opt`, and put what uses it under `@When(feature = \"opt\")`\n\
         error: could not compile `app`: 1 error\n"
    );
    said("app", &["build", "--features", "opt"]);
    set(&optional.replace("mid = { path = \"../mid\" }", "mid = { path = \"../mid\", optional = 1 }"));
    assert_eq!(refused("app", &["build"]), "error: dependency `mid`: `optional` is `true` or `false`\n");
    set(&optional
        .replace("[dependencies]", "[dev-dependencies]\nmid = { path = \"../mid\", optional = true }\n\n[dependencies]")
        .replace("mid = { path = \"../mid\" }\n", ""));
    assert!(refused("app", &["build"]).contains("dependency `mid`: `optional` is for [dependencies]"));
    for who in ["rust", "dovyc"] {
        write(
            &base.join(format!("by-{who}")),
            "script.dovy",
            "//! dep: lib = { path = \"lib\", optional = true }\nprint(1)\n",
        );
    }
    assert!(
        refused("", &["run", "script.dovy"])
            .contains("line 1: the dependency `lib` is `optional`, which a script has no feature to enable")
    );

    // `dovy add` writes the features asked of what it adds, wherever
    // `--features` stands on the line.
    same("fresh", &["add", "--path", "../lib", "--features", "tls,fast"]);
    same("fresh", &["--features", "slow", "add", "--path", "../mid", "--name", "middle"]);
    same("fresh", &["add", "--path", "../deep", "--optional"]);
    let manifests: Vec<String> = ["rust", "dovyc"]
        .iter()
        .map(|who| std::fs::read_to_string(base.join(format!("by-{who}/fresh/dovy.toml"))).unwrap())
        .collect();
    assert_eq!(manifests[0], manifests[1]);
    assert_eq!(
        manifests[0],
        "[package]\nname = \"fresh\"\n\n[dependencies]\nlib = { path = \"../lib\", features = [\"tls\", \"fast\"] }\n\
         middle = { path = \"../mid\", features = [\"slow\"] }\ndeep = { path = \"../deep\", optional = true }\n"
    );
}

#[test]
fn dovyc_runs_scripts_with_dependencies_as_dovy_does() {
    if !cfg!(unix) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_dovy"));
    let hello = base.join("runtime");
    write(&hello, "plain.dovy", "fun main() {\n    print(1)\n}\n");
    let built = Command::new(&rust).args(["build", "plain.dovy"]).current_dir(&hello).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let command = |who: &str| -> Command {
        let mut cmd = if who == "rust" {
            Command::new(&rust)
        } else {
            let mut c = Command::new(&exe);
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", hello.join(".dovy-build"));
            c
        };
        cmd.current_dir(base.join(format!("by-{who}")))
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", base.join(format!("home-{who}")))
            .env_remove("DOVY_FINGERPRINT");
        cmd
    };
    let greeting = |how: &str| format!("pub fun greeting(who: String): String = \"{how}, $who\"\n");
    let script = "#!/usr/bin/env dovy run\n// Greets whoever is named.\n//! dep: greet = { path = \"../libs/greet\" }\n\n\
                  import greet.words.{greeting}\n\nlet who = args.first ?? \"you\"\nprint(greeting(who))\n";
    for who in ["rust", "dovyc"] {
        let work = base.join(format!("by-{who}"));
        write(&work, "libs/greet/dovy.toml", "[package]\nname = \"greet\"\nversion = \"1.2.0\"\n");
        write(&work, "libs/greet/src/words/words.dovy", &greeting("hello"));
        write(&work, "tools/hi.dovy", script);
        write(&work, "empty.dovy", "//! dep: greet =\nprint(1)\n");
        write(&work, "late.dovy", "print(1)\n//! dep: greet = \"1\"\n");
        write(
            &work,
            "twice.dovy",
            "//! dep: greet = { path = \"libs/greet\" }\n//! dep: greet = { path = \"libs/greet\" }\nprint(1)\n",
        );
        write(&work, "named.dovy", "//! dep: Greet = \"1\"\nprint(1)\n");
        write(&work, "nowhere.dovy", "//! dep: greet = { path = \"nowhere\" }\nprint(1)\n");
        write(
            &work,
            "main.dovy",
            "//! dep: greet = { path = \"libs/greet\" }\nimport greet.words.{greeting}\n\nfun main() {\n    print(greeting(\"main\"))\n}\n",
        );
        write(&work, "loose.dovy", "let x = 1\nprint( x+1 )\nfun   twice(n: Int): Int = n*2\n");
    }
    // Status, output and errors, without the side's directory.
    let run = |who: &str, args: &[&str]| -> (Option<i32>, String, String) {
        let out = command(who).args(args).output().unwrap();
        let plain = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(&format!("by-{who}"), "by");
        (out.status.code(), plain(&out.stdout), plain(&out.stderr))
    };
    let same = |args: &[&str]| -> (Option<i32>, String, String) {
        let (a, b) = (run("rust", args), run("dovyc", args));
        assert_eq!(a, b, "dovy, then dovyc: {args:?}");
        b
    };
    // The one build each side keeps, and when it was written.
    let kept = |who: &str| -> Vec<(String, std::time::SystemTime)> {
        let all = base.join(format!("home-{who}")).join("cache").join("scripts");
        let mut found = Vec::new();
        for dir in std::fs::read_dir(&all).into_iter().flatten().flatten() {
            for file in std::fs::read_dir(dir.path()).unwrap().flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                if name != "fingerprint" {
                    found.push((name, file.metadata().unwrap().modified().unwrap()));
                }
            }
        }
        found
    };

    assert_eq!(same(&["run", "tools/hi.dovy", "--", "Dana"]), (Some(0), "hello, Dana\n".to_string(), String::new()));
    for who in ["rust", "dovyc"] {
        let lock = std::fs::read_to_string(base.join(format!("by-{who}/tools/hi.dovy.lock"))).unwrap();
        assert!(lock.contains("name     = \"greet\"\nsource   = \"path+../libs/greet\"\n"), "{who}: {lock}");
        assert!(!base.join(format!("by-{who}/tools/dovy.lock")).exists(), "{who}");
    }
    let lock = |who: &str| std::fs::read_to_string(base.join(format!("by-{who}/tools/hi.dovy.lock"))).unwrap();
    assert_eq!(lock("rust"), lock("dovyc"));
    // The second run starts the build the first one kept.
    let first: Vec<_> = ["rust", "dovyc"].iter().map(|who| kept(who)).collect();
    for (who, kept) in ["rust", "dovyc"].iter().zip(&first) {
        assert_eq!(kept.len(), 1, "{who}: one build is kept: {kept:?}");
        assert!(kept[0].0.starts_with("hi"), "{who}: {kept:?}");
    }
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert_eq!(same(&["run", "tools/hi.dovy"]), (Some(0), "hello, you\n".to_string(), String::new()));
    assert_eq!(first, ["rust", "dovyc"].iter().map(|who| kept(who)).collect::<Vec<_>>(), "built again");
    // A change to a dependency, then to the script, builds again, and
    // the new build replaces the one kept.
    for who in ["rust", "dovyc"] {
        write(&base.join(format!("by-{who}")), "libs/greet/src/words/words.dovy", &greeting("good day"));
    }
    assert_eq!(same(&["run", "tools/hi.dovy"]), (Some(0), "good day, you\n".to_string(), String::new()));
    for who in ["rust", "dovyc"] {
        write(&base.join(format!("by-{who}")), "tools/hi.dovy", &script.replace("\"you\"", "\"all\""));
    }
    assert_eq!(same(&["run", "tools/hi.dovy"]), (Some(0), "good day, all\n".to_string(), String::new()));
    for (who, before) in ["rust", "dovyc"].iter().zip(&first) {
        let now = kept(who);
        assert_eq!(now.len(), 1, "{who}: {now:?}");
        assert_ne!(&now, before, "{who}: the change was built");
    }
    // `check` and `build` read the same lines; a file with `main` may
    // declare dependencies too.
    assert_eq!(same(&["check", "tools/hi.dovy"]).0, Some(0));
    assert_eq!(same(&["run", "main.dovy"]), (Some(0), "good day, main\n".to_string(), String::new()));

    // The mistakes, each with its line.
    for (file, message) in [
        (
            "empty.dovy",
            "empty.dovy: line 1: `//! dep:` takes one dependency as dovy.toml writes it, such as `//! dep: http = \"2.1\"`, not `greet =`",
        ),
        (
            "late.dovy",
            "late.dovy: line 2: a script declares its dependencies in the comments at its top, before its first line of code",
        ),
        ("twice.dovy", "twice.dovy: line 2: the dependency `greet` is declared twice"),
        ("named.dovy", "named.dovy: line 1: dependency `Greet`: the key is the name the code imports"),
    ] {
        let (status, out, err) = same(&["run", file]);
        assert_eq!((status, out.as_str()), (Some(1), ""), "{file}: {err}");
        assert!(err.starts_with(&format!("error: {message}")), "{file}: {err}");
    }
    let (status, _, err) = same(&["run", "nowhere.dovy"]);
    assert_eq!(status, Some(1), "{err}");
    assert!(err.starts_with("error: nowhere.dovy: `nowhere` needs the path dependency "), "{err}");

    // `fmt` on a script.
    assert_eq!(same(&["fmt", "--check", "loose.dovy"]).0, Some(1));
    assert_eq!(same(&["fmt", "loose.dovy"]), (Some(0), String::new(), "Formatted 1 file\n".to_string()));
    for who in ["rust", "dovyc"] {
        let text = std::fs::read_to_string(base.join(format!("by-{who}/loose.dovy"))).unwrap();
        assert_eq!(text, "let x = 1\nprint(x + 1)\nfun twice(n: Int): Int = n * 2\n", "{who}");
    }
    assert_eq!(same(&["fmt", "--check", "tools/hi.dovy"]).0, Some(0));
}

/// The scripts `dovyc` carries (`embed` reads only inside its project)
/// are copies of the ones `dovy` carries: a change goes to both.
#[test]
fn the_scripts_dovyc_carries_are_those_of_dovy() {
    for name in ["jupyter_kernel.py", "dap_fibers.py", "dap_values.py", "py_profile.py", "py_units.py"] {
        let read = |dir: &str| std::fs::read_to_string(root().join(dir).join(name)).unwrap().replace("\r\n", "\n");
        assert_eq!(
            read("src/compiler-rs/dovy_cli/src"),
            read("src/compiler/src"),
            "{name}: copy src/compiler-rs/dovy_cli/src/{name} to src/compiler/src/{name}"
        );
    }
    for name in ["loader.js", "loader.d.ts", "page.html"] {
        let read = |dir: &str| std::fs::read_to_string(root().join(dir).join(name)).unwrap().replace("\r\n", "\n");
        assert_eq!(
            read("src/compiler-rs/dovy_runtime_web/src"),
            read("src/compiler/src/driver/web"),
            "{name}: copy src/compiler-rs/dovy_runtime_web/src/{name} to src/compiler/src/driver/web/{name}"
        );
    }
}

/// The table of the runtime's components `dovyc` reads the symbols of a
/// program with is the one written from the runtime's sources.
#[test]
fn the_runtime_components_of_dovyc_are_current() {
    let src = root().join("src/compiler-rs/dovy_runtime/src");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&src).unwrap().flatten().map(|e| e.path()).collect();
    files.sort();
    let mut wanted = Vec::new();
    for file in files {
        let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else { continue };
        let component = if stem == "lib" { "core" } else { stem };
        for line in std::fs::read_to_string(&file).unwrap_or_default().lines() {
            let Some(at) = line.find("fn dovy_rt_") else { continue };
            if !line.contains("extern \"C\"") {
                continue;
            }
            let name: String = line[at + 3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            wanted.push(format!("    \"{name} {component}\","));
        }
    }
    let table = std::fs::read_to_string(root().join("src/compiler/src/driver/rtparts.dovy")).unwrap();
    let listed: Vec<&str> = table.lines().filter(|l| l.starts_with("    \"")).collect();
    assert_eq!(
        listed, wanted,
        "src/compiler/src/driver/rtparts.dovy is out of date: run `python3 src/compiler/tools/components.py`"
    );
}

/// The files under `dir` with their texts, sorted.
fn tree_of(dir: &Path) -> Vec<(String, String)> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, base, out);
            } else {
                let rel = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                out.push((rel, std::fs::read_to_string(&path).unwrap_or_default()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Whether this processor runs code built for x86-64-v3 (AVX2).
fn has_avx2() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}

/// The signal that ended a process, where the system has signals.
fn signal_of(status: std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.signal()
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

/// `dovy bind cpp` writes the package `import cpp` makes and its shims,
/// and `dovyc bind cpp` writes the same files (chapter 15.6).
#[test]
fn dovyc_binds_a_cpp_header_as_dovy_does() {
    if !Command::new("clang++").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("skipped: no clang++");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let exe = dovyc(&base);
    let header = root().join("tests/conformance/run/cpp_types.hpp");
    for (who, bin) in [("dovy", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovyc", exe.clone())] {
        let out = Command::new(&bin)
            .args(["bind", "cpp"])
            .arg(&header)
            .args(["--as", "zoo", "-o"])
            .arg(base.join(format!("by-{who}")))
            .output()
            .unwrap();
        assert!(out.status.success(), "{who} bind cpp: {}", String::from_utf8_lossy(&out.stderr));
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(said.contains("(1 not bound, listed at the end of the package)"), "{who}: {said}");
        let bad = Command::new(&bin).args(["bind", "cpp"]).arg(&header).args(["--as", "9x"]).output().unwrap();
        assert!(!bad.status.success());
        assert!(String::from_utf8_lossy(&bad.stderr).contains("`9x` cannot name a package"), "{who}");
    }
    for file in ["zoo.dovy", "zoo.shims.cpp"] {
        let rust = std::fs::read_to_string(base.join("by-dovy").join(file)).unwrap();
        let dovy = std::fs::read_to_string(base.join("by-dovyc").join(file)).unwrap();
        assert_eq!(rust, dovy, "{file} differs between the compilers");
    }
    let package = std::fs::read_to_string(base.join("by-dovy/zoo.dovy")).unwrap();
    for wanted in
        ["pub enum Diet: c.Int {", "pub trait AnimalLike {", "pub(read) class Label(", "pub unsafe fun twiceDouble("]
    {
        assert!(package.contains(wanted), "no `{wanted}` in:\n{package}");
    }
    // Callbacks, `implement` and `dynamic_cast` too, results, optionals
    // and vectors of classes, operators, `std::unique_ptr` given to C++,
    // namespaces and maps.
    for stem in ["cpp_callbacks", "cpp_results", "cpp_more"] {
        let header = root().join(format!("tests/conformance/run/{stem}.hpp"));
        for (who, bin) in [("dovy", PathBuf::from(env!("CARGO_BIN_EXE_dovy"))), ("dovyc", exe.clone())] {
            let out = Command::new(&bin)
                .args(["bind", "cpp"])
                .arg(&header)
                .arg("-o")
                .arg(base.join(format!("{stem}-{who}")))
                .output()
                .unwrap();
            assert!(out.status.success(), "{who} bind cpp: {}", String::from_utf8_lossy(&out.stderr));
        }
        for file in [format!("{stem}.dovy"), format!("{stem}.shims.cpp")] {
            let rust = std::fs::read_to_string(base.join(format!("{stem}-dovy")).join(&file)).unwrap();
            let dovy = std::fs::read_to_string(base.join(format!("{stem}-dovyc")).join(&file)).unwrap();
            assert_eq!(rust, dovy, "{file} differs between the compilers");
        }
    }
    let package = std::fs::read_to_string(base.join("cpp_callbacks-dovy/cpp_callbacks.dovy")).unwrap();
    for wanted in
        ["shared class __Callbacks0()", "pub unsafe static fun implement(", "pub unsafe static fun fromShape("]
    {
        assert!(package.contains(wanted), "no `{wanted}` in:\n{package}");
    }
    let package = std::fs::read_to_string(base.join("cpp_results-dovy/cpp_results.dovy")).unwrap();
    for wanted in [
        "pub unsafe fun parse(s: String): Result<Int, cppbridge.CppError>",
        "pub unsafe fun half(n: Int): Int?",
        "pub unsafe fun total(items: List<Item>): Int",
    ] {
        assert!(package.contains(wanted), "no `{wanted}` in:\n{package}");
    }
    let package = std::fs::read_to_string(base.join("cpp_more-dovy/cpp_more.dovy")).unwrap();
    for wanted in [
        "pub unsafe fun add(o: Vec): Result<Vec, cppbridge.CppError>",
        "pub unsafe fun neg(): Result<Vec, cppbridge.CppError>",
        "pub unsafe fun lessThan(o: Vec): Result<Bool, cppbridge.CppError>",
        "pub unsafe fun show2(): String",
        "pub unsafe fun put(s: Shape): Result<Unit, cppbridge.CppError>",
        "pub unsafe fun counts(words: List<String>): Result<Map<String, Int>, cppbridge.CppError>",
        "// namespace geo::detail: Point2 as Point, area2 as area",
    ] {
        assert!(package.contains(wanted), "no `{wanted}` in:\n{package}");
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The driver of the compiler written in Dovy (`compiler/src/driver/`,
//! roadmap Phase 3 step 5) is checked against this one: `dovyc unit` must
//! lay out the unit of every project of the repository as `dovy unit`
//! does (the projects, their dependencies, the standard library's
//! packages pulled in by imports, every file with its package), write
//! the same lock file, and fail with the same message where `dovy` fails;
//! and with the first pass, collect the same signatures from it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Build `compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .arg(root().join("compiler"))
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
        .arg(root().join("std"))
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
        .arg(root().join("std"))
        .arg(root().join("crates/dovy_hir/src"))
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
        write(dir, "bind/c/include/c_import.h", include_str!("../../../tests/conformance/run/c_import.h"));
        write(dir, "bind/c/include/c_inline.h", include_str!("../../../tests/conformance/run/c_inline.h"));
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
    for part in ["db", "db-drivers", "packages", "tutorials", "compiler", "ui", "ai"] {
        if root().join(part).is_dir() {
            copy_tree(&root().join(part), &work.join(part));
        }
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

/// `dovyc` reads the standard library's files from `std/` in the order
/// `dovy` lists them, which is the order a unit holds them in.
#[test]
fn dovyc_lists_the_standard_library_as_dovy_does() {
    let quoted = |text: &str, start: &str, end: &str| -> Vec<(String, String)> {
        let from = text.find(start).expect("the list starts");
        let body = &text[from..from + text[from..].find(end).expect("the list ends")];
        let strings: Vec<&str> = body.split('"').skip(1).step_by(2).collect();
        strings.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0].to_string(), c[1].to_string())).collect()
    };
    let rust = std::fs::read_to_string(root().join("crates/dovy_cli/src/stdlib.rs")).unwrap();
    let dovy = std::fs::read_to_string(root().join("compiler/src/driver/stdlib.dovy")).unwrap();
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
        "compiler/src/driver/stdlib.dovy lists other files than crates/dovy_cli/src/stdlib.rs"
    );
}

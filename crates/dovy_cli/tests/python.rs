// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Python interop (chapter 15.3): programs that import Python modules and
//! the `python` package, linked with the embedded interpreter. Skipped
//! where no Python 3.12 or newer with `python3-config` is installed.

use std::path::Path;
use std::process::{Command, Output};

/// Whether a Python the bridge can embed is installed.
fn python() -> bool {
    let config = std::env::var("DOVY_PYTHON_CONFIG").unwrap_or_else(|_| "python3-config".into());
    // Windows has no `python3-config`; `dovy` links the interpreter's
    // `libs/python3XY.lib` instead.
    let embeds = cfg!(windows)
        || Command::new(&config).args(["--ldflags", "--embed"]).output().is_ok_and(|o| o.status.success());
    let python = interpreter();
    let recent = Command::new(python)
        .args(["-c", "import sys; sys.exit(0 if sys.version_info >= (3, 12) else 1)"])
        .status()
        .is_ok_and(|s| s.success());
    if !(embeds && recent) {
        eprintln!("skipped: no Python 3.12 or newer with python3-config");
    }
    embeds && recent
}

/// A `file://` URL of a directory, with forward slashes and three slashes
/// before a Windows drive (`file:///C:/...`), as pip reads it.
fn file_url(path: &Path) -> String {
    let s = path.display().to_string().replace('\\', "/");
    if s.starts_with('/') { format!("file://{s}") } else { format!("file:///{s}") }
}

/// The Python `dovy` uses: `DOVY_PYTHON`, else `python3` (`python` on Windows).
fn interpreter() -> String {
    std::env::var("DOVY_PYTHON").unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.into())
}

/// A Python 3.12 or newer to import an extension module.
fn module_python() -> bool {
    let recent = Command::new(interpreter())
        .args(["-c", "import sys; sys.exit(0 if sys.version_info >= (3, 12) else 1)"])
        .status()
        .is_ok_and(|s| s.success());
    if !recent {
        eprintln!("skipped: no Python 3.12 or newer");
    }
    recent
}

fn run(dir: &Path, name: &str, source: &str) -> Output {
    let file = dir.join(name);
    std::fs::write(&file, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run", name])
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_CHECK_LEAKS", "1")
        .output()
        .expect("dovy runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).replace("\r\n", "\n")
}

/// A program that uses what `std.python` gives is accepted, with no Python
/// installed, and runs where there is one.
#[test]
fn a_program_that_uses_python_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("python/calls.dovy");
    std::fs::write(dir.path().join("calls.dovy"), source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["check", "calls.dovy"])
        .current_dir(dir.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    assert!(out.status.success(), "{}", text(&out.stderr));
    if !python() {
        return;
    }
    let out = run(dir.path(), "calls.dovy", source);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "4\n5 5 int true false\ntrue a\n2 None\n3\ntrue\n5\n2\n7\nZeroDivisionError: division by zero\n"
    );
}

#[test]
fn modules_are_called_with_ints_strings_and_lists() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        "calls.dovy",
        r#"import py "math"
import py "json" as js

fun main() {
    print(math.gcd(48, 18))
    print(math.sqrt(2.0))
    let m: Map<String, dyn> = ["a": 1, "b": [1, 2, 3]]
    print(js.dumps(m))
    let back = js.loads("{\"x\": [10, 20, 30], \"name\": \"dovy\"}")
    print(back["name"])
    let n = back["x"][2] as Int
    print(n + 1)
    print(math.factorial(5) * 2)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "6\n1.4142135623730951\n{\"a\": 1, \"b\": [1, 2, 3]}\ndovy\n31\n240\n");
    // Code working with Python is `dyn` by design: no warning.
    assert!(!text(&out.stderr).contains("warning"), "{}", text(&out.stderr));
}

#[test]
fn python_exceptions_become_errors() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        "errors.dovy",
        r#"import python

fun main() {
    python.exec("def half(n):\n    if n % 2:\n        raise ValueError(f'{n} is odd')\n    return n // 2\n").orFail("exec")
    let main = python.module("__main__").orFail("main")
    print(main.invoke("half", 10).orFail("half").toInt().orFail("int"))
    match main.invoke("half", 7) {
        Ok(v) -> print("no error")
        Err(e) -> {
            print(e.type)
            print(e.message)
            print(e.traceback.contains("in half"))
        }
    }
    match python.module("no_such_module_here") {
        Ok(m) -> print("imported")
        Err(e) -> print(e.type)
    }
    let builtins = python.module("builtins").orFail("builtins")
    print(builtins.invoke("sorted", [3, 1, 2]).orFail("sorted").show())
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "5\nValueError\nValueError: 7 is odd\ntrue\nModuleNotFoundError\n[1, 2, 3]\n");
}

#[test]
fn an_exception_through_dyn_fails_the_program() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(tmp.path(), "fails.dovy", "import py \"math\"\n\nfun main() {\n    print(math.sqrt(-1.0))\n}\n");
    assert!(!out.status.success());
    let err = text(&out.stderr);
    // Python before 3.14 words the error differently.
    assert!(
        err.contains("ValueError: expected a nonnegative input") || err.contains("ValueError: math domain error"),
        "{err}"
    );
}

#[test]
fn dyn_calls_give_results_convert_iterate_and_enter() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        "widened.dovy",
        r#"import py "math"
import py "json"
import py "collections" as col
import py "fractions" as fr
import py "io"
import python

fun root(x: f64): Result<f64> {
    let r = math.sqrt(x)?
    return Ok(r as f64)
}

fun main() {
    // `?` on a call through `dyn`.
    print(root(16.0))
    match root(-1.0) {
        Ok(v) -> print("no error")
        Err(e) -> print("error: ${e.message}")
    }
    // `as` conversions of containers.
    let xs = json.loads("[1, 2, 3]") as List<Int>
    print(xs.count + xs[2])
    let m = json.loads("{\"a\": 1.5, \"b\": 2}") as Map<String, f64>
    print(m["b"])
    let s = python.eval("{3, 1, 3}").orFail("eval").toDyn() as Set<Int>
    print(s.count)
    let t = python.eval("(4, 5)").orFail("eval").toDyn() as List<Int>
    print(t)
    // Large ints.
    let big = math.factorial(30)
    print(big)
    print(math.factorial(25) == math.factorial(25))
    // Named arguments.
    print(json.dumps([3, 1], indent = 2))
    print(json.dumps(["b": 1, "a": 2], sort_keys = true))
    // Iteration.
    var total = 0
    for k in python.eval("range(5)").orFail("eval").toDyn() {
        total += k as Int
    }
    print(total)
    for w in col.Counter("abca").most_common(2) {
        print(w[0])
    }
    // Operators on Python objects.
    let half = fr.Fraction(1, 2)
    let third = fr.Fraction(1, 3)
    print(half + third)
    print(half * 2)
    print(1 - half)
    print(half > third)
    // `use` for `with`.
    use buffer = io.StringIO("text in a buffer")
    print(buffer.read())
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        // Python before 3.14 words the error differently.
        text(&out.stdout).replace("math domain error", "expected a nonnegative input, got -1.0"),
        "Ok(4)\nerror: ValueError: expected a nonnegative input, got -1.0\n6\n2\n2\n[4, 5]\n\
         265252859812191058636308480000000\ntrue\n[\n  3,\n  1\n]\n{\"a\": 2, \"b\": 1}\n10\na\nb\n\
         5/6\n1\n1/2\ntrue\ntext in a buffer\n"
    );
}

#[test]
fn an_exception_as_a_statement_is_not_dropped() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        "dropped.dovy",
        "import py \"math\"\n\nfun main() {\n    math.sqrt(-1.0)\n    print(\"not reached\")\n}\n",
    );
    assert!(!out.status.success());
    assert_eq!(text(&out.stdout), "");
    assert!(text(&out.stderr).contains("ValueError"), "{}", text(&out.stderr));
}

/// A wheel of one module, `greet`, in a directory pip reads as an index.
const MAKE_WHEEL: &str = r#"import zipfile, os, hashlib, base64, sys
root = sys.argv[1]
os.makedirs(os.path.join(root, "greet"), exist_ok=True)
files = {
    "greet/__init__.py": "def hello(name):\n    return 'hello ' + name\n__version__ = '1.0'\n",
    "greet-1.0.dist-info/METADATA": "Metadata-Version: 2.1\nName: greet\nVersion: 1.0\n",
    "greet-1.0.dist-info/WHEEL": "Wheel-Version: 1.0\nGenerator: test\nRoot-Is-Purelib: true\nTag: py3-none-any\n",
}
rec = []
with zipfile.ZipFile(os.path.join(root, "greet", "greet-1.0-py3-none-any.whl"), "w") as z:
    for n, t in files.items():
        z.writestr(n, t)
        h = base64.urlsafe_b64encode(hashlib.sha256(t.encode()).digest()).rstrip(b"=").decode()
        rec.append(f"{n},sha256={h},{len(t)}")
    rec.append("greet-1.0.dist-info/RECORD,,")
    z.writestr("greet-1.0.dist-info/RECORD", "\n".join(rec) + "\n")
"#;

#[test]
fn python_dependencies_install_into_a_locked_environment() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let wheels = tmp.path().join("wheels");
    let python = std::env::var("DOVY_PYTHON").unwrap_or_else(|_| "python3".into());
    let made = Command::new(&python).arg("-I").arg("-c").arg(MAKE_WHEEL).arg(&wheels).status().unwrap();
    assert!(made.success());
    let project = tmp.path().join("app");
    std::fs::create_dir_all(project.join("src")).unwrap();
    let index = file_url(&wheels.join("greet"));
    std::fs::write(
        project.join("dovy.toml"),
        format!(
            "[package]\nname = \"app\"\n\n[python-dependencies]\ngreet = {{ version = \"1.0\", index = \"{index}\" }}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        project.join("src/main.dovy"),
        "import py \"greet\"\n\nfun main() {\n    print(greet.hello(\"dovy\"))\n}\n",
    )
    .unwrap();
    let dovy = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).current_dir(&project).env("NO_COLOR", "1").output().unwrap()
    };
    let out = dovy(&["run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "hello dovy\n");
    // The wheel is pinned with its hash.
    let lock = std::fs::read_to_string(project.join("dovy.lock")).unwrap();
    assert!(lock.contains("kind     = \"python\"") && lock.contains("name     = \"greet\""), "{lock}");
    assert!(lock.contains("version  = \"1.0\"") && lock.contains("sha256"), "{lock}");
    // Without its environment, the lock file installs it again.
    std::fs::remove_dir_all(project.join("target/python")).unwrap();
    let out = dovy(&["run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "hello dovy\n");
    assert_eq!(std::fs::read_to_string(project.join("dovy.lock")).unwrap(), lock);
    // A release build ships it next to the executable.
    let out = dovy(&["build", "--release"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(project.join("target/release/lib/python/greet/__init__.py").is_file());
    assert!(!project.join("target/release/lib/python/pip").exists());
    std::fs::remove_dir_all(project.join("target/python")).unwrap();
    let run = Command::new(project.join("target/release/app")).output().unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert_eq!(text(&run.stdout), "hello dovy\n");
}

#[test]
fn fibers_share_the_interpreter() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        "fibers.dovy",
        r#"import py "math"
import py "hashlib"

fun work(i: Int): Int {
    var total = 0
    for k in 0..200 {
        total += math.gcd(i * 12, k * 18) as Int
    }
    return total
}

fun main() {
    var tasks: List<Task<Int>> = []
    for i in 0..16 {
        tasks.add(async { work(i) })
    }
    var sum = 0
    for t in tasks {
        sum += await t
    }
    print(sum)
    print(hashlib.sha256("dovy".bytes()).hexdigest())
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "440736\nea902028faa840ff44ced9f917fa434c2f066e18a5a98bd2056d4114797fb387\n");
}

#[test]
fn programs_without_python_do_not_link_it() {
    let tmp = tempfile::tempdir().unwrap();
    let out = run(tmp.path(), "plain.dovy", "fun main() {\n    print(\"no python\")\n}\n");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "no python\n");
    if cfg!(target_os = "macos") && python() {
        let build = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "plain.dovy"])
            .current_dir(tmp.path())
            .output()
            .unwrap();
        assert!(build.status.success(), "{}", text(&build.stderr));
        let libs = Command::new("otool").arg("-L").arg(tmp.path().join("plain")).output().unwrap();
        assert!(!text(&libs.stdout).contains("Python"), "{}", text(&libs.stdout));
    }
}

#[test]
fn stubs_give_modules_static_types() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("stubs")).unwrap();
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"typed\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(
        root.join("stubs/math.pyi"),
        "from typing import SupportsIndex, overload\n\npi: float\n\ndef gcd(*integers: SupportsIndex) -> int: ...\ndef sqrt(x: float, /) -> float: ...\ndef isclose(a: float, b: float, *, rel_tol: float = 1e-09, abs_tol: float = 0.0) -> bool: ...\ndef log(x: float, base: float = ...) -> float: ...\ndef comb(n: int, k: int, /) -> int: ...\nclass Fraction: ...\n",
    )
    .unwrap();
    let main = r#"import py "math"
import python.{PyError}

fun pairs(): Result<Int, PyError> {
    let n: Int = math.comb(5, 2)?
    return Ok(n * 2)
}

fun main() {
    let pi: f64 = math.pi
    print(pi > 3.14)
    print(math.sqrt(16.0))
    print(math.isclose(1.0, 1.0000001, rel_tol = 0.001))
    print(math.log(8.0, base = 2.0))
    print(math.log(1.0))
    print(math.gcd(12, 18))
    print(pairs())
    match math.sqrt(-1.0) {
        Ok(x) -> print("no error: $x")
        Err(e) -> print(e.type)
    }
}
"#;
    std::fs::write(root.join("src/main.dovy"), main).unwrap();
    let out =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("run").current_dir(root).env("NO_COLOR", "1").output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "true\nOk(4)\nOk(true)\nOk(3)\nOk(0)\nOk(6)\nOk(20)\nValueError\n");
    // The stub's types are checked when the program is compiled.
    std::fs::write(
        root.join("src/main.dovy"),
        "import py \"math\"\n\nfun main() {\n    print(math.sqrt(\"two\"))\n}\n",
    )
    .unwrap();
    let bad =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").current_dir(root).env("NO_COLOR", "1").output().unwrap();
    assert!(!bad.status.success());
    assert!(text(&bad.stderr).replace('\\', "/").contains("src/main.dovy"), "{}", text(&bad.stderr));
}

#[test]
fn stubs_give_classes_and_tuples_static_types() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("stubs")).unwrap();
    std::fs::create_dir_all(root.join("py")).unwrap();
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"shapes\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(
        root.join("py/geo.py"),
        "import math\n\nclass Point:\n    def __init__(self, x, y=0.0):\n        self.x = x\n        self.y = y\n    def norm(self):\n        return math.hypot(self.x, self.y)\n    def moved(self, dx, dy):\n        return Point(self.x + dx, self.y + dy)\n    @property\n    def label(self):\n        return f\"({self.x:g}, {self.y:g})\"\n    @staticmethod\n    def parse(text):\n        x, y = text.split(\",\")\n        return Point(float(x), float(y))\n    @classmethod\n    def unit(cls):\n        return cls(1.0, 0.0)\n\ndef origin():\n    return Point(0.0)\n\ndef distance(a, b):\n    return math.hypot(a.x - b.x, a.y - b.y)\n\ndef divmod_(a, b):\n    return divmod(a, b)\n\ndef split(text):\n    return tuple(text.split(\",\"))\n\ndef swap(t):\n    return (t[1], t[0])\n",
    )
    .unwrap();
    std::fs::write(
        root.join("stubs/geo.pyi"),
        "class Point:\n    x: float\n    y: float\n    def __init__(self, x: float, y: float = 0.0) -> None: ...\n    def norm(self) -> float: ...\n    def moved(self, dx: float, dy: float) -> Point: ...\n    @property\n    def label(self) -> str: ...\n    @staticmethod\n    def parse(text: str) -> Point: ...\n    @classmethod\n    def unit(cls) -> Point: ...\n\ndef origin() -> Point: ...\ndef distance(a: Point, b: Point) -> float: ...\ndef divmod_(a: int, b: int) -> tuple[int, int]: ...\ndef split(text: str) -> tuple[str, ...]: ...\ndef swap(t: tuple[int, str]) -> tuple[str, int]: ...\n",
    )
    .unwrap();
    let main = r#"import py "geo"
import python.{PyError}

// The stub's classes are types.
fun far(p: geo.Point, q: geo.Point): Result<f64, PyError> = geo.distance(p, q)

fun walk(): Result<f64, PyError> {
    let p = geo.Point(3.0, 4.0)?
    let q = p.moved(1.0, -1.0)?
    print(q.label)
    let x: f64 = q.x
    print(x)
    return geo.distance(q, geo.origin()?)
}

fun main() {
    print(walk())
    match geo.divmod_(17, 5) {
        Ok((q, r)) -> print("$q rem $r")
        Err(e) -> print(e.type)
    }
    print(geo.split("a,b,c"))
    print(geo.swap((1, "one")))
    match geo.Point(2.0) {
        Ok(p) -> print(p.norm())
        Err(e) -> print(e.type)
    }
    // Static and class methods are called on the class.
    match geo.Point.parse("6,8") {
        Ok(p) -> print(far(p, geo.Point.unit().orFail("no unit point")))
        Err(e) -> print(e.type)
    }
    match geo.Point.parse("nope") {
        Ok(p) -> print(p.label)
        Err(e) -> print(e.type)
    }
}
"#;
    std::fs::write(root.join("src/main.dovy"), main).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("run")
        .current_dir(root)
        .env("NO_COLOR", "1")
        .env("PYTHONPATH", root.join("py"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "(4, 3)\n4\nOk(5)\n3 rem 2\nOk([a, b, c])\nOk((one, 1))\nOk(2)\nOk(9.433981132056603)\nValueError\n"
    );
    // A wrong class or tuple is caught when the program is compiled.
    std::fs::write(
        root.join("src/main.dovy"),
        "import py \"geo\"\n\nfun main() {\n    print(geo.swap((\"one\", 1)))\n}\n",
    )
    .unwrap();
    let bad =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").current_dir(root).env("NO_COLOR", "1").output().unwrap();
    assert!(!bad.status.success());
}

#[test]
fn matrices_cross_as_nested_lists_and_multiply_with_at() {
    if !python() {
        return;
    }
    let has_numpy = Command::new(interpreter()).args(["-c", "import numpy"]).status().is_ok_and(|s| s.success());
    if !has_numpy {
        eprintln!("skipped: no NumPy");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "m.dovy",
        r#"import py "numpy" as np

fun main() {
    let a: dyn = np.array([[1.0, 2.0], [3.0, 4.0]])
    let b: dyn = np.array([[1, 0], [0, 1]])
    let p = a @ b @ a
    print(p.tolist() as List<List<f64>>)
    let singles: List<f32> = [f32(0.5), f32(1.5)]
    print(np.array(singles).sum())
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "[[7, 10], [15, 22]]\n2.0\n");
}

/// `python.numpy`: typed arrays over Dovy's own buffer (no copy, read-only,
/// copy-on-write on the Dovy side), operators, reductions, linear algebra,
/// tensors both ways, and NumPy's errors as results.
#[test]
fn numpy_is_typed_and_shares_dovy_buffers() {
    if !python() {
        return;
    }
    let has_numpy = Command::new(interpreter()).args(["-c", "import numpy"]).status().is_ok_and(|s| s.success());
    if !has_numpy {
        eprintln!("skipped: no NumPy");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "typed.dovy",
        r#"import python.numpy
import tensor.{Tensor, matrix}

fun main() {
    // Dovy's buffer, lent to NumPy: no copy, read-only.
    var values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
    let a = numpy.array(values, [2, 3])
    print("${a.shape} ${a.dtype} owns its data: ${a.ownsData}, writable: ${a.writable}")
    values[0] = 100.0                          // Dovy copies first: NumPy still sees 1
    print("${a.at([0, 0])} ${values[0]}")

    // Typed operators and reductions, checked by the compiler.
    let w = numpy.randn([3, 2], seed = 7)
    let y = (a @ w).tanh() * 2.0 + 1.0
    print("${y.shape} ${y.sum(axis = 1).shape} ${y.argmax().item()}")

    // Tensors cross both ways.
    let t: Tensor<f64> = matrix([[2.0, 1.0], [1.0, 3.0]])
    let x = numpy.solve(numpy.fromTensor(t), numpy.array([3.0, 5.0])).ok() ?? numpy.zeros([2])
    let back: Tensor<f64> = numpy.toTensor(x)
    let d = numpy.det(numpy.fromTensor(t)).ok() ?? 0.0
    print("${(numpy.fromTensor(back) * 10.0 + 0.5).astype("int64").toInts()} det near 5: ${d > 4.999 and d < 5.001}")
    let (u, s, vt) = numpy.svd(numpy.fromTensor(t)).ok() ?? (x, x, x)
    print("${u.shape} ${s.shape} ${vt.shape}")
    print(numpy.einsum("ij,ij->", [a, a]).item())
    print(numpy.inv(numpy.zeros([2, 2])).ok() == null)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "[2, 3] float64 owns its data: false, writable: false\n1 100\n[2, 2] [2] 0\n[8, 14] det near 5: true\n[2, 2] [2] [2, 2]\n91\ntrue\n"
    );
    // A NumPy error fails the program with NumPy's message.
    let bad = run(
        dir.path(),
        "bad.dovy",
        "import python.numpy\n\nfun main() {\n    print((numpy.ones([2, 3]) + numpy.ones([4])).shape)\n}\n",
    );
    assert!(!bad.status.success());
    assert!(
        text(&bad.stderr).contains("numpy.add: ValueError: operands could not be broadcast"),
        "{}",
        text(&bad.stderr)
    );
}

#[test]
fn buffers_are_lent_without_copies_and_read_back() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        "buffers.dovy",
        r#"import python
import py "binascii"

fun main() {
    var values: List<f64> = [1.5, 2.5, 4.0]
    let m = python.view(values).orFail("view").toDyn()
    print(m.format)
    print(m.readonly)
    print(m.tolist())
    // A change in Dovy copies first: the view keeps what it saw.
    values[0] = 100.0
    print(m.tolist())
    print(values)
    let ints: List<Int> = [1, -2, 3000000000]
    print(python.view(ints).orFail("view").toDyn().tolist())
    let small: List<u8> = [1, 2, 255]
    print(python.view(small).orFail("view").toDyn().tolist())
    print(binascii.crc32(python.viewBytes("hello".bytes()).orFail("view").toDyn()))
    let empty: List<f64> = []
    print(python.view(empty).orFail("view").toDyn().tolist())
    let names = ["a"]
    print(python.view(names).ok() == null)
    let a = python.eval("__import__('array').array('d', [0.25, 0.5])").orFail("array")
    print(a.toFloats())
    let q = python.eval("__import__('array').array('h', [-3, 7])").orFail("array")
    print(q.toInts())
    print(q.toBytes())
    print(a.toInts().ok() == null)
    let three = binascii.unhexlify("616263") as Bytes
    print(three.count)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "d\ntrue\n[1.5, 2.5, 4.0]\n[1.5, 2.5, 4.0]\n[100, 2.5, 4]\n[1, -2, 3000000000]\n[1, 2, 255]\n907060870\n[]\ntrue\nOk([0.25, 0.5])\nOk([-3, 7])\nOk(Bytes(fdff0700))\ntrue\n3\n"
    );
}

#[test]
fn python_runs_on_a_dedicated_thread_and_leaves_the_carriers_free() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("dedicated.dovy");
    std::fs::write(
        &file,
        r#"import py "time" as pytime
import py "threading"
import python
import time.{Instant}

fun main() {
    // One carrier: a Python call that held it would stop the ticks.
    let start = Instant.now()
    let slow = async { pytime.sleep(0.6) }
    var ticks = 0
    while ticks < 5 {
        sleep(10ms)
        ticks += 1
    }
    print(start.elapsed() < 400ms)
    await slow
    // The main thread's own fiber works where it is; others move.
    let here = threading.get_ident() as Int
    let there = await async { threading.get_ident() as Int }
    print(here != there)
    print(python.freeThreaded())
}
"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run", "dedicated.dovy"])
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .env("DOVY_CHECK_LEAKS", "1")
        .env("DOVY_THREADS", "1")
        .output()
        .expect("dovy runs");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let free = Command::new(std::env::var("DOVY_PYTHON").unwrap_or_else(|_| "python3".into()))
        .args(["-c", "import sys; print(str(not getattr(sys, '_is_gil_enabled', lambda: True)()).lower())"])
        .output()
        .unwrap();
    assert_eq!(text(&out.stdout), format!("true\ntrue\n{}", text(&free.stdout)));
}

/// Two wheels of one module, `fast`: one for this machine's platform and
/// one for another target's, each saying which it is.
const MAKE_PLATFORM_WHEELS: &str = r#"import zipfile, os, hashlib, base64, sys, sysconfig
root, other = sys.argv[1], sys.argv[2]
os.makedirs(root, exist_ok=True)
host = sysconfig.get_platform().replace("-", "_").replace(".", "_")
for tag in (host, other):
    files = {
        "fast/__init__.py": f"def place():\n    return '{tag}'\n",
        "fast-1.0.dist-info/METADATA": "Metadata-Version: 2.1\nName: fast\nVersion: 1.0\n",
        "fast-1.0.dist-info/WHEEL": f"Wheel-Version: 1.0\nGenerator: test\nRoot-Is-Purelib: false\nTag: py3-none-{tag}\n",
    }
    rec = []
    with zipfile.ZipFile(os.path.join(root, f"fast-1.0-py3-none-{tag}.whl"), "w") as z:
        for n, t in files.items():
            z.writestr(n, t)
            h = base64.urlsafe_b64encode(hashlib.sha256(t.encode()).digest()).rstrip(b"=").decode()
            rec.append(f"{n},sha256={h},{len(t)}")
        rec.append("fast-1.0.dist-info/RECORD,,")
        z.writestr("fast-1.0.dist-info/RECORD", "\n".join(rec) + "\n")
"#;

#[test]
fn each_target_gets_its_own_wheel_in_the_lock_file() {
    if !python() {
        return;
    }
    let (target, tag) = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        ("macos-arm64", "macosx_11_0_arm64")
    } else {
        ("linux-x64", "manylinux_2_17_x86_64")
    };
    let tmp = tempfile::tempdir().unwrap();
    let wheels = tmp.path().join("wheels");
    let python = std::env::var("DOVY_PYTHON").unwrap_or_else(|_| "python3".into());
    let made =
        Command::new(&python).arg("-I").arg("-c").arg(MAKE_PLATFORM_WHEELS).arg(&wheels).arg(tag).status().unwrap();
    assert!(made.success());
    let project = tmp.path().join("app");
    std::fs::create_dir_all(project.join("src")).unwrap();
    let index = file_url(&wheels);
    std::fs::write(
        project.join("dovy.toml"),
        format!(
            "[package]\nname = \"app\"\n\n[python-dependencies]\nfast = {{ version = \"1.0\", index = \"{index}\" }}\n"
        ),
    )
    .unwrap();
    std::fs::write(project.join("src/main.dovy"), "import py \"fast\"\n\nfun main() {\n    print(fast.place())\n}\n")
        .unwrap();
    let dovy = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).current_dir(&project).env("NO_COLOR", "1").output().unwrap()
    };
    let out = dovy(&["run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!text(&out.stdout).contains(tag), "{}", text(&out.stdout));
    let lock = std::fs::read_to_string(project.join("dovy.lock")).unwrap();
    assert!(lock.contains("artifacts = [") && !lock.contains(tag), "{lock}");
    // Another target (a build for it, or `dovy fetch --target`) adds that
    // target's wheel next to this machine's, and unpacks it for that
    // target.
    let out = dovy(&["fetch", "--target", target]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let lock = std::fs::read_to_string(project.join("dovy.lock")).unwrap();
    let line = format!("{{ target = \"{target}\", file = \"fast-1.0-py3-none-{tag}.whl\", sha256 = ");
    assert!(lock.contains(&line), "{lock}");
    assert_eq!(lock.matches("{ target = ").count(), 2, "{lock}");
    let version =
        Command::new(&python).args(["-c", "import sys; print('%d.%d' % sys.version_info[:2])"]).output().unwrap();
    let site = project.join("target/python").join(format!("{}-{target}", text(&version.stdout).trim())).join("site");
    let module = std::fs::read_to_string(site.join("fast/__init__.py")).unwrap();
    assert!(module.contains(tag), "{module}");
    // Locked, the wheel is checked against its hash and unpacked again.
    std::fs::remove_dir_all(&site).unwrap();
    let out = dovy(&["fetch", "--target", target]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(site.join("fast/__init__.py").is_file());
    assert_eq!(std::fs::read_to_string(project.join("dovy.lock")).unwrap(), lock);
    // The machine's own environment still installs from the lock file.
    std::fs::remove_dir_all(project.join("target/python")).unwrap();
    let out = dovy(&["run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!text(&out.stdout).contains(tag), "{}", text(&out.stdout));
}

/// Wheels of `fast` for three platforms, the Windows one needing `helper`
/// there only, in a directory pip reads as an index.
const MAKE_MARKER_WHEELS: &str = r#"import zipfile, os, hashlib, base64, sys
root = sys.argv[1]
os.makedirs(root, exist_ok=True)
def wheel(name, tag, meta=""):
    files = {
        f"{name}/__init__.py": f"TAG = {tag!r}\n",
        f"{name}-1.0.dist-info/METADATA": f"Metadata-Version: 2.1\nName: {name}\nVersion: 1.0\n{meta}",
        f"{name}-1.0.dist-info/WHEEL": f"Wheel-Version: 1.0\nGenerator: test\nRoot-Is-Purelib: false\nTag: {tag}\n",
    }
    rec = []
    with zipfile.ZipFile(os.path.join(root, f"{name}-1.0-{tag}.whl"), "w") as z:
        for n, t in files.items():
            z.writestr(n, t)
            h = base64.urlsafe_b64encode(hashlib.sha256(t.encode()).digest()).rstrip(b"=").decode()
            rec.append(f"{n},sha256={h},{len(t)}")
        rec.append(f"{name}-1.0.dist-info/RECORD,,")
        z.writestr(f"{name}-1.0.dist-info/RECORD", "\n".join(rec) + "\n")
needs = "Requires-Dist: helper; sys_platform == 'win32'\n"
v = "cp%d%d" % sys.version_info[:2]
import sysconfig
host = sysconfig.get_platform().replace("-", "_").replace(".", "_")
if host.startswith("linux_"):
    host = "manylinux_2_17_" + host[len("linux_"):]
for tag in [host, "win_amd64", "macosx_11_0_arm64"]:
    wheel("fast", f"{v}-{v}-{tag}", needs)
wheel("helper", "py3-none-any")
"#;

#[test]
fn each_target_locks_its_own_wheel() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let wheels = tmp.path().join("wheels");
    let python = std::env::var("DOVY_PYTHON").unwrap_or_else(|_| "python3".into());
    let made = Command::new(&python).arg("-I").arg("-c").arg(MAKE_MARKER_WHEELS).arg(&wheels).status().unwrap();
    assert!(made.success());
    let project = tmp.path().join("app");
    std::fs::create_dir_all(project.join("src")).unwrap();
    let index = file_url(&wheels);
    std::fs::write(
        project.join("dovy.toml"),
        format!(
            "[package]\nname = \"app\"\n\n[python-dependencies]\nfast = {{ version = \"1.0\", index = \"{index}\" }}\n"
        ),
    )
    .unwrap();
    std::fs::write(project.join("src/main.dovy"), "import py \"fast\"\n\nfun main() {\n    print(fast.TAG)\n}\n")
        .unwrap();
    let dovy = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).current_dir(&project).env("NO_COLOR", "1").output().unwrap()
    };
    let out = dovy(&["run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let lock = std::fs::read_to_string(project.join("dovy.lock")).unwrap();
    assert!(lock.contains("artifacts = [\n    { target = "), "{lock}");
    if !cfg!(windows) {
        assert!(!lock.contains("helper"), "helper is for Windows only: {lock}");
    }
    // Other targets add their wheels, with the dependencies their markers
    // ask for, and install them in a directory of their own.
    let out = dovy(&["fetch", "--target", "windows-x64", "--target", "macos-arm64"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let lock = std::fs::read_to_string(project.join("dovy.lock")).unwrap();
    assert!(lock.contains("{ target = \"windows-x64\", file = \"fast-1.0-"), "{lock}");
    assert!(lock.contains("win_amd64.whl\", sha256 = \""), "{lock}");
    assert!(lock.contains("{ target = \"macos-arm64\", file = \"fast-1.0-"), "{lock}");
    assert!(lock.contains("{ target = \"windows-x64\", file = \"helper-1.0-py3-none-any.whl\""), "{lock}");
    // On x64 Windows, windows-x64 is the host, whose packages are in the
    // environment `run` uses, `<version>/Lib/site-packages`.
    let site = std::fs::read_dir(project.join("target/python"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find_map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if cfg!(all(windows, target_arch = "x86_64")) {
                (!name.contains('-')).then(|| p.join("Lib/site-packages"))
            } else {
                name.ends_with("-windows-x64").then(|| p.join("site"))
            }
        })
        .unwrap();
    let init = std::fs::read_to_string(site.join("fast/__init__.py")).unwrap();
    assert!(init.contains("win_amd64"), "{init}");
    assert!(site.join("helper/__init__.py").is_file());
    // Locked targets install offline from the lock file, unchanged.
    std::fs::remove_dir_all(project.join("target")).unwrap();
    let out = dovy(&["--offline", "fetch", "--target", "windows-x64"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = dovy(&["--offline", "run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(std::fs::read_to_string(project.join("dovy.lock")).unwrap(), lock);
    // A target with no wheel is named before anything is compiled.
    let out = dovy(&["fetch", "--target", "linux-x64-musl"]);
    assert!(!out.status.success());
    let err = text(&out.stderr);
    assert!(err.contains("linux-x64-musl") && err.contains("no wheel") && err.contains("targets = [...]"), "{err}");
    // `targets` restricts a package to some targets.
    std::fs::write(
        project.join("dovy.toml"),
        format!(
            "[package]\nname = \"app\"\n\n[python-dependencies]\nfast = {{ version = \"1.0\", index = \"{index}\", targets = [\"linux-x64\", \"linux-arm64\", \"macos-arm64\", \"macos-x64\", \"windows-x64\", \"windows-arm64\"] }}\n"
        ),
    )
    .unwrap();
    let out = dovy(&["fetch", "--target", "linux-x64-musl"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
}

#[test]
fn a_python_module_exports_functions_and_values() {
    // A module needs only a Python to import it, and on Windows the MSVC
    // tools, not `python3-config`.
    if !(if cfg!(windows) { module_python() } else { python() }) {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("fasttext");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("dovy.toml"), "[package]\nname = \"fasttext\"\n\n[lib]\ntype = \"python\"\n").unwrap();
    std::fs::write(
        project.join("src/lib.dovy"),
        r#"@Export
pub fun tokenize(text: String): List<String> = text.split(" ")

@Export
pub fun add(a: Int, b: Int): Int = a + b

@Export
pub value Span(start: Int, end: Int)

@Export
pub fun widen(s: Span, by: Int): Span = Span(s.start - by, s.end + by)

@Export("first")
pub fun firstOf(items: List<Int>): Int = items[0]

@Export
pub fun halve(x: f64): Result<f64> {
    if x < 0.0 {
        return Err(Invalid("negative"))
    }
    return Ok(x / 2.0)
}

value Invalid(pub message: String) : Error

fun isEven(n: Int): Bool = n % 2 == 0

@Export
pub fun half(n: Int): Int
    requires n > 0
    requires isEven(n)
{
    return n / 2
}

@Export
pub fun greet(name: String, greeting: String = "Hello", times: Int = 1, end: String? = "!"): String {
    var s = ""
    for i in 0..<times {
        s = s + "$greeting, $name${end ?? ""} "
    }
    return s.trim()
}
"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("build")
        .current_dir(&project)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let python = interpreter();
    let script = r#"
import threading
import fasttext as f
print(f.tokenize("a b c"))
print(f.add(2, b=3))
s = f.Span(1, 4)
print(f.widen(s, 2), f.widen(s, 2) == f.Span(-1, 6), hash(s) == hash(f.Span(1, 4)))
print(f.first([7, 8]), f.halve(3), f.half(4))
print(f.greet("Ada"), "|", f.greet("Ada", "Hi"), "|", f.greet("Ada", times=2), "|", f.greet(name="Bo", end=None), "|", f.greet("Cy", "Yo", 1, "?"))
for call in [lambda: f.halve(-1.0), lambda: f.half(0), lambda: f.half(3), lambda: f.add("x", 1), lambda: f.add(1), lambda: f.first([]), lambda: f.add(1, 2, 3), lambda: f.greet()]:
    try:
        call()
    except Exception as e:
        print(type(e).__name__, str(e).splitlines()[0])
try:
    s.start = 2
except AttributeError:
    print("immutable")
totals = []
def work(i):
    totals.append(sum(f.add(i, j) for j in range(100)))
threads = [threading.Thread(target=work, args=(i,)) for i in range(4)]
for t in threads:
    t.start()
for t in threads:
    t.join()
print(sorted(totals))
"#;
    let run =
        Command::new(&python).args(["-c", script]).env("PYTHONPATH", project.join("target/dev")).output().unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert_eq!(
        text(&run.stdout),
        "['a', 'b', 'c']\n5\nSpan(start=-1, end=6) True True\n7 1.5 2\nHello, Ada! | Hi, Ada! | Hello, Ada! Hello, Ada! | Hello, Bo | Yo, Cy?\nRuntimeError negative\nRuntimeError `half` requires `n > 0`: n is 0\nRuntimeError `half` requires `isEven(n)`\n\
         TypeError add(): the argument `a` must be Int\nTypeError add() is missing the argument `b`\n\
         RuntimeError index out of range\nTypeError add() takes 2 arguments (3 given)\nTypeError greet() is missing the argument `name`\nimmutable\n\
         [4950, 5050, 5150, 5250]\n"
    );
}

/// A relocatable interpreter's archive, as python-build-standalone names
/// them, made of links into the installed Python: `python/bin/python3`,
/// its shared library, standard library and headers.
const MAKE_INTERPRETER: &str = r#"import io, os, sys, sysconfig, tarfile
out = sys.argv[1]
os.makedirs(out, exist_ok=True)
v = "%d.%d" % sys.version_info[:2]
libdir = sysconfig.get_config_var("LIBDIR")
real = os.path.realpath(os.path.join(libdir, sysconfig.get_config_var("LDLIBRARY")))
links = {
    "python/bin/python3": os.path.realpath(sys.executable),
    f"python/lib/libpython{v}.so": real,
    f"python/lib/{os.path.basename(real)}": real,
    f"python/lib/python{v}": sysconfig.get_paths()["stdlib"],
    f"python/include/python{v}": sysconfig.get_paths()["include"],
}
for patch in [1, 7]:
    name = f"cpython-{v}.{patch}+20990101-x86_64-unknown-linux-gnu-install_only.tar.gz"
    with tarfile.open(os.path.join(out, name), "w:gz") as t:
        for path, target in links.items():
            info = tarfile.TarInfo(path)
            info.type = tarfile.SYMTYPE
            info.linkname = target
            t.addfile(info)
print(v)
"#;

#[test]
fn a_pinned_interpreter_is_downloaded_locked_and_shipped() {
    if !python() || !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("interpreters");
    let python = std::env::var("DOVY_PYTHON").unwrap_or_else(|_| "python3".into());
    let made = Command::new(&python).arg("-I").arg("-c").arg(MAKE_INTERPRETER).arg(&source).output().unwrap();
    assert!(made.status.success(), "{}", text(&made.stderr));
    let version = text(&made.stdout).trim().to_string();
    let project = tmp.path().join("app");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(
        project.join("dovy.toml"),
        format!("[package]\nname = \"app\"\n\n[python]\nversion = \"{version}\"\n"),
    )
    .unwrap();
    std::fs::write(project.join("src/main.dovy"), "import py \"sys\"\n\nfun main() {\n    print(sys.prefix)\n}\n")
        .unwrap();
    let home = tmp.path().join("dovy-home");
    let dovy = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(args)
            .current_dir(&project)
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", &home)
            .env("DOVY_PYTHON_SOURCE", format!("file://{}", source.display()))
            .env_remove("PYTHONHOME")
            .output()
            .unwrap()
    };
    // The newest patch of the version is downloaded, locked with its hash,
    // and found by the program at start-up.
    let out = dovy(&["run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let prefix = text(&out.stdout);
    assert!(prefix.contains("dovy-home") && prefix.contains(&format!("cpython-{version}.7+")), "{prefix}");
    let lock = std::fs::read_to_string(project.join("dovy.lock")).unwrap();
    assert!(
        lock.contains("kind     = \"interpreter\"") && lock.contains(&format!("version  = \"{version}.7\"")),
        "{lock}"
    );
    assert!(lock.contains("{ target = \"linux-x64\", file = \"cpython-"), "{lock}");
    // A release build ships it next to the executable.
    let out = dovy(&["build", "--release"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(project.join("target/release/lib/cpython/lib").is_dir());
    let run = Command::new(project.join("target/release/app")).env_remove("PYTHONHOME").output().unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert!(text(&run.stdout).trim().ends_with("target/release/lib/cpython"), "{}", text(&run.stdout));
    // The lock file keeps the patch, offline too, and a changed archive is
    // refused.
    std::fs::remove_dir_all(&home).unwrap();
    let archive = source.join(format!("cpython-{version}.7+20990101-x86_64-unknown-linux-gnu-install_only.tar.gz"));
    let keep = std::fs::read(&archive).unwrap();
    std::fs::write(&archive, b"changed").unwrap();
    let out = dovy(&["run"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("checksum"), "{}", text(&out.stderr));
    std::fs::write(&archive, keep).unwrap();
    let out = dovy(&["run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = dovy(&["--offline", "run"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(std::fs::read_to_string(project.join("dovy.lock")).unwrap(), lock);
}

/// Whether every one of these Python modules can be imported.
fn has_modules(modules: &[&str]) -> bool {
    let code = format!("import {}", modules.join(", "));
    let ok = Command::new(interpreter()).args(["-c", &code]).status().is_ok_and(|s| s.success());
    if !ok {
        eprintln!("skipped: no {}", modules.join(" or "));
    }
    ok
}

/// `python.pandas`: frames built from typed columns, filters with `&`, group-by, new columns, sorting, queries, CSV both ways.
#[test]
fn pandas_frames_are_typed() {
    if !python() || !has_modules(&["pandas"]) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "pd.dovy",
        r#"import python.pandas

fun main() {
    let df = pandas.columns().add("city", ["Paris", "Lyon", "Paris", "Nice"]).add("temp", [12.5, 9.0, 14.0, 18.5]).add("sold", [3, 5, 2, 7]).frame()
    print("${df.shape} ${df.columns} ${df.dtypes["temp"]}")
    let warm = df.filter(df.col("temp").gt(10.0) & df.col("city").ne("Nice"))
    print(warm.rows)
    let g = df.groupBy(["city"]).agg(["temp": "mean", "sold": "sum"])
    print(g.show())
    let d = df.withColumn("revenue", df.col("sold") * 2.5 + 1.0)
    print(d.col("revenue").toFloats())
    print(d.col("revenue").sum())
    print(df.sortBy(["temp"], ascending = false).col("city").toStrings())
    print(df.select(["temp", "sold"]).toNumpy().shape)
    print(df.query("sold > 2").rows)
    _ = df.writeCsv("x.csv")
    let back = pandas.readCsv("x.csv").ok() ?? pandas.frame([:])
    print(back.rows)
    print(pandas.readCsv("/nope.csv").ok() == null)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "[4, 3] [city, temp, sold] float64\n2\n city  temp  sold\n Lyon  9.00     5\n Nice 18.50     7\nParis 13.25     5\n[8.5, 13.5, 6, 18.5]\n46.5\n[Nice, Paris, Paris, Lyon]\n[4, 2]\n3\n4\ntrue\n"
    );
}

/// `python.polars`: typed expressions with Dovy's operators, group-by, lazy queries, series over Polars' memory.
#[test]
fn polars_expressions_and_lazy_queries_are_typed() {
    if !python() || !has_modules(&["polars", "pandas"]) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "pl.dovy",
        r#"import python.polars
import python.polars.{col, lit}

fun main() {
    let df = polars.columns().add("city", ["Paris", "Lyon", "Paris", "Nice"]).add("price", [10.0, 8.0, 12.0, 20.0]).add("qty", [3, 5, 2, 7]).frame()
    print("${df.shape} ${df.columns} ${df.schema["qty"]}")
    let r = df.withColumns([(col("price") * col("qty")).alias("revenue")])
        .filter(col("qty").gt(2) & col("city").ne("Nice"))
    print(r.col("revenue").toFloats())
    let g = df.groupBy(["city"]).agg([col("price").mean().alias("avg"), col("qty").sum().alias("n")])
    print(g.records())
    let q = df.lazy().filter(col("price").ge(10.0)).select([col("city"), polars.ifElse(col("qty").gt(4), lit("big"), lit("small")).alias("size")]).collect().ok()
    if q != null { print(q.col("size").toStrings()) }
    let s = polars.series([1.0, 2.0, 3.0], name = "x")
    print("${s.values.writable} ${s.sum()} ${(s * 2.0).toFloats()}")
    print(df.toPandas().rows)
    print(polars.readCsv("/nope.csv").ok() == null)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "[4, 3] [city, price, qty] Int64\n[30, 40]\n[[city: Paris, avg: 11, n: 5], [city: Lyon, avg: 8, n: 5], [city: Nice, avg: 20, n: 7]]\n[small, small, big]\nfalse 6 [2, 4, 6]\n4\ntrue\n"
    );
}

/// `python.matplotlib`: a grid of axes, lines, scatter, bars, saved and rendered as SVG and PNG.
#[test]
fn matplotlib_figures_are_drawn_and_saved() {
    if !python() || !has_modules(&["matplotlib"]) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "mp.dovy",
        r#"import python.matplotlib

fun main() {
    let fig = matplotlib.grid(1, 2, width = 8.0, height = 3.0)
    let xs = [0.0, 1.0, 2.0, 3.0]
    fig.axes[0].line(xs, [0.0, 1.0, 4.0, 9.0], label = "x²").scatter(xs, [1.0, 2.0, 3.0, 4.0], label = "x + 1").legend().title("Lines").grid()
    fig.axes[1].bar(["a", "b", "c"], [3, 5, 2]).ylabel("count")
    fig.title("Demo").tight()
    print(fig.save("demo.png").ok() != null)
    print("${fig.axes[0].artists} ${fig.axes[1].artists}")
    let svg = fig.svg()
    print(svg.contains("<svg"))
    print(fig.png().count > 1000)
    fig.close()
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "true\n2 3\ntrue\ntrue\n");
}

/// `python.scipy`: Dovy closures as objectives, models and integrands; statistics, sparse matrices and signals.
#[test]
fn scipy_calls_dovy_closures_and_types_its_results() {
    if !python() || !has_modules(&["scipy"]) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "sp.dovy",
        r#"import python.scipy
import python.numpy

fun main() {
    let target = [3.0, -1.0]
    let m = scipy.minimize({ x -> (x[0] - target[0]) * (x[0] - target[0]) + (x[1] - target[1]) * (x[1] - target[1]) }, [0.0, 0.0]).ok()
    if m != null { print("${m.x[0] > 2.999 and m.x[0] < 3.001} ${m.x[1] > -1.001 and m.x[1] < -0.999} ${m.success}") }
    print(scipy.minimizeScalar({ x -> (x - 2.0) * (x - 2.0) }, 0.0, 5.0).ok()?.x)
    print(scipy.root({ x -> x * x - 2.0 }, 0.0, 2.0).ok())
    let p = scipy.curveFit({ x, p -> p[0] * x + p[1] }, [0.0, 1.0, 2.0, 3.0], [1.0, 3.0, 5.0, 7.0], [1.0, 0.0]).ok() ?? []
    print(p[0] > 1.999 and p[0] < 2.001 and p[1] > 0.999 and p[1] < 1.001)
    print(scipy.integrate({ x -> x * x }, 0.0, 3.0).ok())
    let lp = scipy.linprog([-1.0, -2.0], [[1.0, 1.0], [1.0, -1.0]], [4.0, 2.0]).ok()
    print(lp?.x)
    let s = scipy.describe([1.0, 2.0, 3.0, 4.0])
    print("${s.count} ${s.mean} ${s.min} ${s.max}")
    let t = scipy.ttest([1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0])
    print(t.pValue < 0.01)
    let n = scipy.distribution("norm", loc = 0.0, scale = 1.0)
    print("${n.cdf(0.0)} ${n.sample(3, seed = 1).shape}")
    let a = scipy.sparse([0, 1, 2], [0, 1, 2], [2.0, 4.0, 8.0], [3, 3])
    print("${a.nnz} ${(a @ scipy.speye(3)).nnz} ${scipy.spsolve(a, numpy.array([2.0, 4.0, 8.0])).ok()?.toFloats()} ${a.indptr.toInts()}")
    let sig = numpy.array([0.0, 1.0, 0.0, 3.0, 0.0, 2.0, 0.0])
    print(scipy.findPeaks(sig))
    let f = scipy.butter(2, [0.2])
    print(scipy.filtfilt(f, numpy.linspace(0.0, 1.0, 20)).shape)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "true true true\n[2]\n1.4142135623731364\ntrue\n(9.000000000000002, 0.00000000000009992007221626411)\n[0, 4]\n4 2.5 1 4\ntrue\n0.5 [3]\n3 3 [1, 1, 1] [0, 1, 2, 3]\n[1, 3, 5]\n[20]\n"
    );
}

/// `python.sklearn`: typed estimators, transformers, pipelines, splits, cross-validation, metrics and fit errors.
#[test]
fn sklearn_estimators_are_typed() {
    if !python() || !has_modules(&["sklearn"]) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "sk.dovy",
        r#"import python.numpy
import python.sklearn

fun main() {
    // Two blobs: class 1 when x0 + x1 > 1.
    var xs: List<f64> = []
    var ys: List<f64> = []
    for i in 0..<200 {
        let a = f64(i % 20) / 20.0
        let b = f64((i * 7) % 20) / 20.0
        xs.add(a)
        xs.add(b)
        ys.add(if a + b > 1.0 { 1.0 } else { 0.0 })
    }
    let x = numpy.array(xs, [200, 2])
    let y = numpy.array(ys)
    let (xTrain, xTest, yTrain, yTest) = sklearn.trainTestSplit(x, y, testSize = 0.25, seed = 0).orFail("split")
    let lr = sklearn.classifierPipeline([sklearn.standardScaler()], sklearn.logisticRegression(alpha = 0.01, maxIter = 1000)).fit(xTrain, yTrain).orFail("fit")
    print("logistic ${lr.score(xTest, yTest) > 0.9} ${lr.predictProba(xTest).shape} ${lr.classes.toFloats()}")
    let tree = sklearn.decisionTreeClassifier(maxDepth = 4, seed = 0).fit(xTrain, yTrain).orFail("fit")
    print("tree ${sklearn.accuracy(yTest, tree.predict(xTest)) > 0.85} ${tree.importances.shape}")
    let rf = sklearn.randomForestRegressor(trees = 20, seed = 0).fit(x, y).orFail("fit")
    print("forest ${rf.score(x, y) > 0.8}")
    let lin = sklearn.linearRegression().fit(x, y).orFail("fit")
    print("linear ${lin.coefficients.shape} ${sklearn.r2(y, lin.predict(x)) > 0.5}")
    let km = sklearn.kMeans(clusters = 2, starts = 3, seed = 0).fit(x).orFail("fit")
    print("kmeans ${km.centers.shape} ${km.labels.shape}")
    let scaled = sklearn.minMaxScaler().fitTransform(x).orFail("scale")
    print("minmax ${scaled.min().item()} ${scaled.max().item() > 0.999}")
    print("pca ${sklearn.pca(1).fitTransform(x).orFail("pca").shape}")
    print("onehot ${sklearn.oneHotEncoder().fitTransform(numpy.array([0.0, 1.0, 2.0, 1.0], [4, 1])).orFail("oh").shape}")
    let folds = sklearn.crossValScore(sklearn.kNeighborsClassifier(neighbors = 3), x, y, folds = 4).orFail("cv")
    print("cv ${folds.count} ${folds.all { it > 0.8 }}")
    // One class only: scikit-learn's error comes back as a Result.
    print(sklearn.logisticRegression().fit(x, numpy.zeros([200])).ok() == null)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "logistic true [50, 2] [0, 1]\ntree true [2]\nforest true\nlinear [2] true\nkmeans [2, 2] [200]\nminmax 0 true\npca [200, 1]\nonehot [4, 3]\ncv 4 true\ntrue\n"
    );
}

/// `python.xgboost` and `python.lightgbm`: typed parameters, training, saving, loading and predictions.
#[test]
fn gradient_boosting_trains_and_predicts() {
    if !python() || !has_modules(&["xgboost", "lightgbm"]) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "gb.dovy",
        r#"import python.numpy
import python.xgboost
import python.lightgbm

fun main() {
    // y = 3 x0 - 2 x1, on a grid.
    var xs: List<f64> = []
    var ys: List<f64> = []
    for i in 0..<200 {
        let a = f64(i % 20) / 20.0
        let b = f64(i / 20) / 10.0
        xs.add(a)
        xs.add(b)
        ys.add(3.0 * a - 2.0 * b)
    }
    let x = numpy.array(xs, [200, 2])
    let y = numpy.array(ys)
    let m = xgboost.train(xgboost.Params(maxDepth = 4, eta = 0.3, seed = 1), xgboost.matrix(x, y), 50).ok()
    if m != null {
        let p = m.predict(xgboost.matrix(x))
        let err = ((p - y) * (p - y)).mean().item()
        print("xgb ${m.rounds} ${p.shape} ${err < 0.01} ${m.importance().count}")
        print(m.save("m.json").ok() != null)
        print(xgboost.load("m.json").ok()?.rounds)
    }
    print(xgboost.train(xgboost.Params(objective = "nope"), xgboost.matrix(x, y), 5).ok() == null)
    let l = lightgbm.train(lightgbm.Params(numLeaves = 8, minDataInLeaf = 5), lightgbm.dataset(x, y), 100).ok()
    if l != null {
        let p = l.predict(x)
        print("lgb ${l.rounds} ${((p - y) * (p - y)).mean().item() < 0.01} ${l.importance()}")
    }
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "xgb 50 [200] true 2\ntrue\n50\ntrue\nlgb 100 true [Column_0: 399, Column_1: 301]\n");
}

/// `python.onnx`: Dovy `ml` layers exported to ONNX, run by ONNX Runtime with the same outputs, and imported back.
#[test]
fn ml_layers_round_trip_through_onnx() {
    if !python() || !has_modules(&["onnx", "onnxruntime"]) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "ox.dovy",
        r#"import python.numpy
import python.onnx
import ml
import ml.{Layer, Linear, ReLU, Tanh, Sequential}
import tensor.{Tensor, tensor}

fun main() {
    let layers: List<any Layer> = [Linear(3, 4, seed = 1), ReLU(), Linear(4, 2, seed = 2), Tanh()]
    let x: Tensor<f32> = tensor([f32(0.5), f32(-1), f32(2), f32(1), f32(0), f32(-0.5)], [2, 3])
    let want = Sequential(layers).forward(x)
    let r = onnx.export(layers, 3)
    match r {
        Err(e) -> print(e.report())
        Ok(m) -> {}
    }
    let model = r.ok() ?? fail("export")
    print("${model.ops} ${model.opset} ${model.check().ok() != null}")
    print(model.save("net.onnx").ok() != null)
    let s = onnx.session("net.onnx").ok() ?? fail("session")
    print("${s.inputs[0].name} ${s.inputs[0].shape} ${s.outputs[0].name}")
    let got: Tensor<f32> = numpy.toTensor(s.run1(numpy.fromTensor(x)).ok() ?? fail("run"))
    print(got.shape)
    var diff = f32(0)
    for i in 0..<4 {
        let d = got.toList()[i] - want.toList()[i]
        diff = diff + d * d
    }
    print(diff < f32(0.000001))
    let back = onnx.importLayers("net.onnx").ok() ?? []
    print(back.count)
    print(Sequential(back).forward(x).toList() == want.toList())
    print(onnx.session("/nope.onnx").ok() == null)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "[Gemm, Relu, Gemm, Tanh] 20 true\ntrue\nx [-1, 3] y\n[2, 2]\ntrue\n4\ntrue\ntrue\n");
}

/// `python.huggingface`: a BPE tokenizer trained, saved, loaded and used with typed encodings.
#[test]
fn tokenizers_are_trained_saved_and_typed() {
    if !python() || !has_modules(&["tokenizers"]) {
        return;
    }
    let old = Command::new(interpreter())
        .args(["-c", "import sys, tokenizers; sys.exit(not tokenizers.__version__.startswith('0.'))"])
        .status()
        .unwrap();
    if !old.success() {
        eprintln!("skipped: tokenizers 1.0 or newer, which `python.huggingface` refuses");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "hf.dovy",
        r#"import python.huggingface

fun main() {
    let texts = ["the cat sat on the mat", "the dog sat on the log", "a cat and a dog"]
    let tok = huggingface.trainBpe(texts, vocabSize = 60).ok() ?? fail("train")
    let e = tok.encode("the cat sat")
    print("${e.tokens} ${e.ids.count} ${e.attentionMask} ${e.offsets}")
    print(tok.decode(e.ids))
    print(tok.save("tok.json").ok() != null)
    let again = huggingface.tokenizerFile("tok.json").ok() ?? fail("load")
    print(again.encode("the cat sat").ids == e.ids)
    let batch = again.encodeBatch(["the cat", "a dog sat on the mat"], pad = true)
    print("${batch[0].ids.count == batch[1].ids.count} ${tok.vocabSize <= 60}")
    print(huggingface.tokenizerFile("/nope.json").ok() == null)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "\n\n\n[the, cat, sat] 3 [1, 1, 1] [(0, 3), (4, 7), (8, 11)]\nthe cat sat\ntrue\ntrue\ntrue true\ntrue\n"
    );
}

/// `python.huggingface` names the versions of `tokenizers` it can use when
/// another is installed. The module is a stand-in that has a version alone.
#[test]
fn another_version_of_tokenizers_is_refused_by_name() {
    if !python() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("tokenizers.py"), "__version__ = \"1.0.1\"\n").unwrap();
    let out = run(
        dir.path(),
        "hf.dovy",
        r#"import python
import python.huggingface

fun main() {
    _ = python.exec("import sys; sys.path.insert(0, '.')")
    print(huggingface.ready().err()?.message)
    print(huggingface.trainBpe(["a cat"], vocabSize = 60).err()?.message == huggingface.ready().err()?.message)
    print(huggingface.tokenizerFile("tok.json").isOk())
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "ImportError: python.huggingface needs tokenizers 0.19 to 0.23, and 1.0.1 is installed: 1.0 has no training and no offsets; write tokenizers = \">=0.19,<1\" in [python-dependencies]\ntrue\nfalse\n"
    );
}

/// `python.opencv`: drawing, files, thresholds, contours, crops, resizing, encoding and a video written and read back.
#[test]
fn opencv_images_and_video_are_typed() {
    if !python() || !has_modules(&["cv2"]) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        "cv.dovy",
        r#"import python.opencv
import python.opencv.{Rect, rgb}

fun main() {
    let img = opencv.blank(120, 80)
    img.rectangle(Rect(20, 10, 40, 30), rgb(255, 255, 255), thickness = -1).circle(90, 50, 15, rgb(0, 255, 0), thickness = -1)
    print("${img.width}x${img.height}x${img.channels} ${img.dtype}")
    print(img.write("shapes.png").ok() != null)
    let back = opencv.read("shapes.png").ok() ?? fail("read")
    let shapes = back.threshold(10.0).contours()
    print(shapes.count)
    let boxes = shapes.map { back.boundingRect(it) }
    print(boxes.count)
    print(back.crop(Rect(20, 10, 40, 30)).mean())
    print("${back.resize(60, 40).width} ${back.rotate(90).width} ${back.gray().channels} ${back.canny(50.0, 150.0).channels}")
    let png = back.encode(".png")
    print((opencv.decode(png).ok() ?? fail("decode")).width)
    print(opencv.read("/nope.png").ok() == null)
    print(back.faces().ok()?.count)
    let w = opencv.videoWriter("v.mp4", 10.0, 120, 80).ok() ?? fail("writer")
    for i in 0..<5 {
        w.write(back.copy().circle(10 + i * 20, 40, 5, rgb(255, 0, 0), thickness = -1))
    }
    w.close()
    let v = opencv.video("v.mp4").ok() ?? fail("video")
    print("${v.frameCount} ${v.width} ${v.fps}")
    var n = 0
    v.each { f -> n += 1 }
    v.close()
    print(n)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "120x80x3 uint8\ntrue\n2\n2\n[255.00000000000003, 255.00000000000003, 255.00000000000003]\n60 80 1 1\n120\ntrue\nnull\n5 120 10\n5\n"
    );
}

/// `dovy jupyter cell`: a notebook's cells compiled together, declarations
/// and values kept, only the new cell's output shown, its last expression
/// displayed, and a failing cell not kept.
#[test]
fn jupyter_cells_keep_their_state() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("nb");
    let cell = |code: &str| {
        use std::io::Write;
        let mut child = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["jupyter", "cell", "--state"])
            .arg(&state)
            .env("NO_COLOR", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(code.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    };
    let a = cell("let x = 20\nfun twice(n: Int): Int = n * 2\nprint(\"hello\")\n");
    assert!(a.status.success(), "{}", text(&a.stderr));
    assert_eq!(text(&a.stdout), "hello\n");
    let b = cell("let x = twice(x) + 2\nx\n");
    assert!(b.status.success(), "{}", text(&b.stderr));
    assert_eq!(text(&b.stdout), "42\n");
    let bad = cell("let y = missing\n");
    assert!(!bad.status.success());
    assert!(text(&bad.stderr).contains("cannot find `missing`"), "{}", text(&bad.stderr));
    // A declaration made again replaces the earlier one, in the cells run
    // again too: x is now 20 * 3 + 2.
    let c = cell("fun twice(n: Int): Int = n * 3\n\"${twice(x)}\"\n");
    assert!(c.status.success(), "{}", text(&c.stderr));
    assert_eq!(text(&c.stdout), "186\n");
}

/// The live session: the kernel's cells run in one process, so a later
/// cell does not run the earlier ones again (`jupyter_session.py`).
#[test]
#[cfg(any(target_os = "macos", all(target_os = "linux", target_env = "gnu")))]
fn jupyter_cells_run_once_in_one_process() {
    drive_the_kernel(&[]);
}

/// Where cells do not load into a process, the earlier ones run again.
#[test]
fn the_jupyter_kernel_falls_back_to_running_the_cells_again() {
    drive_the_kernel(&["fallback"]);
}

/// The cells of the notebook tutorial, run in order, show what it says.
#[test]
fn the_notebook_tutorial_runs_as_shown() {
    if !cfg!(any(target_os = "macos", all(target_os = "linux", target_env = "gnu"))) {
        return;
    }
    let page = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tutorials/17-notebooks.md");
    drive_the_kernel(&[page.to_str().unwrap()]);
}

fn drive_the_kernel(args: &[&str]) {
    let dir = tempfile::tempdir().unwrap();
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new(interpreter())
        .arg(here.join("tests/jupyter_session.py"))
        .arg(here.join("src/jupyter_kernel.py"))
        .arg(dir.path())
        .args(args)
        .env("DOVY_EXE", env!("CARGO_BIN_EXE_dovy"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
}

/// The kernel `dovy jupyter install` writes, driven by a Jupyter client:
/// cells run, keep their values, show their last expression, and the
/// editor's completion and inspection come from `dovy lsp` over the
/// notebook's cells and the cell being written.
#[test]
fn a_jupyter_client_runs_completes_and_inspects() {
    if !has_modules(&["jupyter_client", "ipykernel"]) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let prefix = dir.path().join("prefix");
    let installed = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["jupyter", "install", "--prefix"])
        .arg(&prefix)
        .output()
        .unwrap();
    assert!(installed.status.success(), "{}", text(&installed.stderr));
    let client = r#"
import sys
from jupyter_client.manager import start_new_kernel

km, kc = start_new_kernel(kernel_name="dovy", startup_timeout=120)
try:
    def run(code):
        out = []
        def hook(msg):
            c = msg["content"]
            if msg["msg_type"] == "stream":
                out.append(c["text"])
            elif msg["msg_type"] in ("display_data", "execute_result"):
                out.append(c["data"].get("text/plain", ""))
        reply = kc.execute_interactive(code, output_hook=hook, timeout=600)
        return reply["content"]["status"], "".join(out)

    print(run("let xs = [3, 1, 2]\nfun twice(n: Int): Int = n * 2\nprint(xs.count)"))
    print(run("twice(xs[0])"))
    code = "let n = xs.cou"
    reply = kc.complete(code, len(code), reply=True, timeout=120)["content"]
    print("count" in reply["matches"], reply["cursor_start"], reply["cursor_end"])
    code = "let m = twi"
    reply = kc.complete(code, len(code), reply=True, timeout=120)["content"]
    print("twice" in reply["matches"])
    code = "twice(xs[1])"
    reply = kc.inspect(code, 2, reply=True, timeout=120)["content"]
    print(reply["found"], "Int" in reply["data"].get("text/plain", ""))
    code = "xs.sorted()"
    reply = kc.inspect(code, 0, reply=True, timeout=120)["content"]
    print(reply["found"], "List<Int>" in reply["data"].get("text/plain", ""))
finally:
    kc.stop_channels()
    km.shutdown_kernel(now=True)
"#;
    let out = Command::new(interpreter())
        .args(["-c", client])
        .env("JUPYTER_PATH", prefix.join("share/jupyter"))
        .env("DOVY_EXE", env!("CARGO_BIN_EXE_dovy"))
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "('ok', '3\\n')\n('ok', '6\\n')\nTrue 11 14\nTrue\nTrue True\nTrue True\n",
        "{}",
        text(&out.stderr)
    );
}

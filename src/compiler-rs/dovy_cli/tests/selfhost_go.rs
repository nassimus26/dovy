// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Go interop (chapter 15.11), in both compilers: `import go` of Go's
//! standard library and of a local module of `[go-dependencies]` (structs,
//! methods, fields, maps, lists, bytes, errors, panics, nil dereferences,
//! goroutines, constants, package variables, many fibers calling Go at
//! once; Dovy functions as Go funcs, Go channels as Dovy channels, and
//! `[]byte` parameters Go writes into), `dovy add --go` and `dovy remove --go`, and a C library with
//! `[lib] go` called from a Go program. `dovy` (src/compiler-rs/dovy_cli/src/
//! gobridge.rs) and `dovyc` (src/compiler/src/driver/gobridge.dovy) must
//! print the same and write the same files. Skipped where the Go
//! toolchain is not installed.

#![cfg(unix)]

mod paths;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn have_go() -> bool {
    Command::new("go").arg("version").output().is_ok_and(|o| o.status.success())
}

/// `src/compiler/` built with this compiler, once per run.
fn dovyc(dir: &Path) -> PathBuf {
    static BUILDING: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let mut built = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    if built.is_none() {
        let keep = std::env::temp_dir().join(format!("dovyc-go-{}", std::process::id()));
        std::fs::create_dir_all(&keep).unwrap();
        let exe = keep.join("dovyc");
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .env("DOVY_VERIFY_MIR", "0")
            .current_dir(root())
            .arg("build")
            .arg(root().join("src/compiler"))
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("runs dovy");
        assert!(out.status.success(), "the compiler written in Dovy does not build:\n{}", stderr(&out));
        *built = Some(exe);
    }
    let exe = dir.join("dovyc");
    std::fs::copy(built.as_ref().unwrap(), &exe).unwrap();
    exe
}

/// The runtime library `dovy build` writes beside its objects, for
/// `dovyc` to link with: the directory that holds it.
fn runtime_dir(dir: &Path) -> PathBuf {
    let project = dir.join("runtime");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    let out =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").arg("hello.dovy").current_dir(&project).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    project.join(".dovy-build")
}

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// `dovy ARGS` or `dovyc ARGS` in `dir`.
fn compiler(side: &str, dovyc: &Path, runtime: &Path, dir: &Path, args: &[&str]) -> Output {
    let mut c = if side == "rust" { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(dovyc) };
    c.args(args).current_dir(dir).env("NO_COLOR", "1");
    if side == "dovy" && args.first() == Some(&"build") {
        c.arg("--std")
            .arg(root().join("src/std"))
            .arg("--prelude")
            .arg(root().join("src/compiler-rs/dovy_hir/src"))
            .arg("--runtime")
            .arg(runtime);
    }
    c.output().expect("the compiler runs")
}

const MATHX_GO: &str = r#"// Package mathx is a test package for Dovy's Go bridge.
package mathx

import (
	"errors"
	"sort"
	"strings"
	"sync"
)

// Point is a point in the plane.
type Point struct {
	X, Y int
	Name string
}

// Dist2 is the squared distance to q.
func (p Point) Dist2(q Point) int { dx, dy := p.X-q.X, p.Y-q.Y; return dx*dx + dy*dy }

// Move moves the point.
func (p *Point) Move(dx, dy int) { p.X += dx; p.Y += dy }

// NewPoint makes a point.
func NewPoint(x, y int) *Point { return &Point{X: x, Y: y} }

// ErrEmpty is returned for an empty input.
var ErrEmpty = errors.New("empty input")

// Sum adds numbers; it fails on an empty list.
func Sum(xs []float64) (float64, error) {
	if len(xs) == 0 {
		return 0, ErrEmpty
	}
	s := 0.0
	for _, x := range xs {
		s += x
	}
	return s, nil
}

// Explode panics.
func Explode(msg string) int { panic("boom: " + msg) }

// NilDeref dereferences nil.
func NilDeref() int { var p *Point; return p.X }

// WordCount counts words.
func WordCount(s string) map[string]int {
	m := map[string]int{}
	for _, w := range strings.Fields(s) {
		m[w]++
	}
	return m
}

// Keys gives the keys, sorted.
func Keys(m map[string]int) []string {
	var out []string
	for k := range m {
		out = append(out, k)
	}
	sort.Strings(out)
	return out
}

// Squares squares each number in a goroutine of its own.
func Squares(xs []int) []int {
	out := make([]int, len(xs))
	var wg sync.WaitGroup
	for i, x := range xs {
		wg.Add(1)
		go func() { defer wg.Done(); out[i] = x * x }()
	}
	wg.Wait()
	return out
}

// Reverse reverses bytes.
func Reverse(b []byte) []byte {
	out := make([]byte, len(b))
	for i := range b {
		out[len(b)-1-i] = b[i]
	}
	return out
}

// Center of points.
func Center(ps []*Point) Point {
	var c Point
	for _, p := range ps {
		c.X += p.X
		c.Y += p.Y
	}
	if len(ps) > 0 {
		c.X /= len(ps)
		c.Y /= len(ps)
	}
	c.Name = "center"
	return c
}

// Weekday is a day.
type Weekday int

const (
	Sunday Weekday = iota
	Monday
)

// String names it.
func (d Weekday) String() string { return [...]string{"Sun", "Mon"}[d] }

// Pi, roughly.
const Pi = 3.14159

// Greeting has characters Dovy strings escape.
const Greeting = "hi $there\n"
"#;

const MAIN_DOVY: &str = r#"import go "example.com/mathx"
import go "strings"
import go "strconv"
import go "errors"
import golang

fun main() {
    print(strings.ToUpper("héllo go"))
    print(strings.Split("a,b,c", ","))
    let (before, after, found) = strings.Cut("key=value", "=")
    print("$before $after $found")
    match strconv.Atoi("x42") {
        Ok(n) -> print(n)
        Err(e) -> print("${e.message} (${e.type})")
    }
    let b = strings.Builder.zero()
    _ = b.WriteString("one ")
    _ = b.WriteString("two")
    print("${b.String()} ${b.Len()}")

    let p = mathx.NewPoint(1, 2) ?? fail("nil")
    p.Move(2, 3)
    print("${p.X()} ${p.Y()} $p")
    let q = mathx.Point.zero()
    q.setName("origin")
    print("${p.Dist2(q)} ${q.Name()}")
    print(mathx.Sum([1.5, 2.5]).orFail("sum"))
    match mathx.Sum([]) {
        Ok(s) -> print(s)
        Err(e) -> {
            let same = errors.Is(e.value, mathx.ErrEmpty())
            print("${e.message} ${e.type} $same")
        }
    }
    let wc = mathx.WordCount("a b a c b a")
    print("${wc["a"]} ${mathx.Keys(wc)}")
    print(mathx.Squares([1, 2, 3, 4]))
    let raw = Bytes.of([u8(1), u8(2), u8(3)])
    print(mathx.Reverse(raw))
    print(mathx.Center([p, mathx.NewPoint(5, 5)]))
    print(mathx.Weekday_String(mathx.Monday))
    print("${mathx.Pi} ${mathx.Greeting.trimEnd()}")
    print(golang.string("boxed").asString())
    match catchFailure({ mathx.Explode("caught") }) {
        Ok(v) -> print(v)
        Err(e) -> print(e.message.lines()[0])
    }
    match catchFailure({ mathx.NilDeref() }) {
        Ok(v) -> print(v)
        Err(e) -> print(e.message.lines()[0])
    }
    var tasks: List<Task<f64>> = []
    for i in 0..<100 {
        tasks.add(async { mathx.Sum([f64(i), 1.0]).orFail("sum") })
    }
    var total = 0.0
    for t in tasks {
        total += await t
    }
    print(total)
}
"#;

const EXPECTED: &str = "HÉLLO GO
[a, b, c]
key value true
strconv.Atoi: parsing \"x42\": invalid syntax (*strconv.NumError)
one two 7
3 5 {3 5 }
34 origin
4
empty input *errors.errorString true
3 [a, b, c]
[1, 4, 9, 16]
Bytes(030201)
{4 5 center}
Mon
3.14159 hi $there
boxed
Go panic: boom: caught
Go panic: runtime error: invalid memory address or nil pointer dereference
5050
";

/// Both compilers build the same program over Go's standard library and a
/// local module, and it prints the same; the bindings they generate are
/// the same text.
#[test]
fn both_compilers_call_go() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut bindings = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[go-dependencies]\n\"example.com/mathx\" = { path = \"go/mathx\" }\n",
                ),
                ("go/mathx/go.mod", "module example.com/mathx\n\ngo 1.22\n"),
                ("go/mathx/mathx.go", MATHX_GO),
                ("src/main.dovy", MAIN_DOVY),
            ],
        );
        let exe = base.join(format!("app-{side}"));
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        let ran = Command::new(&exe).output().unwrap();
        assert!(ran.status.success(), "{side}: {}", stderr(&ran));
        assert_eq!(stdout(&ran), EXPECTED, "{side}");
        let generated = app.join("target/dev/go/__go_example_com_mathx.dovy");
        bindings
            .push(std::fs::read_to_string(&generated).unwrap_or_else(|_| panic!("{side}: no {}", generated.display())));
        // A second build runs no Go command: the stamp holds.
        let stamp = std::fs::metadata(app.join("target/dev/go/libdovygo.a")).unwrap().modified().unwrap();
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        assert_eq!(
            std::fs::metadata(app.join("target/dev/go/libdovygo.a")).unwrap().modified().unwrap(),
            stamp,
            "{side}: rebuilt"
        );
    }
    assert_eq!(bindings[0], bindings[1], "the bindings of dovy, then dovyc");
    // What is bound and how.
    let b = &bindings[0];
    for want in [
        "pub fun Sum(xs: List<f64>): Result<f64, golang.GoError> = unsafe {",
        "pub fun NewPoint(x: Int, y: Int): Point? = unsafe {",
        "pub shared class Point(handle: golang.GoHandle) : GoValue(handle) {",
        "    pub fun Dist2(q: Point): Int = unsafe {",
        "    pub fun setName(value: String): Unit = unsafe {",
        "    pub static fun zero(): Point = unsafe {",
        "pub type Weekday = Int",
        "pub const Pi: f64 = 3.14159",
        "pub const Greeting: String = \"hi \\$there\\n\"",
        "pub fun ErrEmpty(): golang.GoValue? = unsafe {",
        "/// Sum adds numbers; it fails on an empty list.",
    ] {
        assert!(b.contains(want), "the bindings lack `{want}`:\n{b}");
    }
}

const CB_GO: &str = r#"// Package cb tests callbacks, channels and byte buffers.
package cb

import (
	"errors"
	"fmt"
	"strings"
	"sync"
)

// Gather calls a variadic f.
func Gather(f func(prefix string, nums ...int) string) string { return f("n", 1, 2, 3) }

// Tally counts words through f, which returns a map.
func Tally(words []string, f func(ws []string) map[string]int) int {
	m := f(words)
	return m["a"]*10 + len(m)
}

// Pick joins the list f returns.
func Pick(f func(n int) []string) string { return strings.Join(f(3), "+") }

// Adds returns a variadic func.
func Adds() func(xs ...int) int {
	return func(xs ...int) int {
		t := 0
		for _, x := range xs {
			t += x
		}
		return t
	}
}

// Corners adds the X of the points f returns.
func Corners(f func() []*Point) int {
	t := 0
	for _, p := range f() {
		t += p.X
	}
	return t
}

// Apply calls f on each number.
func Apply(xs []int, f func(int) int) []int {
	out := make([]int, len(xs))
	for i, x := range xs {
		out[i] = f(x)
	}
	return out
}

// Visitor is called for each name.
type Visitor func(name string, depth int) error

// Walk visits names until the visitor fails.
func Walk(names []string, v Visitor) (int, error) {
	for i, n := range names {
		if err := v(n, i); err != nil {
			return i, fmt.Errorf("walk stopped at %s: %w", n, err)
		}
	}
	return len(names), nil
}

// ErrStop stops a walk.
var ErrStop = errors.New("stop")

// Parallel calls f from n goroutines and sums.
func Parallel(n int, f func(int) int) int {
	var wg sync.WaitGroup
	var mu sync.Mutex
	total := 0
	for i := 0; i < n; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			v := f(i)
			mu.Lock()
			total += v
			mu.Unlock()
		}()
	}
	wg.Wait()
	return total
}

// Count sends 1..n and closes.
func Count(n int) <-chan int {
	ch := make(chan int)
	go func() {
		for i := 1; i <= n; i++ {
			ch <- i
		}
		close(ch)
	}()
	return ch
}

// Produce sends words on out.
func Produce(words []string, out chan<- string) {
	go func() {
		for _, w := range words {
			out <- w
		}
		close(out)
	}()
}

// Sum receives until closed.
func Sum(in <-chan int) int {
	t := 0
	for v := range in {
		t += v
	}
	return t
}

// Fill writes b's index into each byte.
func Fill(b []byte) int {
	for i := range b {
		b[i] = byte(i + 1)
	}
	return len(b)
}

// Pair gives two results.
func Pair(f func(string) (string, int)) string {
	s, n := f("go")
	return fmt.Sprintf("%s/%d", s, n)
}

// Ticks closes after n empty values.
func Ticks(n int) <-chan struct{} {
	ch := make(chan struct{}, n)
	for i := 0; i < n; i++ {
		ch <- struct{}{}
	}
	close(ch)
	return ch
}

// Panicky calls f and passes its panic on.
func Panicky(f func() int) int { return f() + 1 }

// Optional calls f, or negates x when f is nil.
func Optional(x int, f func(int) int) int {
	if f == nil {
		return -x
	}
	return f(x)
}

// Adder returns a func adding n.
func Adder(n int) func(int) int {
	return func(x int) int { return x + n }
}

// Checker returns a func that fails on negative numbers.
func Checker() func(int) (string, error) {
	return func(x int) (string, error) {
		if x < 0 {
			return "", errors.New("negative")
		}
		return fmt.Sprint(x), nil
	}
}

// Nothing returns a nil func.
func Nothing() func() int { return nil }

// Point is a pair of numbers.
type Point struct{ X, Y int }

// Points sends n points on the channel it returns, then closes it.
func Points(n int) chan *Point {
	ch := make(chan *Point)
	go func() {
		for i := 1; i <= n; i++ {
			ch <- &Point{i, i * i}
		}
		close(ch)
	}()
	return ch
}

// Total receives points until the channel is closed.
func Total(in chan *Point) int {
	t := 0
	for p := range in {
		t += p.X + p.Y
	}
	return t
}

// Squares sends the squares of 1..n on out.
func Squares(n int, out chan int) {
	for i := 1; i <= n; i++ {
		out <- i * i
	}
	close(out)
}

// Checksum adds b's bytes: it never writes b.
func Checksum(b []byte) int {
	return sum(b[1:]) + int(b[0])
}

func sum(b []byte) int {
	s := 0
	for _, x := range b {
		s += int(x)
	}
	return s
}
"#;

const CB_MAIN: &str = r#"import go "example.com/cb"
import go "strings"
import go "bytes"
import go "errors"
import golang

fun main() {
    let k = 10
    print(cb.Apply([1, 2, 3], { it * k }))
    print(strings.Map({ c -> if c == 'a' { 'A' } else { c } }, "banana"))
    print(strings.FieldsFunc("a1b2c3", { c -> c >= '0' and c <= '9' }))
    match cb.Walk(["x", "y", "z"], { name, depth -> if name == "y" { Err(golang.error("no y")) } else { Ok(()) } }) {
        Ok(n) -> print(n)
        Err(e) -> print(e.message)
    }
    match cb.Walk(["x", "y"], { name, depth -> Err(e2()) }) {
        Ok(n) -> print(n)
        Err(e) -> print("${e.message} ${errors.Is(e.value, cb.ErrStop())}")
    }
    print(cb.Parallel(100, { it * 2 }))
    var total = 0
    for v in cb.Count(5) {
        total += v
    }
    print(total)
    let words = Channel<String>(capacity = 2)
    cb.Produce(["a", "b", "c"], words)
    var got: List<String> = []
    for w in words {
        got.add(w)
    }
    print(got)
    let nums = Channel<Int>(capacity = 4)
    let producer = async {
        for i in 1..10 {
            nums.send(i)
        }
        nums.close()
    }
    print(cb.Sum(nums))
    await producer
    var buf = Bytes.zeros(4)
    print(cb.Fill(&buf))
    print(buf)
    let r = bytes.NewReader(buf)
    var dst = Bytes.zeros(3)
    print(r?.Read(&dst))
    print(dst)
    print(cb.Pair({ s -> (s.upper(), 7) }))
    var n = 0
    for _ in cb.Ticks(3) {
        n += 1
    }
    print(n)
    match catchFailure({ cb.Panicky({ fail("from Dovy") }) }) {
        Ok(v) -> print(v)
        Err(e) -> print(e.message.lines()[0])
    }
    print(golang.liveCallbacks() > 0)
    print(cb.Optional(4, null))
    print(cb.Optional(4) { it * 3 })
    let add5 = cb.Adder(5)
    print(add5(1))
    print(cb.Apply([1, 2], add5))
    let later = async { add5(10) }
    print(await later)
    let check = cb.Checker()
    print(check(3))
    match check(-1) {
        Ok(s) -> print(s)
        Err(e) -> print(e.message)
    }
    let none = cb.Nothing()
    print(catchFailure({ none() }).isErr())
    var xs: List<Int> = []
    for p in cb.Points(3) {
        xs.add(p.X() * 10 + p.Y())
    }
    print(xs)
    let pts = Channel<cb.Point>(capacity = 3)
    let feeder = async {
        for p in cb.Points(3) {
            pts.send(p)
        }
        pts.close()
    }
    print(cb.Total(pts))
    await feeder
    let squares = Channel<Int>(capacity = 8)
    cb.Squares(4, squares)
    var sq: List<Int> = []
    for v in squares {
        sq.add(v)
    }
    print(sq)
    let data = Bytes.zeros(3)
    print(cb.Checksum(data) + bytes.Count(data, Bytes.zeros(1)))
    print(cb.Gather { prefix, nums -> "$prefix${nums.count}$nums" })
    print(cb.Tally(["a", "b", "a"]) { ws ->
        var m: Map<String, Int> = [:]
        for w in ws {
            m[w] = (m[w] ?? 0) + 1
        }
        m
    })
    print(cb.Pick { n -> (0..<n).toList().map { "x$it" } })
    let adds = cb.Adds()
    print(adds([1, 2, 3]))
    let corner = cb.Point.zero()
    corner.setX(4)
    print(cb.Corners { [corner, corner] })
}

fun e2(): golang.GoError = golang.GoError("stop", "", cb.ErrStop())
"#;

const CB_EXPECTED: &str = "[10, 20, 30]
bAnAnA
[a, b, c]
walk stopped at y: no y
walk stopped at x: stop true
9900
15
[a, b, c]
55
4
Bytes(01020304)
Ok(3)
Bytes(010203)
GO/7
3
Go panic: Dovy failure: from Dovy
true
-4
12
6
[6, 7]
15
Ok(3)
negative
true
[11, 24, 39]
20
[1, 4, 9, 16]
3
n3[1, 2, 3]
22
x0+x1+x2
6
8
";

/// Dovy functions passed as Go funcs (called back on the same thread and
/// from goroutines, with errors, tuples and failures), Go channels as
/// Dovy channels both ways, and `[]byte` parameters Go writes into, the
/// same from both compilers.
#[test]
fn both_compilers_pass_closures_channels_and_buffers() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut bindings = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[go]\nconcurrent = [\"example.com/cb.Point\", \"example.com/cb.Adder\"]\n\n[go-dependencies]\n\"example.com/cb\" = { path = \"go/cb\" }\n",
                ),
                ("go/cb/go.mod", "module example.com/cb\n\ngo 1.22\n"),
                ("go/cb/cb.go", CB_GO),
                ("src/main.dovy", CB_MAIN),
            ],
        );
        let exe = base.join(format!("app-{side}"));
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        let ran = Command::new(&exe).output().unwrap();
        assert!(ran.status.success(), "{side}: {}", stderr(&ran));
        assert_eq!(stdout(&ran), CB_EXPECTED, "{side}");
        let generated = app.join("target/dev/go/__go_example_com_cb.dovy");
        bindings
            .push(std::fs::read_to_string(&generated).unwrap_or_else(|_| panic!("{side}: no {}", generated.display())));
    }
    assert_eq!(bindings[0], bindings[1], "the bindings of dovy, then dovyc");
    let b = &bindings[0];
    for want in [
        "pub fun Apply(xs: List<Int>, f: (shared (Int) -> Int)?): List<Int> = unsafe {",
        "pub fun Adder(n: Int): shared (Int) -> Int = unsafe {",
        "pub fun Checker(): (Int) -> Result<String, golang.GoError> = unsafe {",
        "pub fun Walk(names: List<String>, v: (shared (String, Int) -> Result<Unit, golang.GoError>)?): Result<Int, golang.GoError> = unsafe {",
        "pub fun Pair(f: (shared (String) -> (String, Int))?): String = unsafe {",
        "pub fun Count(n: Int): Channel<Int> = unsafe {",
        "pub fun Produce(words: List<String>, out: Channel<String>): Unit = unsafe {",
        "pub fun Sum(in_: Channel<Int>): Int = unsafe {",
        "pub fun Ticks(n: Int): Channel<Unit> = unsafe {",
        "pub fun Fill(b: inout Bytes): Int = unsafe {",
        "pub fun Checksum(b: Bytes): Int = unsafe {",
        "pub fun Gather(f: (shared (String, List<Int>) -> String)?): String = unsafe {",
        "pub fun Tally(words: List<String>, f: (shared (List<String>) -> Map<String, Int>)?): Int = unsafe {",
        "pub fun Adds(): (List<Int>) -> Int = unsafe {",
        "pub fun Points(n: Int): Channel<Point> = unsafe {",
        "pub fun Total(in_: Channel<Point>): Int = unsafe {",
        "pub fun Squares(n: Int, out: Channel<Int>): Unit = unsafe {",
        "pub shared class Point(handle: golang.GoHandle) : SharedGoValue(handle) {",
    ] {
        assert!(b.contains(want), "the bindings lack `{want}`:\n{b}");
    }
}

/// Each way a Go value, or a Go func, would reach a second fiber.
const CONFINED_MAIN: &str = r#"import go "example.com/cb"
import golang

value Held(p: cb.Point, n: Int)

shared class Keeper(p: cb.Point)

lazy let origin: cb.Point = cb.Point.zero()

fun main() {
    let p = cb.Point.zero()
    print(await async { p.X() })
    let list = [p]
    print(await async { list.count })
    let held = Held(p, 1)
    print(await async { held.n })
    let points = Channel<cb.Point>(capacity = 1)
    print(await async { points.tryReceive()?.X() })
    let base: golang.GoValue = p
    print(await async { base.show() })
    let some: any Closeable = p
    await async { some.close() }
    let check = cb.Checker()
    print(await async { check(1).isOk() })
    let err = golang.error("no")
    print(await async { err.text })
    print(cb.Apply([1], { it + p.X() }))
    print(cb.Point(golang.GoHandle(1)))
    print(p.handle)
    print(golang.showOf(1))
}
"#;

/// Generic code that hands what it is given to other fibers.
const CONFINED_GENERIC_MAIN: &str = r#"import go "example.com/cb"

fun later<T>(x: T, f: shared (T) -> Int): Int = await async { f(x) }

fun main() {
    let p = cb.Point.zero()
    print(later(p, { it.X() }))
    print([p].parMap { it.X() })
}
"#;

/// A type named in `[go] concurrent`, and a task that gives its Go value to
/// the fiber awaiting it.
const DECLARED_MAIN: &str = r#"import go "example.com/cb"

shared class Keeper(pub p: cb.Point)

fun main() {
    let p = cb.Point.zero()
    p.setX(4)
    let keeper = Keeper(p)
    print(await async { keeper.p.X() })
    print([p, p].parMap { it.X() })
}
"#;

const MOVED_MAIN: &str = r#"import go "example.com/cb"

fun main() {
    let p = await async {
        let q = cb.Point.zero()
        q.setX(5)
        q
    }
    print(p.X())
}
"#;

/// A Go value stays on the fiber that has it, unless `[go] concurrent`
/// names its type (15.11).
#[test]
fn both_compilers_keep_a_go_value_on_its_fiber() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let manifest = |concurrent: &str| {
        format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[go]\nconcurrent = [{concurrent}]\n\n[go-dependencies]\n\"example.com/cb\" = {{ path = \"go/cb\" }}\n"
        )
    };
    let mut said = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(&app, &[("go/cb/go.mod", "module example.com/cb\n\ngo 1.22\n"), ("go/cb/cb.go", CB_GO)]);
        let exe = base.join(format!("app-{side}"));
        let build = |concurrent: &str, main: &str| {
            write_tree(&app, &[("dovy.toml", &manifest(concurrent)), ("src/main.dovy", main)]);
            compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()])
        };
        let run = |o: Output| {
            assert!(o.status.success(), "{side}: {}", stderr(&o));
            stdout(&Command::new(&exe).output().unwrap())
        };
        let refused = build("", CONFINED_MAIN);
        assert!(!refused.status.success(), "{side}");
        let mut all = stderr(&refused);
        let refused = build("", CONFINED_GENERIC_MAIN);
        assert!(!refused.status.success(), "{side}");
        all += &stderr(&refused);
        assert_eq!(run(build("", MOVED_MAIN)), "5\n", "{side}");
        // The manifest alone changes: the bindings follow it.
        assert!(!build("", DECLARED_MAIN).status.success(), "{side}");
        assert_eq!(run(build("\"example.com/cb.Point\"", DECLARED_MAIN)), "4\n[4, 4]\n", "{side}");
        for (entry, why) in [
            ("example.com/cb.Pont", "\"example.com/cb\" has no exported Pont"),
            ("example.com/other.T", "of a package imported with `import go`"),
            ("example.com/cb.Sum", "it returns no func"),
        ] {
            let o = build(&format!("\"{entry}\""), MOVED_MAIN);
            assert!(!o.status.success(), "{side}: {entry}");
            assert!(stderr(&o).contains(why), "{side}: {entry}: {}", stderr(&o));
            all += &stderr(&o);
        }
        said.push(all);
    }
    assert_eq!(said[0], said[1], "the errors of dovy, then dovyc");
    let shared = "can use only what is safe to share between fibers, and";
    for want in [
        "a field of the `shared class` `Keeper` must be safe to share, and `Point` is not".to_string(),
        "`origin` is read from any fiber, so its type must be safe to share, and `Point` is not".to_string(),
        format!("{shared} `p` is a `Point`"),
        format!("{shared} `list` is a `List<Point>`"),
        format!("{shared} `held` is a `Held`"),
        format!("{shared} `points` is a `Channel<Point>`"),
        format!("{shared} `base` is a `GoValue`"),
        format!("{shared} `some` is a `any Closeable`"),
        format!("{shared} `check` is a `(Int) -> Result<String, GoError>`"),
        format!("{shared} `err` is a `GoError`"),
        "`later` hands its `T` to other fibers".to_string(),
        "`List.parMap` hands its `T` to other fibers".to_string(),
        "`GoHandle` is `pub(read)`".to_string(),
        "`handle` is protected in `GoValue`".to_string(),
        "`showOf` is `unsafe`".to_string(),
        "name the type in `[go] concurrent` of dovy.toml".to_string(),
    ] {
        assert!(said[0].contains(&want), "no `{want}` in:\n{}", said[0]);
    }
}

const GN_GO: &str = r#"// Package gn has generic functions and types.
package gn

// Pair holds a key and a value.
type Pair[K comparable, V any] struct {
	Key K
	Val V
}

// NewPair makes a pair.
func NewPair[K comparable, V any](k K, v V) *Pair[K, V] { return &Pair[K, V]{k, v} }

// Describe names the pair.
func (p *Pair[K, V]) Describe() string { return "pair" }

// Set changes the value.
func (p *Pair[K, V]) Set(v V) { p.Val = v }

// Map applies f to each element.
func Map[T, U any](xs []T, f func(T) U) []U {
	out := make([]U, 0, len(xs))
	for _, x := range xs {
		out = append(out, f(x))
	}
	return out
}

// Sum adds numbers.
func Sum[S ~[]E, E int | float64](xs S) E {
	var t E
	for _, x := range xs {
		t += x
	}
	return t
}
"#;

const GN_MAIN: &str = r#"import go "example.com/gn"
import go "slices"

fun main() {
    let p = gn.NewPair_string_int("a", 1) ?? fail("nil")
    p.Set(5)
    print("${p.Key()} ${p.Val()} ${p.Describe()}")
    print(gn.IntsToStrings([1, 2]) { "<$it>" })
    print(gn.Sum_float64s([1.5, 2.5]))
    print(slices.Max_ints([3, 9, 2]))
    print(slices.IndexOf(["x", "y"], "y"))
    print(gn.Pair_string_int.zero().Val())
}
"#;

/// `[go] instantiate` binds instances of generic Go functions and types,
/// with type arguments inferred through constraints (`S ~[]E`), default
/// names (`Max_ints`) and chosen ones (`as IndexOf`).
#[test]
fn both_compilers_bind_go_generics() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut bindings = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[go]\ninstantiate = [\n    \"example.com/gn.Pair[string, int]\",\n    \"example.com/gn.NewPair[string, int]\",\n    \"example.com/gn.Map[int, string] as IntsToStrings\",\n    \"example.com/gn.Sum[[]float64]\",\n    \"slices.Max[[]int]\",\n    \"slices.Index[[]string] as IndexOf\",\n]\n\n[go-dependencies]\n\"example.com/gn\" = { path = \"go/gn\" }\n",
                ),
                ("go/gn/go.mod", "module example.com/gn\n\ngo 1.22\n"),
                ("go/gn/gn.go", GN_GO),
                ("src/main.dovy", GN_MAIN),
            ],
        );
        let exe = base.join(format!("app-{side}"));
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        let ran = Command::new(&exe).output().unwrap();
        assert!(ran.status.success(), "{side}: {}", stderr(&ran));
        assert_eq!(stdout(&ran), "a 5 pair\n[<1>, <2>]\n4\n9\n1\n0\n", "{side}");
        let generated = app.join("target/dev/go/__go_example_com_gn.dovy");
        bindings
            .push(std::fs::read_to_string(&generated).unwrap_or_else(|_| panic!("{side}: no {}", generated.display())));
    }
    assert_eq!(bindings[0], bindings[1], "the bindings of dovy, then dovyc");
    for want in [
        "pub shared class Pair_string_int(handle: golang.GoHandle) : GoValue(handle) {",
        "    pub fun Set(v: Int): Unit = unsafe {",
        "pub fun NewPair_string_int(k: String, v: Int): Pair_string_int? = unsafe {",
        "pub fun Sum_float64s(xs: List<f64>): f64 = unsafe {",
        "/// `Map[int, string]`, from `[go] instantiate`.",
    ] {
        assert!(bindings[0].contains(want), "the bindings lack `{want}`:\n{}", bindings[0]);
    }
}

/// `--offline` keeps Go off the network (`GOPROXY=off`): a module that is
/// not in Go's module cache fails the build in both compilers.
#[test]
fn both_compilers_build_go_offline() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[go-dependencies]\n\"example.com/nowhere\" = \"v1.2.3\"\n",
                ),
                ("src/main.dovy", "import go \"example.com/nowhere\"\n\nfun main() {\n    print(nowhere.Name())\n}\n"),
            ],
        );
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "--offline"]);
        assert!(!o.status.success(), "{side}");
        assert!(stderr(&o).contains("GOPROXY=off"), "{side}: {}", stderr(&o));
    }
}

/// The checksums of Go modules are `[[foreign]]` entries of kind `go` in
/// `dovy.lock`; an older `dovy-go.sum` is moved there. Both compilers
/// write the same lock file.
#[test]
fn both_compilers_lock_go_checksums() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut locks = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[go-dependencies]\n\"example.com/cb\" = { path = \"go/cb\" }\n",
                ),
                ("go/cb/go.mod", "module example.com/cb\n\ngo 1.22\n"),
                ("go/cb/cb.go", "package cb\n\n// Twice doubles.\nfunc Twice(n int) int { return 2 * n }\n"),
                (
                    "dovy-go.sum",
                    "example.com/other v1.2.0 h1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\nexample.com/other v1.2.0/go.mod h1:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=\nexample.com/other v1.1.0/go.mod h1:CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=\n",
                ),
                ("src/main.dovy", "import go \"example.com/cb\"\n\nfun main() {\n    print(cb.Twice(21))\n}\n"),
            ],
        );
        let exe = base.join(format!("app-{side}"));
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        assert_eq!(stdout(&Command::new(&exe).output().unwrap()), "42\n", "{side}");
        assert!(!app.join("dovy-go.sum").exists(), "{side}: dovy-go.sum is still there");
        locks.push(std::fs::read_to_string(app.join("dovy.lock")).unwrap());
    }
    assert_eq!(locks[0], locks[1], "the lock files of dovy, then dovyc");
    assert!(
        locks[0].contains(
            "[[foreign]]\nkind     = \"go\"\nname     = \"example.com/other\"\nsource   = \"go\"\nversion  = \"v1.1.0\"\ngomod    = \"h1:CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=\"\n\n[[foreign]]\nkind     = \"go\"\nname     = \"example.com/other\"\nsource   = \"go\"\nversion  = \"v1.2.0\"\nsha256   = \"h1:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\"\ngomod    = \"h1:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=\"\n"
        ),
        "{}",
        locks[0]
    );
}

/// `vendor` copies the Go modules into `vendor/go`, and a later build
/// uses them with no module cache and no network. Needs Go's module
/// proxy for the first build; skipped without it.
#[test]
fn both_compilers_vendor_go_modules() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let probe = Command::new("go")
        .args(["mod", "download", "-json", "github.com/google/uuid@v1.6.0"])
        .env("GOFLAGS", "-mod=mod")
        .output();
    if !probe.is_ok_and(|o| o.status.success()) {
        eprintln!("skipped: Go's module proxy cannot be reached");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[go-dependencies]\n\"github.com/google/uuid\" = \"v1.6.0\"\n",
                ),
                (
                    "src/main.dovy",
                    "import go \"github.com/google/uuid\"\n\nfun main() {\n    print(uuid.NewString().byteCount)\n}\n",
                ),
            ],
        );
        let mut vendor = if side == "rust" { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(&dovyc) };
        let o = vendor
            .arg("vendor")
            .current_dir(&app)
            .env("NO_COLOR", "1")
            .env("DOVY_STD", root().join("src/std"))
            .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
            .env("DOVY_RUNTIME_DIR", &runtime)
            .output()
            .unwrap();
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        assert!(stderr(&o).contains("Vendored 1 Go module into vendor/go"), "{side}: {}", stderr(&o));
        assert!(app.join("vendor/go/github.com/google/uuid/uuid.go").is_file(), "{side}");
        let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
        assert!(lock.contains("name     = \"github.com/google/uuid\""), "{side}: {lock}");
        let _ = std::fs::remove_dir_all(app.join("target"));
        let exe = base.join(format!("app-{side}"));
        let mut c = if side == "rust" { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(&dovyc) };
        c.args(["build", ".", "--offline", "--sbom", "-o", exe.to_str().unwrap()])
            .current_dir(&app)
            .env("NO_COLOR", "1")
            .env("GOMODCACHE", base.join(format!("empty-cache-{side}")));
        if side == "dovy" {
            c.arg("--std")
                .arg(root().join("src/std"))
                .arg("--prelude")
                .arg(root().join("src/compiler-rs/dovy_hir/src"))
                .arg("--runtime")
                .arg(&runtime);
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        assert_eq!(stdout(&Command::new(&exe).output().unwrap()), "36\n", "{side}");
        assert!(!base.join(format!("empty-cache-{side}")).join("github.com").exists(), "{side}: Go fetched the module");
        // The bill of materials (18.12) lists it, and not the bridge.
        let bill = std::fs::read_to_string(format!("{}.sbom.json", exe.display())).unwrap();
        assert!(bill.contains("\"pkg:golang/github.com/google/uuid@v1.6.0\""), "{side}: {bill}");
        assert!(!bill.contains("dovybridge"), "{side}: {bill}");
    }
}

/// A package outside Go's standard library must come from a module of
/// `[go-dependencies]`; both compilers say so the same way.
#[test]
fn both_compilers_refuse_a_go_package_of_no_module() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut said = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                ("dovy.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\n"),
                (
                    "src/main.dovy",
                    "import go \"github.com/google/uuid\"\n\nfun main() {\n    print(uuid.NewString())\n}\n",
                ),
            ],
        );
        let o = compiler(side, &dovyc, &runtime, &app, &["build", "."]);
        assert!(!o.status.success(), "{side}");
        said.push(stderr(&o));
    }
    assert_eq!(said[0], said[1]);
    assert!(
        said[0].contains("the Go package \"github.com/google/uuid\" is not in a module of [go-dependencies]; add it with `dovy add --go github.com/google/uuid`"),
        "{}",
        said[0]
    );
}

/// `add --go --path` and `remove --go` edit the manifest the same way in
/// both compilers.
#[test]
fn both_compilers_add_and_remove_a_go_module() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut seen = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                ("dovy.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n# The Go code.\n"),
                ("go/mathx/go.mod", "module example.com/mathx\n\ngo 1.22\n"),
            ],
        );
        let added = compiler(side, &dovyc, &runtime, &app, &["add", "--go", "--path", "go/mathx"]);
        assert!(added.status.success(), "{side}: {}", stderr(&added));
        let with = std::fs::read_to_string(app.join("dovy.toml")).unwrap();
        let again = compiler(side, &dovyc, &runtime, &app, &["add", "--go", "--path", "go/mathx"]);
        let removed = compiler(side, &dovyc, &runtime, &app, &["remove", "--go", "example.com/mathx"]);
        assert!(removed.status.success(), "{side}: {}", stderr(&removed));
        let stdlib = compiler(side, &dovyc, &runtime, &app, &["add", "--go", "net/url"]);
        seen.push((stderr(&added), with, stderr(&again), stderr(&removed), stderr(&stdlib)));
    }
    assert_eq!(seen[0], seen[1], "dovy, then dovyc");
    let (added, with, again, removed, stdlib) = &seen[0];
    assert_eq!(added, "Added go example.com/mathx go/mathx\n  use  import go \"example.com/mathx\"\n");
    assert!(with.contains("[go-dependencies]\n\"example.com/mathx\" = { path = \"go/mathx\" }\n"), "{with}");
    assert!(again.contains("`example.com/mathx` is already a Go dependency"), "{again}");
    assert_eq!(removed, "Removed go example.com/mathx\n");
    assert!(stdlib.contains("\"net/url\" is in Go's standard library, which needs no dependency"), "{stdlib}");
}

/// A C library with `[lib] go` writes a Go package, the same from both
/// compilers, and a Go program calls Dovy through it, from a thousand
/// goroutines, and still recovers its own nil dereference.
#[test]
fn go_calls_a_dovy_library() {
    if !have_go() {
        eprintln!("skipped: the Go toolchain is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut texts = Vec::new();
    for side in ["rust", "dovy"] {
        let lib = base.join(side).join("mathlib");
        write_tree(
            &lib,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"mathlib\"\nversion = \"0.1.0\"\n\n[lib]\ntype = \"c\"\ngo = \"example.com/mathlib\"\n",
                ),
                (
                    "src/lib.dovy",
                    "@Export\nfun add(a: Int, b: Int): Int = a + b\n\n@Export(\"ml_length\")\nfun length(text: c.Str): i32 = unsafe { i32(String.fromC(text).byteCount) }\n\n\
                     @Export\nfun scale(x: f64, y: f32, on: Bool): f64 = if on { x * f64(y) } else { x }\n\n@Export\nfun hello() {\n    print(\"hello from Dovy\")\n}\n",
                ),
            ],
        );
        let o = compiler(side, &dovyc, &runtime, &lib, &["build", "."]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        let pkg = lib.join("target/dev/go/mathlib");
        texts.push((
            std::fs::read_to_string(pkg.join("mathlib.go")).unwrap(),
            std::fs::read_to_string(pkg.join("go.mod")).unwrap(),
        ));
        let app = base.join(side).join("goapp");
        write_tree(
            &app,
            &[
                (
                    "go.mod",
                    &format!(
                        "module goapp\n\ngo 1.22\n\nrequire example.com/mathlib v0.0.0\n\nreplace example.com/mathlib => {}\n",
                        pkg.display()
                    ),
                ),
                (
                    "main.go",
                    "package main\n\nimport (\n\t\"fmt\"\n\t\"sync\"\n\n\t\"example.com/mathlib\"\n)\n\nfunc main() {\n\tfmt.Println(mathlib.Add(2, 40), mathlib.MlLength(\"héllo\"), mathlib.Scale(2, 1.5, true))\n\
                     \tmathlib.Hello()\n\tvar wg sync.WaitGroup\n\tvar mu sync.Mutex\n\ttotal := int64(0)\n\tfor i := 0; i < 1000; i++ {\n\t\twg.Add(1)\n\t\tgo func() {\n\t\t\tdefer wg.Done()\n\t\t\tv := mathlib.Add(int64(i), 1)\n\t\t\tmu.Lock()\n\t\t\ttotal += v\n\t\t\tmu.Unlock()\n\t\t}()\n\t}\n\twg.Wait()\n\tfmt.Println(total)\n\
                     \tdefer func() { fmt.Println(\"recovered:\", recover()) }()\n\tvar p *int\n\tfmt.Println(*p)\n}\n",
                ),
            ],
        );
        let ran = Command::new("go").args(["run", "."]).current_dir(&app).env("GOFLAGS", "-mod=mod").output().unwrap();
        assert!(ran.status.success(), "{side}: {}", stderr(&ran));
        assert_eq!(
            stdout(&ran),
            "42 6 3\nhello from Dovy\n500500\nrecovered: runtime error: invalid memory address or nil pointer dereference\n",
            "{side}"
        );
    }
    assert_eq!(texts[0], texts[1], "the Go package of dovy, then dovyc");
    assert!(texts[0].0.contains("func MlLength(text string) int32 {"), "{}", texts[0].0);
}

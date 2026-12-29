// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{Diagnostic, check_package};

fn errors(src: &str) -> Vec<String> {
    let (_, diags) = check_package(&[dovy_syntax::parse(src)]);
    diags.into_iter().map(|d: Diagnostic| d.message).collect()
}

fn ok(src: &str) {
    let errs = errors(src);
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn the_prelude_in_pieces_is_the_prelude() {
    let whole = dovy_syntax::parse(crate::PRELUDE);
    assert!(whole.errors().is_empty());
    for n in [2, 3, 8, 40] {
        let pieces = dovy_syntax::pieces(crate::PRELUDE, n);
        assert_eq!(pieces.len(), n);
        let parses: Vec<_> = pieces.iter().map(|p| dovy_syntax::parse(p)).collect();
        assert!(parses.iter().all(|p| p.errors().is_empty()), "a piece has an error, and all is parsed again");
        let joined = dovy_syntax::joined(crate::PRELUDE, &parses);
        assert_eq!(joined.syntax().green(), whole.syntax().green());
    }
}

#[test]
fn literals_take_the_expected_type() {
    ok(
        "fun main() {\n    let a: f64 = 3\n    let b: u8 = 255\n    let c = a * 2\n    let d = 2 * a\n    print(c + d)\n}\n",
    );
    assert_eq!(errors("fun main() {\n    let b: u8 = 256\n}\n"), ["`256` does not fit in `u8`"]);
}

#[test]
fn no_implicit_numeric_conversion() {
    let errs = errors("fun main() {\n    let a = 1\n    let b = 2.0\n    print(a + b)\n}\n");
    assert_eq!(errs, ["`+` cannot combine `Int` and `f64`"]);
}

#[test]
fn inferred_result_types() {
    ok("fun twice(x: Int) = x * 2\nfun main() {\n    let y: Int = twice(4)\n    print(y)\n}\n");
    let errs = errors("fun f(x: Int) = f(x)\nfun main() {}\n");
    assert_eq!(errs, ["the result type of `f` depends on itself"]);
}

#[test]
fn members_are_private_unless_marked() {
    let src = r#"
class Account(id: Int, pub(read) var balance: Int) {
    var log: Int = 0
    pub fun deposit(n: Int) {
        balance += n
        note()
    }
    fun note() { log += 1 }
}
pub(read) value Email(raw: String) {
    pub static fun of(s: String): Email = Email(s)
}
fun main() {
    let a = Account(1, 0)
    a.deposit(1)
    print(a.balance)
    a.balance = 2
    a.note()
    print(a.id)
    var e = Email.of("x")
    e.raw = "y"
    let f = Email("z")
}
"#;
    assert_eq!(
        errors(src),
        [
            "`balance` is `pub(read)`, so only `Account` can assign it",
            "`note` is private to `Account`",
            "`id` is private to `Account`",
            "`Email` is `pub(read)`, so only `Email` can change it",
            "`Email` is `pub(read)`, so only `Email` itself can make one",
        ]
    );
}

#[test]
fn values_and_classes() {
    ok(r#"
value Point(x: f64, y: f64) {
    pub get length2: f64 = x * x + y * y
    pub mut fun scale(k: f64) {
        x *= k
        y *= k
    }
    pub static fun origin(): Point = Point(0, 0)
}

class Account(id: Int, pub var balance: Int) {
    let opened = "today"
    init {
        require(balance >= 0, "negative balance")
    }
    pub fun deposit(amount: Int) {
        balance += amount
    }
}

fun main() {
    var p = Point(1, 2)
    p.scale(2)
    p.x = 3
    print(p.length2)
    let a = Account(1, balance = 10)
    a.deposit(5)
    print(a.balance)
    print(Point.origin().x)
}
"#);
}

#[test]
fn mutability_rules() {
    let src = r#"
value Point(x: f64, y: f64) {
    pub mut fun reset() { x = 0 }
    fun bad() { y = 1 }
}
class C(pub id: Int)
fun main() {
    let p = Point(1, 2)
    p.x = 3
    p.reset()
    let c = C(1)
    c.id = 2
}
"#;
    assert_eq!(
        errors(src),
        [
            "this method changes `self`",
            "`p` is declared with `let`, so its fields cannot change",
            "`reset` changes `p`, which is not a `var`",
            "`id` is not a `var` field of `C`",
        ]
    );
}

#[test]
fn arguments() {
    let src = "fun f(a: Int, b: Int = 2) = a + b\nfun main() {\n    print(f(1))\n    print(f(b = 3, a = 1))\n    print(f())\n    print(f(1, 2, 3))\n    print(f(c = 1))\n}\n";
    assert_eq!(
        errors(src),
        ["missing argument `a` for `f`", "too many arguments: `f` takes 2 arguments", "`f` has no parameter named `c`"]
    );
}

#[test]
fn suggestions() {
    let (_, diags) = check_package(&[dovy_syntax::parse("fun main() {\n    pritn(\"x\")\n}\n")]);
    assert_eq!(diags[0].message, "cannot find `pritn`");
    assert_eq!(diags[0].help.as_deref(), Some("did you mean `print`?"));
}

#[test]
fn control_flow_types() {
    ok(
        "fun sign(x: Int): Int {\n    if x < 0 { return -1 }\n    if x == 0 then 0 else 1\n}\nfun main() {\n    var i = 0\n    while i < 10 {\n        i += 1\n        if i == 5 { break }\n    }\n    for j in 0..<3 { print(j) }\n    print(sign(-4) in -1..1)\n}\n",
    );
    let errs = errors("fun f(): Int {\n    print(1)\n}\nfun main() {}\n");
    assert_eq!(errs, ["this block ends without a value of type `Int`"]);
}

const SHAPES: &str = r#"
enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
    Empty

    pub get area: f64 = match self {
        Circle(r)  -> 3.14 * r * r
        Rect(w, h) -> w * h
        Empty      -> 0.0
    }
}
"#;

#[test]
fn enums_and_match() {
    ok(&format!(
        "{SHAPES}\nfun describe(s: Shape): String = match s {{\n    Circle(r) if r > 100 -> \"huge\"\n    Circle(_) -> \"circle\"\n    Rect(height = h) -> \"rect $h\"\n    Empty -> \"nothing\"\n}}\nfun main() {{\n    let s: Shape = Circle(2.0)\n    let t = Shape.Rect(width = 1, height = 2)\n    print(describe(s) + describe(t) + describe(Shape.Empty))\n    print(s.area)\n}}\n"
    ));
}

#[test]
fn match_must_be_exhaustive() {
    let src =
        format!("{SHAPES}\nfun f(s: Shape) = match s {{\n    Circle(_) -> 1\n    Empty -> 2\n}}\nfun main() {{}}\n");
    assert_eq!(errors(&src), ["`match` does not handle every case: `Rect(_, _)` is missing"]);
    let src = "fun f(n: Int) = match n {\n    0 -> 1\n    1..9 -> 2\n}\nfun main() {}\n";
    assert_eq!(errors(src), ["`match` does not handle every case: `-1` is missing"]);
    // Ranges open at either end count toward covering the type (8.2).
    let src = "fun f(n: Int) = match n {\n    ..<0 -> 1\n    0 -> 2\n    1.. -> 3\n}\nfun main() {}\n";
    assert!(errors(src).is_empty());
    let src = "fun f(a: Bool, n: Int) = match a {\n    true -> 1\n}\nfun main() {}\n";
    assert_eq!(errors(src), ["`match` does not handle every case: `false` is missing"]);
    // A guarded arm does not count.
    let src = format!(
        "{SHAPES}\nfun f(s: Shape) = match s {{\n    Circle(r) if r > 1 -> 1\n    Rect(_, _) | Empty -> 2\n}}\nfun main() {{}}\n"
    );
    assert!(errors(&src).iter().any(|e| e.contains("`Circle(_)` is missing")), "{:?}", errors(&src));
}

#[test]
fn nested_exhaustiveness() {
    let src = r#"
enum Light { Red, Green }
enum Pair { Two(a: Light, b: Light) }
fun f(p: Pair) = match p {
    Two(Red, _) -> 1
    Two(Green, Red) -> 2
}
fun main() {}
"#;
    assert_eq!(errors(src), ["`match` does not handle every case: `Two(Green, Green)` is missing"]);
}

#[test]
fn match_errors() {
    let src =
        format!("{SHAPES}\nfun f(s: Shape) = match s {{\n    Circel(r) -> r\n    else -> 0.0\n}}\nfun main() {{}}\n");
    assert_eq!(errors(&src), ["`Circel` is not a variant of `Shape`"]);
    let src =
        format!("{SHAPES}\nfun f(s: Shape) = match s {{\n    Rect(w) -> w\n    else -> 0.0\n}}\nfun main() {{}}\n");
    assert_eq!(errors(&src), ["`Rect` has 2 fields, and this pattern gives 1"]);
    let src = format!(
        "{SHAPES}\nfun f(s: Shape) = match s {{\n    Circle(x) | Rect(x, _) -> x\n    Empty -> \"none\"\n}}\nfun main() {{}}\n"
    );
    assert_eq!(errors(&src), ["the arms of this `match` have different types: `f64` and `String`"]);
    let src = "fun f(n: Int) = match {\n    n > 1 -> 1\n}\nfun main() {}\n";
    assert_eq!(errors(src), ["a `match` without a subject needs an `else` arm"]);
    let src = format!("{SHAPES}\nfun main() {{\n    let s = Shape(1)\n    let t: Shape = Circle\n}}\n");
    assert_eq!(errors(&src), ["`Shape` is an enum", "`Circle` carries 1 field"]);
}

#[test]
fn nullable_types() {
    ok(r#"
class User(pub name: String)
fun find(id: Int): User? = if id == 1 then User("ada") else null
fun greet(name: String?) {
    if name == null then return
    print("Hello $name, ${name.charCount()} chars")
}
fun len(s: String?): Int = s?.charCount() ?? 0
fun first(a: Int?, b: Int?): Int? = a ?? b
fun describe(n: Int?) = match n {
    null -> "none"
    0 -> "zero"
    n -> "n = ${n + 1}"
}
fun main() {
    let x: Int? = 5
    var y: Int? = null
    y = 3
    if x != null and x > 2 {
        print(x + 1)
    }
    let u = find(1)
    print(u?.name ?? "nobody")
    let z = if x == null then null else 4
    let w: Int = z ?? return
    print(w)
}
"#);
    let errs = errors("fun f(s: String?) = s.byteCount\nfun main() {}\n");
    assert_eq!(errs, ["`s` may be null (its type is `String?`)"]);
    let errs =
        errors("fun main() {\n    var s: String? = \"a\"\n    if s != null {\n        print(s.byteCount)\n    }\n}\n");
    assert_eq!(errs, ["`s` may be null (its type is `String?`)"]);
    let errs = errors(
        "fun main() {\n    let n: Int = null\n    let m = null\n    let k = 3\n    print(k ?? 1)\n    print(k == null)\n}\n",
    );
    assert_eq!(
        errs,
        [
            "`null` is not an `Int`",
            "the type of `null` alone is unknown",
            "`??` needs a value that may be null on its left, and an `Int` never is",
            "an `Int` is never null"
        ]
    );
    let errs = errors(
        "fun f(n: Int?) = match n {\n    0 -> 1\n    else -> 2\n}\nfun g(n: Bool?) = match n {\n    true -> 1\n    false -> 2\n}\nfun main() {}\n",
    );
    assert_eq!(errs, ["`match` does not handle every case: `null` is missing"]);
}

#[test]
fn generics() {
    ok(r#"
value Pair<A, B>(first: A, second: B) {
    pub fun swap(): Pair<B, A> = Pair(second, first)
    pub fun withFirst<C>(c: C): Pair<C, B> = Pair(c, second)
}
enum Option<T> {
    Some(value: T)
    None
    pub fun orElse(other: T): T = match self {
        Some(v) -> v
        None -> other
    }
}
class Box<T>(pub var item: T)
fun identity<T>(x: T): T = x
fun firstOf<A, B>(p: Pair<A, B>): A = p.first
fun main() {
    let p = Pair(1, "one")
    let q: Pair<String, Int> = p.swap()
    let n: Int = firstOf(p)
    let s = identity("s")
    let o: Option<Int> = Some(3)
    let none: Option<String> = None
    print(o.orElse(0) + n)
    print(none.orElse(s))
    let b = Box(2.5)
    b.item = 3.5
    print(b.item)
    let e = identity<u8>(7)
    let r = p.withFirst(true)
    let m = match o {
        Some(v) -> v
        None -> 0
    }
    print(m)
}
"#);
    let errs = errors(
        "enum Option<T> { Some(value: T)\n None }\nfun main() {\n    let x = Option.None\n    let y: Option = Option.None\n}\n",
    );
    assert_eq!(
        errs,
        ["cannot tell which type `T` is in this `Option`", "`Option` takes 1 type argument, and 0 are given"]
    );
    let errs = errors("fun f<T>(x: T) = x == x\nfun g<T>(): T? = null\nfun main() {\n    let y = g()\n}\n");
    assert_eq!(errs, ["`==` is not defined for `T`", "cannot tell which type `T` is in this call to `g`"]);
}

fn view_errors(files: &[&str], test_files: &[bool]) -> Vec<String> {
    let parses: Vec<_> = files.iter().map(|s| dovy_syntax::parse(s)).collect();
    let packages = vec![""; files.len()];
    let view = crate::testing::TestView { test_files: test_files.to_vec(), runner: None };
    let (_, diags) = crate::check_view(&parses, &packages, &[], &[], Some(&view), false);
    diags.into_iter().map(|d| d.message).collect()
}

#[test]
fn tests_see_every_member_but_keep_typing_rules() {
    let program = "class Box() {\n    var n = 1\n    let fixed = 2\n    fun secret(): Int = n\n}\nfun main() {}\n";
    let test = "test \"t\" {\n    let b = Box()\n    b.n = b.secret()\n    assert b.fixed == 2\n}\n";
    // A test file sees private members of another file.
    assert!(view_errors(&[program, test], &[false, true]).is_empty());
    // The same code outside test code does not.
    let plain = "fun peek(): Int {\n    let b = Box()\n    return b.secret()\n}\n";
    assert!(!view_errors(&[program, plain], &[false, false]).is_empty());
    // Typing rules stay: a `let` field cannot be assigned.
    let assign = "test \"t\" {\n    let b = Box()\n    b.fixed = 3\n}\n";
    let errs = view_errors(&[program, assign], &[false, true]);
    assert_eq!(errs.len(), 1, "{errs:?}");
    // Normal checks skip test blocks.
    ok("fun main() {}\ntest \"skipped\" {\n    undefined()\n}\n");
    // Annotations of tests are checked.
    let errs = view_errors(&["fun main() {}\n@Timeout(\"soon\")\n@Retry\ntest \"t\" {\n}\n"], &[false]);
    assert_eq!(errs.len(), 2, "{errs:?}");
}

#[test]
fn asserts_explain_comparisons() {
    ok("fun main() {\n    let s = \"a\"\n    assert s == \"a\"\n    assert 1 < 2\n    assert true\n}\n");
}

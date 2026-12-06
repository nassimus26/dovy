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
fn values_and_classes() {
    ok(r#"
value Point(x: f64, y: f64) {
    get length2 = x * x + y * y
    mut fun scale(k: f64) {
        x *= k
        y *= k
    }
    static fun origin() = Point(0, 0)
}

class Account(id: Int, var balance: Int) {
    let opened = "today"
    init {
        require(balance >= 0, "negative balance")
    }
    fun deposit(amount: Int) {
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
    mut fun reset() { x = 0 }
    fun bad() { y = 1 }
}
class C(id: Int)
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

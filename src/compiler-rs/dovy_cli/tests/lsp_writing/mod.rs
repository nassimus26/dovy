// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The programs on which both language servers are asked for completions,
//! fixes and ranges: `tests/lsp.rs` says what the answers are, and
//! `tests/selfhost_lsp.rs` that the two servers give the same.

/// A package beside the program's.
pub const SHAPES: &str = r#"/// A disc of some radius.
pub value Disc(pub radius: Int)

/// Half of a number.
pub fun halve(n: Int): Int = n / 2

internal fun halved(): Int = 1

fun half(): Int = 1

pub fun disclose(): Int = half() + halved()

/// Of the same name as the program's.
pub enum Mood {
    Soft
}

/// What a name is given for.
pub annotation Given(why: String)
"#;

/// Names being typed, each found by the text before it.
pub const TYPED: &str = r#"import dovy.math.{PI}

enum Mood {
    Calm
    /// As loud as its level.
    Loud(level: Int)
    Other(Int)
}

/// Adds two numbers.
fun add(first: Int, second: Int, carry: Int = 0): Int = first + second + carry

fun ready(): Bool = true

const LIMIT: Int = 10

@When(os == "windows")
fun adapted() {}

class Box<T>(pub let item: T) {
    /// What is in it.
    pub fun open(): T = item
    get twice: List<T> = [item, item]

    pub fun last(other: Bo): Bool = true
}

fun tried(box: Box<Int>) {
    let sum = ad
    let sure = rea
    let most = LIM
    let disc = Dis
    let text = enco
    let half = hal
    let mood = Mood.
    let part = box.
    let pi = P
    let again = ad(1, 2)
    print(1) a
}

fun main() {
    print(PI)
    w
}

@Giv
fun named() {}

o
"#;

/// The place after each, and what it is.
#[allow(dead_code)]
pub const PLACES: &[(&str, &str)] = &[
    ("let sum = ad", "a function"),
    ("let sure = rea", "a function without parameters"),
    ("let most = LIM", "a constant"),
    ("let disc = Dis", "a type to import"),
    ("let text = enco", "a function of the library to import"),
    ("let half = hal", "what a package shares"),
    ("let mood = Mood.", "variants"),
    ("let part = box.", "members"),
    ("let pi = P", "what is imported"),
    ("let again = ad", "a function that is called"),
    ("other: Bo", "a type"),
    ("print(1) a", "after a value"),
    ("    w", "a statement"),
    ("@Giv", "an annotation to import"),
    ("\no", "a declaration"),
];

/// Problems with a fix: the text, where the problem is, the fix, and
/// whether the program is without errors after it.
pub const FIXED: &[(&str, &str, &str, bool)] = &[
    ("fun main() {\n    print(Disc(2).radius)\n}\n", "Disc", "Import `shapes.Disc`", true),
    ("// A program.\n\n/// Starts.\nfun main() {\n    print(halve(4))\n}\n", "halve", "Import `shapes.halve`", true),
    (
        "import dovy.time.{Date}\nimport shapes.{Disc}\n\nfun day(d: Date) {}\n\nfun main() {\n    print(disclose() + Disc(1).radius)\n}\n",
        "disclose",
        "Import `shapes.disclose`",
        true,
    ),
    ("fun f(d: Duration, b: BigInt) {}\n\nfun main() {}\n", "BigInt", "Import `dovy.math.BigInt`", true),
    ("fun main() {\n    print(json.encode([1]))\n}\n", "json", "Import `dovy.format.json`", true),
    ("@Given(\"it is so\")\nfun main() {}\n", "Given", "Import `shapes.Given`", true),
    (
        "enum Mood {\n    Calm\n    Loud(level: Int)\n    Angry\n}\n\nfun said(m: Mood): String = match m {\n    Mood.Calm -> \"calm\"\n}\n\nfun main() {\n    print(said(Mood.Calm))\n}\n",
        "match m",
        "Add the missing arms",
        true,
    ),
    (
        "pub trait Shape {\n    /// The area.\n    fun area(by: Int): Float\n    get name: String\n    static fun unit(): Self\n    fun twice(): Float { area(1) * 2.0 }\n}\n\nclass Sq(side: Float) : Shape\n\nfun main() {\n    print(Sq(1.0).name)\n}\n",
        ": Shape",
        "Implement the missing members",
        true,
    ),
    (
        "trait Source<T> {\n    fun next(): T?\n    fun all(): List<T>\n}\n\nvalue Ones(n: Int) : Source<Int> {\n    pub fun next(): Int? = 1\n}\n\nfun main() {\n    print(Ones(1).next() ?? 0)\n}\n",
        "Source<Int>",
        "Implement the missing members",
        true,
    ),
    (
        "trait Named {\n    fun name(): String\n}\n\nenum Color : Named {\n    Red\n    Blue\n}\n\nextend Int : Named {}\n\nfun main() {\n    print(Color.Red.name())\n}\n",
        "r : Named",
        "Implement the missing members",
        false,
    ),
    (
        "trait Named {\n    fun name(): String\n}\n\nextend Int : Named {}\n\nfun main() {\n    print(1.name())\n}\n",
        "t : Named",
        "Implement the missing members",
        true,
    ),
    (
        "fun main() {\n    let size = 3\n    let total: Int = weigh(size, \"a\", [1.5], size)\n    print(total)\n}\n",
        "weigh",
        "Create the function `weigh`",
        true,
    ),
    (
        "fun sure(a: Int): Bool {\n    return a > 1 and known(a + 1)\n}\n\nfun main() {\n    if sure(2) {\n        begin()\n    }\n}\n",
        "known",
        "Create the function `known`",
        false,
    ),
    ("fun main() {\n    if ready() {\n        print(1)\n    }\n}\n", "ready", "Create the function `ready`", true),
];

/// Imports to put in order.
pub const IMPORTS: &str = r#"import shapes.{halve, Disc, disclose}
import dovy.time.{Date}
import dovy.math.{PI, BigInt, E}
import dovy.fs

// Apart.
import dovy.text
import dovy.format.json

fun main() {
    print(E + PI)
    print(disclose() + Disc(halve(4)).radius)
    print(json.encode([1]))
}
"#;

/// What folds, and what a selection grows to.
pub const FOLDED: &str = r#"// A first line,
// and a second.
import dovy.fs
import dovy.math.{PI}

/// One line.
fun f(
    a: Int,
    b: Int,
): Int {
    if a > b {
        return [
            a,
            b,
        ][0]
    } else {
        return b
    }
}

fun g() {}
"#;

/// A program that takes long enough to check for the server to answer
/// before it is done.
pub fn long_program() -> String {
    let mut text = String::from("import dovy.http\nimport dovy.ml\n\nvalue Point(pub x: Int, pub y: Int)\n\n");
    for i in 0..1500 {
        text += &format!(
            "fun step{i}(xs: List<Int>, p: Point): Int {{\n    var sum = p.x\n    for x in xs {{\n        if x > {i} and sum < 1000 {{\n            sum += x % 7\n        }}\n    }}\n    return sum + p.y\n}}\n\n"
        );
    }
    text + "fun main() {\n    let origin = Point(1, 2)\n    print(step1([1, 2], origin))\n}\n"
}

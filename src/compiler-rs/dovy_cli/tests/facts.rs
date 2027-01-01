// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --facts` (chapter 32.12): what it says of the functions of
//! facts/listing.dovy and of facts/callers.dovy, in the file of the same
//! name in `.txt` (`DOVY_BLESS=1` writes it).

use std::path::Path;
use std::process::Command;

#[test]
fn facts_are_listed_with_their_lines() {
    listed("listing", &[&[], &["sort"], &["nope"]]);
}

/// The checks of private functions that every call proves (32.6).
#[test]
fn a_check_that_every_call_proves_is_listed_as_proved() {
    listed("callers", &[&[]]);
}

/// What is known of the fields of a value is known of its copies.
#[test]
fn a_copy_keeps_what_is_known_of_the_fields() {
    listed("copied", &[&[]]);
}

/// The count of a list given to a field is one place, and a proof about it
/// stays within its limits.
#[test]
fn a_list_given_to_a_field_keeps_its_count() {
    listed("assigned", &[&[]]);
}

/// The condition of a result type is known in the middle of a sum.
#[test]
fn a_result_with_a_condition_is_known_where_it_is_used() {
    listed("results", &[&[]]);
}

/// The ends of what `y * width`, `i % n` or `n & 255` gives.
#[test]
fn an_operation_on_two_bounded_values_is_bounded() {
    listed("ranges", &[&[]]);
}

/// What `??`, `if` and `match` give, and what was in a nullable value.
#[test]
fn what_branches_give_keeps_its_condition() {
    listed("branches", &[&[]]);
}

/// A `const` is its value, and a list that is one has its count.
#[test]
fn a_constant_is_its_value() {
    listed("constants", &[&[]]);
}

/// A function that some builds do not have is called as any other. The list
/// is that of the builds for systems other than Windows, which has the other
/// of its two functions, on other lines.
#[test]
#[cfg(not(windows))]
fn a_function_of_some_builds_has_conditions() {
    listed("builds", &[&[]]);
}

/// The count of a `var` list, of what a call gives, of a `Bytes` and of an
/// array.
#[test]
fn a_count_is_at_least_zero() {
    listed("counts", &[&[]]);
}

/// An `Array<T, N>` has `N` elements.
#[test]
fn an_index_of_an_array_is_proved_by_its_type() {
    listed("arrays", &[&[]]);
    // The program does the same without the checks, in both builds, and frees
    // what the elements held.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts");
    for build in [&["run"][..], &["run", "--release"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(build)
            .arg("arrays.dovy")
            .current_dir(&dir)
            .env("DOVY_CHECK_LEAKS", "1")
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stderr), "");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "41 42 [0, 0, 41, 0, 0, 1, 0, 0]\n\
             [Point(x=3, y=1, name=de), Point(x=0, y=1, name=after de), Point(x=0, y=0, name=), \
             Point(x=0, y=0, name=abc)]\n\
             77 15 [3, 1, 2] 41\n5 2\n"
        );
    }
}

/// The places of `Simd.load` and `store`, proved or checked (32.9).
#[test]
fn the_places_of_vectors_are_listed() {
    listed("vectors", &[&[]]);
}

/// The named facts that the calls ask for, with the package that gives each
/// (13.6).
#[test]
fn a_named_fact_is_listed_with_who_gives_it() {
    listed("given", &[&[], &["again"]]);
}

/// `dovy audit` lists the facts trusted, and who gives each (13.6).
#[test]
fn an_audit_lists_the_facts_trusted() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts");
    let out =
        Command::new(env!("CARGO_BIN_EXE_dovy")).args(["audit", "given.dovy"]).current_dir(&dir).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Paid, given.dovy:11\n  given by the root package:\n    pay, `@Gives`, given.dovy:15\n    \
         large, `@Gives`, given.dovy:18\n\
         Above, given.dovy:12\n  given by the root package:\n    large, `@Gives`, given.dovy:18\n\
         2 named facts trusted, given by 2 functions\n\
         not looked at: known vulnerabilities, `unsafe` and foreign code\n"
    );
}

/// What `--facts` says of `name`.dovy, with each of `all` after it.
fn listed(name: &str, all: &[&[&str]]) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts");
    let mut actual = String::new();
    let source = format!("{name}.dovy");
    for args in all {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["check", &source, "--facts"])
            .args(*args)
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        actual += &format!("$ {}\n", [&[format!("dovy check {source} --facts").as_str()], *args].concat().join(" "));
        actual += &String::from_utf8_lossy(&out.stdout);
    }
    let file = dir.join(format!("{name}.txt"));
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&file, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    assert!(actual == expected, "it says:\n{actual}\nnot:\n{expected}");
}

/// An index that is proved is read and written without a check, in a dev
/// build too (32.10): the program calls no `List.get` or `List.set`. The
/// functions are read in what `dovy mir` prints, since a program holds their
/// names on some systems only: Windows keeps them in a file of its own.
#[test]
fn a_proved_index_has_no_check() {
    let dir = std::env::temp_dir().join(format!("dovy-proved-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dovy = |command: &str, list: &str, body: &str| {
        let main = format!("fun main() {{ print(turned({list})) }}");
        std::fs::write(
            dir.join("turned.dovy"),
            format!("fun turned(p: List<Int>): Int {{\n    var xs = p\n{body}\n    return xs.count\n}}\n\n{main}\n"),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_dovy")).args([command, "turned.dovy"]).current_dir(&dir).output().unwrap()
    };
    let calls = |body: &str| -> [bool; 4] {
        let out = dovy("mir", "[1, 2, 3]", body);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let mir = String::from_utf8(out.stdout).unwrap();
        ["List.get<Int>(", "List.set<Int>(", "List.getUnchecked<Int>(", "List.__setUnchecked<Int>("]
            .map(|name| mir.lines().any(|l| l.starts_with("fn ") && l.contains(name)))
    };
    let ends = "    let first = xs[0]\n    xs[0] = xs[xs.count - 1]\n    xs[xs.count - 1] = first";
    let proved = format!("    if xs.count < 2 {{ return 0 }}\n{ends}");
    let checked = "    let first = xs[0]\n    xs[2] = first";
    assert_eq!(calls(&proved), [false, false, true, true]);
    assert_eq!(calls(checked), [true, true, false, false]);
    // The program that is built does the same: the check stops it.
    for (list, body, expected) in
        [("[1, 2, 3]", proved.as_str(), Some("3")), ("[1, 2, 3]", checked, Some("3")), ("[1]", checked, None)]
    {
        let out = dovy("run", list, body);
        let (said, why) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        match expected {
            Some(n) => assert!(out.status.success() && said.trim() == n, "{said}{why}"),
            None => assert!(!out.status.success() && why.contains("index out of range"), "{said}{why}"),
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The check of a private function is left out of the program where every
/// call proves it (32.6): so is the text of its failure.
#[test]
fn a_check_that_every_call_proves_is_left_out() {
    let dir = std::env::temp_dir().join(format!("dovy-callers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let checks = |calls: &str| {
        let text = format!(
            "type Digit = Int where it >= 0 and it <= 9\n\nfun digit(n: Int): Digit = n\n\nfun main() {{\n{calls}\n}}\n"
        );
        std::fs::write(dir.join("digits.dovy"), text).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "digits.dovy", "-o", "digits.bin"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let failure = b"this is not a `Digit`";
        std::fs::read(dir.join("digits.bin")).unwrap().windows(failure.len()).any(|w| w == failure)
    };
    assert!(!checks("    print(digit(3))\n    print(digit([1, 2].count % 10))"));
    assert!(checks("    print(digit(3))\n    print(digit(12))"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A test whose answer is known leaves nothing in the program (32.10), in a
/// dev build too: neither the test nor the code that never runs.
#[test]
fn the_code_behind_a_settled_test_is_left_out() {
    let out = std::env::temp_dir().join(format!("dovy-settled-{}", std::process::id()));
    let program = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/conformance/run/settled_tests.dovy");
    let built = Command::new(env!("CARGO_BIN_EXE_dovy")).args(["build", program, "-o"]).arg(&out).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let binary = std::fs::read(&out).unwrap();
    // The space tells the texts of the program from the runtime's `DEADLOCKED`.
    let holds = |text: &str| binary.windows(text.len()).any(|w| w == text.as_bytes());
    assert!(holds("live noisy or") && !holds("DEAD "));
    std::fs::remove_file(&out).unwrap();
}

/// A type with a condition of another package is tested by its path (22.7),
/// after `is`, in a clause and in an arm.
#[test]
fn a_condition_of_another_package_is_tested() {
    let harbor = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts/harbor");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("run").current_dir(&harbor).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let said = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let wanted = "80 81\nlast port none\ncrew of 1 nobody\n0 9\ntrue\n8 is a port\n8\n-1\n";
    assert_eq!(said, wanted);
}

/// `--facts --json` on facts/data.dovy gives facts/data.json, laid out here
/// for reading.
#[test]
fn the_conditions_are_given_as_data() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["check", "data.dovy", "--facts", "--json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let actual = format!("{data:#}\n");
    let file = dir.join("data.json");
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&file, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    assert!(actual == expected, "it gives:\n{actual}\nnot:\n{expected}");
}

/// Each limit of a proof (32.9) from both sides, and the shapes of code the
/// facts pass through: what is proved in facts/limits.dovy, and the limit
/// that stopped a proof, in facts/limits.txt.
#[test]
fn a_proof_stops_at_its_limits() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["check", "limits.dovy", "--facts", "--json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut actual = String::new();
    // The arithmetic of the values is another matter.
    for c in data["conditions"].as_array().unwrap().iter().filter(|c| c["kind"] != "overflow") {
        let word = |key: &str| c[key].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        let limit = c["limit"].as_str().map(|l| format!(" (limit: {l})")).unwrap_or_default();
        actual += &format!("{} {}: {}{limit}\n", word("function"), word("value"), word("outcome"));
    }
    let file = dir.join("limits.txt");
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&file, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    assert!(actual == expected, "it gives:\n{actual}\nnot:\n{expected}");
}

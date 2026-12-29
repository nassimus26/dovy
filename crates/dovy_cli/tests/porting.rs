// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The porting kit's pairs (16.12): each `tests/porting/<language>/x.py`
//! sits next to its Dovy translation `x.dovy`, and both must print the
//! same text, so a kit that falls behind the language fails the build.
//! Skipped where no Python 3 is installed.

use std::path::Path;
use std::process::Command;

fn python() -> Option<String> {
    let name = std::env::var("DOVY_PYTHON").unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.into());
    Command::new(&name).arg("--version").output().ok().filter(|o| o.status.success()).map(|_| name)
}

#[test]
fn python_pairs_print_the_same() {
    let Some(python) = python() else {
        eprintln!("skipped: no Python 3");
        return;
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/porting/python");
    let mut pairs: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "py"))
        .collect();
    pairs.sort();
    assert!(!pairs.is_empty());
    for original in pairs {
        let translated = original.with_extension("dovy");
        assert!(translated.is_file(), "{} has no translation", original.display());
        // A pair of a third-party library (`# requires: sklearn`) runs
        // only where that library is installed.
        let source = std::fs::read_to_string(&original).unwrap();
        let missing = source.lines().filter_map(|l| l.strip_prefix("# requires: ")).find(|module| {
            !Command::new(&python)
                .args(["-I", "-c", &format!("import {module}")])
                .output()
                .is_ok_and(|o| o.status.success())
        });
        if let Some(module) = missing {
            eprintln!("skipped {}: no {module}", original.display());
            continue;
        }
        // `-X utf8`: Python writes UTF-8 to a pipe on Windows too, where it
        // would use the console's code page (`-I` ignores PYTHONUTF8).
        let want = Command::new(&python).args(["-I", "-X", "utf8"]).arg(&original).output().unwrap();
        assert!(want.status.success(), "{}: {}", original.display(), String::from_utf8_lossy(&want.stderr));
        let got =
            Command::new(env!("CARGO_BIN_EXE_dovy")).arg("run").arg(&translated).env("NO_COLOR", "1").output().unwrap();
        assert!(got.status.success(), "{}: {}", translated.display(), String::from_utf8_lossy(&got.stderr));
        let normalize = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
        assert_eq!(
            normalize(&got.stdout),
            normalize(&want.stdout),
            "{} and its translation differ",
            original.display()
        );
    }
}

fn repo() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn listed(dir: &Path, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| keep(n))
        .collect();
    names.sort();
    names
}

#[test]
fn the_python_kit_holds_every_chapter_and_pair_as_they_are() {
    let out = std::env::temp_dir().join(format!("dovy-kit-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let run = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["migrate", "kit", "--from", "python", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let repo = repo();
    let chapters = listed(&repo.join("spec"), |n| n.starts_with(|c: char| c.is_ascii_digit()) && n.ends_with(".md"));
    assert_eq!(listed(&out.join("spec"), |_| true), chapters, "the kit's chapters (src/migrate.rs) differ from spec/");
    let pairs = listed(&repo.join("tests/porting/python"), |_| true);
    assert_eq!(
        listed(&out.join("pairs"), |_| true),
        pairs,
        "the kit's pairs (src/migrate.rs) differ from tests/porting/python"
    );
    let same = |kit: &str, source: &str| {
        let normalize = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap().replace("\r\n", "\n");
        assert_eq!(normalize(out.join(kit)), normalize(repo.join(source)), "{kit}");
    };
    for c in &chapters {
        same(&format!("spec/{c}"), &format!("spec/{c}"));
    }
    for p in &pairs {
        same(&format!("pairs/{p}"), &format!("tests/porting/python/{p}"));
    }
    same("compat/py.dovy", "std/compat/py.dovy");
    same("docs/05-dovy-for-python-developers.md", "docs/05-dovy-for-python-developers.md");
    assert!(std::fs::read_to_string(out.join("README.md")).unwrap().contains("Read in this order"));
    let _ = std::fs::remove_dir_all(&out);
    let other = Command::new(env!("CARGO_BIN_EXE_dovy")).args(["migrate", "kit", "--from", "cobol"]).output().unwrap();
    assert!(!other.status.success());
}

/// The guide's examples compile: declarations as they are, statements
/// inside a function, with the few names they assume declared here.
#[test]
fn the_python_guide_examples_compile() {
    let guide = std::fs::read_to_string(repo().join("docs/05-dovy-for-python-developers.md")).unwrap();
    let mut imports = String::new();
    let mut program = String::from(
        "fun fetchUser(id: Int): String = \"u${id}\"\n\nfun fetchOrders(id: Int): Int = id\n\n\
         fun show(user: String, orders: Int) {}\n",
    );
    let mut blocks = 0;
    for (i, block) in guide.split("```kotlin dovy\n").skip(1).enumerate() {
        let code = block.split("```").next().unwrap();
        let declares = ["fun ", "class ", "import ", "value ", "trait ", "enum "];
        if code.lines().next().is_some_and(|l| declares.iter().any(|d| l.starts_with(d))) {
            for line in code.lines() {
                if line.starts_with("import ") {
                    imports.push_str(line);
                    imports.push('\n');
                } else {
                    program.push_str(line);
                    program.push('\n');
                }
            }
        } else {
            program.push_str(&format!("\nfun snippet{i}(id: Int) {{\n{code}}}\n"));
        }
        blocks += 1;
    }
    assert!(blocks >= 7, "{blocks} examples");
    let file = std::env::temp_dir().join(format!("dovy-guide-{}.dovy", std::process::id()));
    std::fs::write(&file, format!("{imports}\n{program}")).unwrap();
    let check = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("check").arg(&file).env("NO_COLOR", "1").output().unwrap();
    let _ = std::fs::remove_file(&file);
    assert!(
        check.status.success(),
        "{}{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
}

/// `dovy migrate profile` runs `tests/porting/profile/app.py` under its
/// tracer and prints the signatures in `app.signatures`.
#[test]
fn profiling_python_suggests_dovy_signatures() {
    let Some(python) = python() else {
        eprintln!("skipped: no Python 3");
        return;
    };
    let dir = repo().join("tests/porting/profile");
    let out = std::env::temp_dir().join(format!("dovy-profile-{}.json", std::process::id()));
    let run = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["migrate", "profile", "--from", "python", "--out"])
        .arg(&out)
        .arg("app.py")
        .current_dir(&dir)
        .env("DOVY_PYTHON", &python)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    if stderr.contains("3.12 or newer") {
        eprintln!("skipped: {stderr}");
        return;
    }
    assert!(run.status.success(), "{stderr}");
    let want = std::fs::read_to_string(dir.join("app.signatures")).unwrap().replace("\r\n", "\n");
    assert_eq!(String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"), want);
    let profile = std::fs::read_to_string(&out).unwrap();
    assert!(profile.contains("\"functions\""));
    let _ = std::fs::remove_file(&out);
}

/// `--tests` turns the calls a run recorded into Dovy tests, and those
/// pass against `tests/porting/profile/app.dovy`, the translation.
#[test]
fn recorded_calls_check_a_translation() {
    let Some(python) = python() else {
        eprintln!("skipped: no Python 3");
        return;
    };
    let dir = repo().join("tests/porting/profile");
    let work = std::env::temp_dir().join(format!("dovy-recorded-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(work.join("src")).unwrap();
    std::fs::write(work.join("dovy.toml"), "[package]\nname = \"recorded\"\nversion = \"0.1.0\"\nedition = \"2027\"\n")
        .unwrap();
    let tests = work.join("recorded.dovy");
    let run = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["migrate", "profile", "--from", "python", "--out"])
        .arg(work.join("profile.json"))
        .arg("--tests")
        .arg(&tests)
        .arg("app.py")
        .current_dir(&dir)
        .env("DOVY_PYTHON", &python)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    if stderr.contains("3.12 or newer") {
        eprintln!("skipped: {stderr}");
        return;
    }
    assert!(run.status.success(), "{stderr}");
    assert!(stderr.contains("wrote 15 recorded tests"), "{stderr}");
    let recorded = std::fs::read_to_string(&tests).unwrap();
    let translation = std::fs::read_to_string(dir.join("app.dovy")).unwrap();
    std::fs::write(work.join("src/main.dovy"), format!("{translation}\n{recorded}")).unwrap();
    let test =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("test").current_dir(&work).env("NO_COLOR", "1").output().unwrap();
    let report = format!("{}{}", String::from_utf8_lossy(&test.stdout), String::from_utf8_lossy(&test.stderr));
    assert!(test.status.success() && report.contains("15 passed"), "{report}");
    let _ = std::fs::remove_dir_all(&work);
}

/// `dovy migrate --from python` translates `tests/porting/migrate/shop.py`
/// unit by unit, in dependency order, with `fake_model.py` playing the
/// model; the result compiles, passes the tests recorded from a run of the
/// original, and prints what it prints. `--dry-run` writes the prompts.
#[test]
fn migrating_python_translates_checks_and_compares() {
    let Some(python) = python() else {
        eprintln!("skipped: no Python 3");
        return;
    };
    let dir = repo().join("tests/porting/migrate");
    let work = std::env::temp_dir().join(format!("dovy-migrate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let dovy = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(args)
            .current_dir(&dir)
            .env("DOVY_PYTHON", &python)
            .env("NO_COLOR", "1")
            .output()
            .unwrap()
    };
    let path = |name: &str| work.join(name).to_string_lossy().into_owned();
    let profile = dovy(&[
        "migrate",
        "profile",
        "--from",
        "python",
        "--out",
        &path("types.json"),
        "--tests",
        &path("recorded.dovy"),
        "shop.py",
    ]);
    let stderr = String::from_utf8_lossy(&profile.stderr).into_owned();
    if stderr.contains("3.12 or newer") {
        eprintln!("skipped: {stderr}");
        return;
    }
    assert!(profile.status.success(), "{stderr}");
    let model = format!("\"{}\" -I fake_model.py", python);
    let run = dovy(&[
        "migrate",
        "--from",
        "python",
        "shop.py",
        "--out",
        &path("out"),
        "--model-command",
        &model,
        "--types",
        &path("types.json"),
        "--tests",
        &path("recorded.dovy"),
        "--compare",
    ]);
    let report = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    assert!(run.status.success(), "{report}");
    assert!(report.contains("the recorded tests pass; it prints what the original prints"), "{report}");
    let written = std::fs::read_to_string(work.join("out/migration-report.txt")).unwrap();
    assert!(written.contains("Recorded tests            10 of 10 passing"), "{written}");
    assert!(written.contains("Same output               yes"), "{written}");
    assert!(written.contains("Translation covered       ") && written.contains("% of lines ("), "{written}");
    assert!(written.contains("Lines executed            100.0 %"), "{written}");
    assert!(written.contains("Types   value 1   class 0   shared class 0"), "{written}");
    assert!(written.contains("Run time") && written.contains("Peak memory"), "{written}");
    let main = std::fs::read_to_string(work.join("out/src/main.dovy")).unwrap();
    assert!(main.starts_with("// Translated by `dovy migrate` from shop.py"), "{main}");
    // Each part's source map names the original from the project's directory (16.8).
    let map = main.lines().find(|l| l.starts_with("// ") && l.contains("shop.py:")).unwrap();
    let original = map[3..].rsplit_once(':').unwrap().0;
    assert!(work.join("out").join(original).is_file(), "{map}");
    assert!(main.find("priceWithTax").unwrap() < main.find("fun total").unwrap(), "{main}");
    // A first answer that does not compile, one that computes something
    // else and ones that depart from the analyses of 16.3 (a value written
    // as a class, a nullable parameter without `?`) are translated again
    // with their failure.
    let retry = |retries: &str, out: &str| {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["migrate", "--from", "python", "shop.py", "--model-command", &model, "--retries", retries])
            .args(["--out", &path(out), "--tests", &path("recorded.dovy")])
            .current_dir(&dir)
            .env("DOVY_PYTHON", &python)
            .env("NO_COLOR", "1")
            .env("FAKE_BREAK", "total")
            .env("FAKE_WRONG", "price_with_tax")
            .env("FAKE_DEPART", "Item,label")
            .output()
            .unwrap()
    };
    let fixed = retry("2", "fixed");
    let report = String::from_utf8_lossy(&fixed.stderr).into_owned();
    assert!(fixed.status.success(), "{report}");
    assert!(
        report.contains("(function total) again") && report.contains("(function price_with_tax) again"),
        "{report}"
    );
    let given_up = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["migrate", "--from", "python", "shop.py", "--model-command", &model, "--retries", "0"])
        .args(["--out", &path("departed")])
        .current_dir(&dir)
        .env("DOVY_PYTHON", &python)
        .env("NO_COLOR", "1")
        .env("FAKE_DEPART", "Item")
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&given_up.stderr).into_owned();
    assert!(!given_up.status.success(), "{report}");
    assert!(
        report.contains("Item: the translation departs from the analyses: `Item` is a frozen dataclass"),
        "{report}"
    );
    assert!(report.contains("departs from the analyses (above)"), "{report}");
    // Without retries the two failing functions stay in Python, called over
    // the bridge, and the report lists them; `--strict` fails instead.
    let bridged = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["migrate", "--from", "python", "shop.py", "--model-command", &model, "--retries", "0"])
        .args(["--out", &path("bridged"), "--tests", &path("recorded.dovy"), "--types", &path("types.json")])
        .arg("--compare")
        .current_dir(&dir)
        .env("DOVY_PYTHON", &python)
        .env("NO_COLOR", "1")
        .env("FAKE_BREAK", "total")
        .env("FAKE_WRONG", "price_with_tax")
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&bridged.stderr).into_owned();
    assert!(bridged.status.success(), "{report}");
    assert!(report.contains("keeping shop.py:20 (function total) in Python"), "{report}");
    let written = std::fs::read_to_string(work.join("bridged/migration-report.txt")).unwrap();
    assert!(written.contains("Left on the Python bridge 28.6 %    (price_with_tax, total)"), "{written}");
    let main = std::fs::read_to_string(work.join("bridged/src/main.dovy")).unwrap();
    assert!(main.contains("internal fun total(prices: List<f64>): f64 = shopOriginal.total(prices) as f64"), "{main}");
    assert!(work.join("bridged/python/shop_original.py").is_file());
    let given_up = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["migrate", "--from", "python", "shop.py", "--model-command", &model, "--retries", "0", "--strict"])
        .args(["--out", &path("given-up"), "--tests", &path("recorded.dovy")])
        .current_dir(&dir)
        .env("DOVY_PYTHON", &python)
        .env("NO_COLOR", "1")
        .env("FAKE_BREAK", "total")
        .output()
        .unwrap();
    assert!(!given_up.status.success());
    assert!(String::from_utf8_lossy(&given_up.stderr).contains("does not compile"));
    let dry = dovy(&[
        "migrate",
        "--from",
        "python",
        "shop.py",
        "--out",
        &path("dry"),
        "--dry-run",
        "--types",
        &path("types.json"),
    ]);
    assert!(dry.status.success(), "{}", String::from_utf8_lossy(&dry.stderr));
    let prompts = listed(&work.join("dry/prompts"), |_| true);
    assert_eq!(
        prompts,
        [
            "001-Item.txt",
            "002-price_with_tax.txt",
            "003-total.txt",
            "004-describe.txt",
            "005-label.txt",
            "006-restock.txt",
            "007-module.txt"
        ]
    );
    let describe = std::fs::read_to_string(work.join("dry/prompts/004-describe.txt")).unwrap();
    assert!(describe.contains("fun describe(name: String, prices: List<f64>): String"), "{describe}");
    let label = std::fs::read_to_string(work.join("dry/prompts/005-label.txt")).unwrap();
    assert!(label.contains("- `code` defaults to None: its type is nullable (`T?`)."), "{label}");
    let restock = std::fs::read_to_string(work.join("dry/prompts/006-restock.txt")).unwrap();
    assert!(restock.contains("- `stock` is changed in place (line 35)"), "{restock}");
    let _ = std::fs::remove_dir_all(&work);
}

/// The analyses of 16.3 read `tests/porting/migrate/analyses.py` with
/// Python's `ast` and find, per unit, what the translation must keep.
#[test]
fn the_python_analyses_find_the_facts_of_16_3() {
    let Some(python) = python() else {
        eprintln!("skipped: no Python 3");
        return;
    };
    let out = Command::new(&python)
        .arg("-I")
        .arg(repo().join("crates/dovy_cli/src/py_units.py"))
        .arg(repo().join("tests/porting/migrate/analyses.py"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let facts: Vec<String> = json["files"][0]["units"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| {
            let found: Vec<String> = u["facts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| match f["name"].as_str() {
                    Some(n) => format!("{} {n}", f["check"].as_str().unwrap()),
                    None => f["check"].as_str().unwrap().to_string(),
                })
                .collect();
            format!("{}: {}", u["name"].as_str().unwrap(), found.join(", "))
        })
        .collect();
    assert_eq!(
        facts,
        [
            "Point: value",
            "Counter: shared",
            "Account: class, raises ValueError",
            "find: nullable default",
            "parse: raises KeyError",
            "factorial: grows r",
            "square: ",
            "tag: inout tags",
            "tagged: ",
            "Basket: aliased items, class",
            "<module>: ",
        ]
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("It raises `ValueError` (line 33), which the program catches"), "{text}");
    assert!(text.contains("It raises `KeyError` (line 46), which nothing catches"), "{text}");
}

/// `dovy migrate checks` (19.13): the checks of JUnit, AssertJ, Hamcrest and
/// Truth become Dovy's, which pass against the same program in Dovy; what has
/// no form is left as a comment, with its line.
#[test]
fn the_checks_of_java_tests_are_translated() {
    let java = repo().join("tests/porting/java");
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("shop");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("dovy.toml"), "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::copy(java.join("shop.dovy"), project.join("src/main.dovy")).unwrap();
    let dovy = |at: &Path, args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).current_dir(at).output().unwrap();
        let (text, errors) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        (out.status.success(), format!("{text}{errors}").replace("\r\n", "\n"))
    };
    let read = |p: &Path| std::fs::read_to_string(p).unwrap().replace("\r\n", "\n");
    let tests = project.join("src/shop_test.dovy");
    let (_, said) =
        dovy(&java, &["migrate", "checks", "CartTest.java", "TruthTest.java", "--out", tests.to_str().unwrap()]);
    assert_eq!(said, "48 of 48 checks translated; 0 other statements left in comments\n");
    assert_eq!(read(&tests), read(&java.join("shop_test.dovy")));
    let (passed, said) = dovy(&project, &["test"]);
    assert!(passed && said.contains("6 passed, 0 failed"), "{said}");

    let (_, said) = dovy(&java, &["migrate", "checks", "LeftTest.java", "OddTest.java"]);
    let summary = "17 of 24 checks translated; 22 other statements left in comments\n";
    assert_eq!(said, format!("{}{summary}", read(&java.join("left.expected"))));
    assert_eq!(dovy(&java, &["migrate", "checks", "None.java"]).0, false);
}

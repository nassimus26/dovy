// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `object(instance)` (chapter 21.3): a dev build keeps each function's
//! machine code, and the next build reuses every function whose code
//! would come out the same, with stack traces still pointing at the
//! current lines.

use std::path::Path;
use std::process::{Command, Output};

const PROGRAM: &str = "fun check(n: Int): Int {
    require(n < 10, \"too big: $n\")
    return n * 2
}

fun twice(n: Int): Int = n + n

fun main() {
    print(check(3))
    print(twice(4))
    print(check(30))
}
";

fn build(dir: &Path) -> (String, Output) {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "t.dovy"])
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_CACHE_STATS", "1")
        // Every build runs, so that the object cache is what is measured.
        .env("DOVY_FINGERPRINT", "0")
        .env("DOVY_MIXED", "0")
        .output()
        .expect("dovy runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stats = String::from_utf8_lossy(&out.stderr).lines().find(|l| l.starts_with("cache:")).unwrap().to_string();
    let run = Command::new(dir.join("t")).output().unwrap();
    (stats, run)
}

/// `(reused, compiled)` from the build's line.
fn counts(stats: &str) -> (usize, usize) {
    let n: Vec<usize> = stats.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    (n[0], n[1])
}

#[test]
fn unchanged_functions_are_reused() {
    let dir = std::env::temp_dir().join(format!("dovy-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), PROGRAM).unwrap();

    let (first, run) = build(&dir);
    let (_, compiled) = counts(&first);
    assert!(compiled > 0, "{first}");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "6\n8\n");

    // Nothing changed: nothing is compiled.
    let (again, _) = build(&dir);
    assert_eq!(counts(&again).1, 0, "{again}");

    // Lines moved: the code is the same, the trace says the new lines.
    std::fs::write(dir.join("t.dovy"), format!("// moved\n\n{PROGRAM}")).unwrap();
    let (moved, run) = build(&dir);
    assert_eq!(counts(&moved).1, 0, "{moved}");
    let trace = String::from_utf8_lossy(&run.stderr);
    assert!(trace.contains("at check  t.dovy:4") && trace.contains("at main   t.dovy:13"), "{trace}");

    // One body changed: that function alone is compiled.
    std::fs::write(dir.join("t.dovy"), PROGRAM.replace("n + n", "n + n + 1")).unwrap();
    let (edited, run) = build(&dir);
    assert_eq!(counts(&edited).1, 1, "{edited}");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "6\n9\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The whole-build fingerprint (21.3): a build whose inputs are all
/// unchanged is skipped, and a change to a source or an embedded file is
/// built.
#[test]
fn unchanged_builds_are_skipped() {
    let dir = std::env::temp_dir().join(format!("dovy-fingerprint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("data.txt"), "one").unwrap();
    std::fs::write(dir.join("t.dovy"), "fun main() {\n    print(embed(\"data.txt\"))\n}\n").unwrap();
    let run = || {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "t.dovy"])
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .env("DOVY_CACHE_STATS", "1")
            .env("DOVY_MIXED", "0")
            .output()
            .expect("dovy runs");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let built = String::from_utf8_lossy(&out.stderr).lines().any(|l| l.starts_with("cache:"));
        let ran = Command::new(dir.join("t")).output().unwrap();
        (built, String::from_utf8_lossy(&ran.stdout).into_owned())
    };
    assert_eq!(run(), (true, "one\n".to_string()));
    // Nothing changed: the build is skipped.
    assert_eq!(run(), (false, "one\n".to_string()));
    // The embedded file changed.
    std::fs::write(dir.join("data.txt"), "two").unwrap();
    assert_eq!(run(), (true, "two\n".to_string()));
    assert_eq!(run(), (false, "two\n".to_string()));
    // The source changed.
    std::fs::write(dir.join("t.dovy"), "fun main() {\n    print(embed(\"data.txt\") + \"!\")\n}\n").unwrap();
    assert_eq!(run(), (true, "two!\n".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The profile is part of what a build is made from (24.3, 24.4): `dovy
/// run --profile dev` after `--profile prod` builds again, and plain
/// `dovy run` is in `dev`, at build time and in the program.
#[test]
fn a_change_of_profile_builds_again() {
    let dir = std::env::temp_dir().join(format!("dovy-profile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("t.dovy"),
        "import os\n\ntrait Mailer {\n    fun name(): String\n}\n\n@Component(profile = \"dev\")\nclass Console() : Mailer {\n    pub fun name(): String = \"console\"\n}\n\n@Component(profile = \"prod\")\nclass Smtp() : Mailer {\n    pub fun name(): String = \"smtp\"\n}\n\n@Component\nclass App(mailer: any Mailer) {\n    pub fun name(): String = mailer.name()\n}\n\nfun main() {\n    let app = wire<App>()\n    print(\"${app.name()} ${os.env(\"DOVY_PROFILE\") ?? \"none\"}\")\n}\n",
    )
    .unwrap();
    let run = |profile: Option<&str>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_dovy"));
        cmd.args(["run", "t.dovy"]);
        if let Some(p) = profile {
            cmd.args(["--profile", p]);
        }
        let out = cmd.current_dir(&dir).env("NO_COLOR", "1").env_remove("DOVY_PROFILE").output().expect("dovy runs");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert_eq!(run(Some("prod")), "smtp prod\n");
    assert_eq!(run(Some("dev")), "console dev\n");
    assert_eq!(run(Some("prod")), "smtp prod\n");
    assert_eq!(run(None), "console dev\n");
    let _ = std::fs::remove_dir_all(&dir);
}

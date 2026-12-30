// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check` on a folder of scripts (31.7): its `script.toml` names the
//! host's API file, and every script is checked against it as the full
//! engine checks one.

use std::process::Command;

const API: &str = "// script: crm 2\n\npub value Deal(pub id: String, pub amount: Int)\npub enum Stage { Lead, Won }\n\npub trait crm {\n    /// The deal, or null.\n    fun deal(id: String): Deal?\n    fun tag(id: String, label: String)\n}\n";

fn check(dir: &std::path::Path) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("check").arg(dir).output().expect("runs dovy");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_script_folder_is_checked_against_its_api_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("crm-v2.dovyi"), API).unwrap();
    std::fs::write(dir.path().join("script.toml"), "[script]\napi = \"crm-v2.dovyi\"\nallow = [\"text\"]\n").unwrap();
    std::fs::write(
        dir.path().join("good.dovy"),
        "import crm\nfun onDeal(id: String): Int {\n    let d = crm.deal(id) ?? return 0\n    crm.tag(d.id, \"seen\")\n    return d.amount\n}\n",
    )
    .unwrap();
    let (ok, out, err) = check(dir.path());
    assert!(ok, "{out}{err}");
    assert_eq!(out.trim(), "1 script checked against crm-v2.dovyi");

    std::fs::write(
        dir.path().join("bad.dovy"),
        "import crm\nimport os\nfun onDeal(id: String): Int {\n    crm.tag(id)\n    return 0\n}\n",
    )
    .unwrap();
    let (ok, _, err) = check(dir.path());
    assert!(!ok);
    assert!(err.contains("bad.dovy:2:1"), "{err}");
    assert!(err.contains("a script cannot import `os`"), "{err}");

    std::fs::write(
        dir.path().join("bad.dovy"),
        "import crm\nfun onDeal(id: String): Int {\n    crm.tag(id)\n    return crm.deals(id).amount\n}\n",
    )
    .unwrap();
    let (ok, _, err) = check(dir.path());
    assert!(!ok);
    assert!(err.contains("missing argument `label` for `crm.tag`"), "{err}");
    assert!(err.contains("did you mean `deal`?"), "{err}");
    assert!(!err.contains("good.dovy"), "{err}");

    // A path computed when the script runs is not an import.
    std::fs::write(dir.path().join("bad.dovy"), "import crm\nlet x = \"a.dovy\"\nimport \"lib/\" + x\n").unwrap();
    let (ok, _, err) = check(dir.path());
    assert!(!ok);
    assert!(err.contains("an import names a package, or a file of the site written out in quotes"), "{err}");
    assert!(!err.contains("does not allow ``"), "{err}");
}

const RULE: &str = "import crm\nimport text\nimport \"lib/words.dovy\"\n\nfun onDeal(id: String): String {\n    let d = crm.deal(id) ?? return \"none\"\n    if d.amount > 100 {\n        crm.tag(d.id, \"big\")\n    }\n    return \"${label(d.amount)} ${text.slug(\"A b\")}\"\n}\n\ntest \"a big deal is tagged\" {\n    assert onDeal(\"d1\") == \"900 euros a-b\"\n    assert onDeal(\"none\") == \"none\"\n}\n\nprint(onDeal(\"d1\"))\n";

const STUBS: &str = "shared class Stubs(): crm {\n    var tags: List<String> = []\n\n    fun deal(id: String): Deal? = if id == \"none\" { null } else { Deal(id, 900) }\n\n    @ParksLocked\n    fun tag(id: String, label: String) {\n        tags.add(\"$id $label\")\n        print(\"tagged $id $label\")\n    }\n}\n";

/// `dovy ARGS` in `dir`: whether it succeeded, and what it printed.
fn dovy(dir: &std::path::Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).current_dir(dir).output().expect("runs dovy");
    // What a debug build of the compiler says of its own check.
    let errors = String::from_utf8_lossy(&out.stderr);
    let errors = errors.split_inclusive('\n').filter(|l| !l.starts_with("warning: the MIR verifier stopped after "));
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &errors.collect::<String>())
}

#[test]
fn a_script_runs_and_is_tested_with_stubs_of_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    std::fs::create_dir(dir.join("lib")).unwrap();
    write("crm-v2.dovyi", API);
    write("lib/words.dovy", "import text\n\nfun label(n: Int): String = text.format(\"%d euros\", n)\n");
    write("rule.dovy", RULE);

    // Without `script.toml`, the API file is named on the command line.
    // Without stubs, a script that calls the host says so.
    let (ok, out) = dovy(dir, &["run", "--api", "crm-v2.dovyi", "rule.dovy"]);
    assert!(!ok && out.contains("stubs.dovy"), "{out}");

    write("stubs.dovy", STUBS);
    let (ok, out) = dovy(dir, &["run", "--api", "crm-v2.dovyi", "rule.dovy"]);
    assert!(ok, "{out}");
    assert_eq!(out, "tagged d1 big\n900 euros a-b\n");

    write("script.toml", "[script]\napi = \"crm-v2.dovyi\"\nallow = [\"text\"]\n");
    let (ok, out) = dovy(dir, &["run", "rule.dovy"]);
    assert!(ok, "{out}");
    assert_eq!(out, "tagged d1 big\n900 euros a-b\n");
    let (ok, out) = dovy(dir, &["test"]);
    assert!(ok && out.contains("1 passed, 0 failed"), "{out}");

    write("rule.dovy", &RULE.replace("== \"none\"", "== \"nothing\""));
    let (ok, out) = dovy(dir, &["test"]);
    assert!(!ok && out.contains("0 passed, 1 failed"), "{out}");
    assert!(out.contains("rule.dovy:15"), "{out}");

    // What the sandbox refuses, these commands refuse too.
    write("rule.dovy", "import os\ntest \"home\" {\n    assert os.env(\"HOME\") == null\n}\n");
    for command in [&["run", "rule.dovy"][..], &["test"]] {
        let (ok, out) = dovy(dir, command);
        assert!(!ok && out.contains("a script cannot import `os`"), "{out}");
    }
}

/// A trait the functions of an API file name is a handle (31.3): scripts call
/// it, and `stubs.dovy` answers with a class of its own.
#[test]
fn a_folder_of_scripts_has_the_handles_of_its_host() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write(
        "drive.dovyi",
        "// script: drive 1\n\npub trait drive {\n    fun root(): Folder\n    fun open(path: String): Result<Folder, String>\n}\n\n/// A folder.\npub trait Folder {\n    fun name(): String\n    fun child(name: String): Folder?\n    fun sizes(): List<Int>\n    fun moveInto(other: Folder)\n}\n",
    );
    write("script.toml", "[script]\napi = \"drive.dovyi\"\n");
    write(
        "a.dovy",
        "import drive\n\nfun shown(f: Folder): String = \"${f.name()} ${f.sizes()}\"\n\nfun go(): String {\n    let docs = drive.root().child(\"docs\") ?? return \"none\"\n    docs.moveInto(drive.root())\n    return shown(docs)\n}\n\ntest \"goes\" {\n    assert go() == \"docs []\"\n}\n\nprint(go())\n",
    );
    let (ok, out, err) = check(dir);
    assert!(ok, "{out}{err}");
    write(
        "stubs.dovy",
        "class Made(let label: String) : Folder {\n    var all: List<Int> = [1, 2]\n    fun name(): String = label\n    fun child(name: String): Folder? = Folder(Made(name))\n    fun sizes(): List<Int> = all\n    fun moveInto(other: Folder) {\n        print(\"into ${other.name()}\")\n        all = []\n    }\n}\n\nshared class Stubs() : drive {\n    fun root(): Folder = Folder(Made(\"root\"))\n    fun open(path: String): Result<Folder, String> = Err(\"no $path\")\n}\n",
    );
    let (ok, out) = dovy(dir, &["run", "a.dovy"]);
    assert!(ok, "{out}");
    assert_eq!(out, "into root\ndocs []\n");
    let (ok, out) = dovy(dir, &["test"]);
    assert!(ok && out.contains("1 passed, 0 failed"), "{out}");
    let (ok, out) = dovy(dir, &["build", "--script", "a.dovy"]);
    assert!(ok && dir.join("a.built").exists(), "{out}");
    write("a.dovy", "import drive\n\nfun go(): Int = drive.root().size()\n");
    let (ok, _, err) = check(dir);
    assert!(!ok && err.contains("a.dovy:3"), "{err}");
}

/// The worker gives up what scripts never need (31.5): on Linux, starting
/// programs and opening sockets are refused by seccomp, and where the
/// kernel has Landlock, writing outside the worker's folder too.
#[cfg(target_os = "linux")]
#[test]
fn the_script_worker_is_confined() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("script-worker")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("runs the worker");
    let request = format!("{{\"op\":\"confinement\",\"outside\":{:?}}}\n", outside.display().to_string());
    child.stdin.take().unwrap().write_all(request.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let answer: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&out.stdout).lines().next().unwrap()).unwrap();
    assert_eq!(answer["read"], true, "{answer}");
    if answer["seccomp"] == true {
        assert_eq!(answer["exec"], true, "{answer}");
        assert_eq!(answer["socket"], true, "{answer}");
    }
    if answer["landlock"] == true {
        assert_eq!(answer["write"], true, "{answer}");
        assert!(!outside.exists());
    }
}

/// An API whose functions take and give values of any type, as the ones of
/// `dovy serve` do, and a script built from the folder that a program loads
/// with no compiler beside it (31.8).
#[test]
fn a_script_is_built_and_loaded_without_a_compiler() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("rules");
    std::fs::create_dir_all(rules.join("lib")).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    write(
        "rules/crm-v2.dovyi",
        "// The `crm` API.\n// script: crm 2\n\npub enum Stage { Won, Lost(why: String, days: Int) }\npub value Deal(pub id: String, pub amount: Int, pub stage: Stage)\n\n/// What rules may do.\npub trait crm {\n    /// The deal, or null.\n    fun deal(id: String): Deal?\n    fun tag(id: String, label: Any?)\n    fun pick(all: List<Any?>): List<Map<String, Any?>>\n}\n",
    );
    write("rules/script.toml", "[script]\napi = \"crm-v2.dovyi\"\nallow = [\"text\"]\n");
    write("rules/lib/size.dovy", "fun big(n: Int): Bool = n > 50\n");
    write(
        "rules/big.dovy",
        "import crm\nimport text\nimport \"lib/size.dovy\"\n\nfun onDeal(id: String): String {\n    let d = crm.deal(id) ?? return \"none\"\n    if big(d.amount) {\n        crm.tag(d.id, text.slug(\"Very Big\"))\n    }\n    return \"${d.stage} ${crm.pick([1, \"a\", null]).count}\"\n}\n",
    );
    let (ok, out, err) = check(&rules);
    assert!(ok && err.is_empty(), "{out}{err}");
    let dovy = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).current_dir(dir.path()).output().unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (out.status.success(), text(&out.stdout), text(&out.stderr))
    };
    let (ok, _, err) = dovy(&["build", "--script", "rules/big.dovy"]);
    assert!(ok, "{err}");
    assert!(err.contains("Built rules/big.built"), "{err}");
    write(
        "host.dovy",
        "import script.{ScriptHost, ScriptApi, ScriptValue, Allow}\n\nfun main() {\n    let api = ScriptApi(\"crm\", version = 2)\n        .enumType(\"Stage\", [\"Won\", \"Lost(why: String, days: Int)\"])\n        .record(\"Deal\", [\"id: String\", \"amount: Int\", \"stage: Stage\"])\n        .function(\"deal\", [\"id: String\"], \"Deal?\") { c -> Ok(ScriptValue.record(\"Deal\", [\"id\": c.args[0], \"amount\": ScriptValue.int(70), \"stage\": ScriptValue.variant(\"Stage\", \"Won\")])) }\n        .function(\"tag\", [\"id: String\", \"label: Any?\"]) { c ->\n            print(\"tag ${c.args[1].show()}\")\n            Ok(ScriptValue.Null)\n        }\n        .function(\"pick\", [\"all: List<Any?>\"], \"List<Map<String, Any?>>\") { c -> Ok(c.args[0]) }\n    let host = ScriptHost(api = api, allow = Allow(packages = [\"text\"]), sources = false, dovy = \"/no/such/program\")\n    match host.load(\"rules/big.built\") {\n        Ok(s)  -> print(s.call(\"onDeal\", [ScriptValue.text(\"a\")]).ok()?.show() ?? \"failed\")\n        Err(e) -> print(e.message)\n    }\n}\n"
            .replace("Ok(c.args[0]) }\n    let host", "Ok(ScriptValue.list([ScriptValue.map([\"n\": ScriptValue.int((c.args[0].asList() ?? []).count)])])) }\n    let host")
            .as_str(),
    );
    let (ok, out, err) = dovy(&["run", "host.dovy"]);
    assert!(ok, "{err}");
    assert_eq!(out, "tag very-big\nWon 1\n", "{err}");
    // The same script gives the same file, with nothing of the process that
    // made it, nor of the length of its temporary folder's name.
    let first = std::fs::read(rules.join("big.built")).unwrap();
    let longer = dir.path().join("a-longer-temporary-folder");
    std::fs::create_dir(&longer).unwrap();
    // Through a link, as macOS gives its temporary folder.
    #[cfg(unix)]
    let longer = {
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&longer, &link).unwrap();
        link
    };
    let again = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--script", "rules/big.dovy", "-o", "again.built"])
        .current_dir(dir.path())
        .env("TMPDIR", &longer)
        .output()
        .unwrap();
    assert!(again.status.success(), "{}", String::from_utf8_lossy(&again.stderr));
    assert!(first == std::fs::read(dir.path().join("again.built")).unwrap());
    assert!(!String::from_utf8_lossy(&first).contains("/dovy-script-"));
    // In a folder with no `script.toml`.
    write("alone.dovy", "fun f(): Int = 1\n");
    let (ok, _, err) = dovy(&["build", "--script", "alone.dovy"]);
    assert!(ok, "{err}");
    write("alone.dovy", "import crm\nfun f(): String = \"${crm.deal(\"a\")}\"\n");
    let (ok, _, err) = dovy(&["build", "--script", "alone.dovy"]);
    assert!(!ok && err.contains("with `--api FILE`"), "{err}");
    let (ok, _, err) = dovy(&["build", "--script", "alone.dovy", "--api", "rules/crm-v2.dovyi"]);
    assert!(ok, "{err}");
    write("rules/big.dovy", "import crm\nfun f(): Int = crm.deals()\n");
    let (ok, _, err) = dovy(&["build", "--script", "rules/big.dovy", "-o", "x.built"]);
    assert!(!ok && err.contains("rules/big.dovy:2"), "{err}");
    assert!(!dir.path().join("x.built").exists());
}

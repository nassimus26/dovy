// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check` on configuration files (chapter 24.3) whose settings hold
//! tables: a variant with values, the items of a list, the entries of a
//! map and a `JsonValue`; and the secrets written in plain text in them.
//! Runs with the compiler written in Dovy when `DOVY_RECORDER` names it as
//! the test is built.

use std::path::Path;
use std::process::Command;

const PROGRAM: &str = r#"import config
import json.{JsonValue}

value Pool(url: String, @Hidden password: String)

value Wrapped(@Hidden text: String)

enum Store {
    Local
    Remote(host: String, at: Pool)
}

@Derive(Config)
value Settings(
    store: Store = Store.Local,
    stores: List<Store> = [],
    all: List<Pool> = [],
    pools: Map<String, Pool> = [:],
    extra: JsonValue = JsonValue.Null,
    names: List<String> = [],
    wrapped: Wrapped? = null,
    @Hidden keys: Map<String, String> = [:],
    @Hidden words: List<String> = [],
)

fun main() {
    match config.load<Settings>() {
        Ok(s) -> print("${s.stores.count} ${s.all.count} ${s.pools.count} ${s.names.count}")
        Err(e) -> print(e)
    }
}
"#;

const TOML: &str = r#"stores = ["Local", { Remote = { host = "x", at = { url = "u", password = "p1" } } }]
wrapped = "p5"
words = ["p6", "${env:HOME}"]
names = ["a", "b"]

[store.remote]
host = "h"
at = { url = "c", password = "p2" }

[[all]]
url = "a"
password = "p3"

[[all]]
url = "b"
password = "${env:HOME}"

[pools.main]
url = "b"
password = "p4"

[extra]
a = { b = 1 }

[keys]
k = "p7"
"#;

const YAML: &str = r#"stores:
  - Local
  - Remote:
      host: x
      at:
        url: u
        password: p1
store:
  Remote:
    host: h
    at:
      url: c
      password: p2
all:
- url: a
  password: p3
- password: "${env:HOME}"
  url: b
pools:
  main:
    url: b
    password: p4
names: [a, b]
extra:
  a:
    b: 1
keys:
  k: p7
words:
  - p6
wrapped: p5
"#;

const JSON: &str = r#"{"stores": ["Local", {"Remote": {"host": "x", "at": {"url": "u", "password": "p1"}}}],
"store": {"Remote": {"host": "h", "at": {"url": "c", "password": "p2"}}},
"all": [{"url": "a", "password": "p3"}, {"url": "b", "password": "${env:HOME}"}],
"pools": {"main": {"url": "b", "password": "p4"}},
"names": ["a", "b"], "extra": {"a": {"b": 1}},
"keys": {"k": "p7"}, "words": ["p6"], "wrapped": "p5"}
"#;

fn dovy(dir: &Path, words: &[&str]) -> (bool, String) {
    let out = Command::new(option_env!("DOVY_RECORDER").unwrap_or(env!("CARGO_BIN_EXE_dovy")))
        .args(words)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_VERIFY_MIR", "0")
        .env("HOME", dir)
        .output()
        .expect("dovy starts");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text.replace("\r\n", "\n"))
}

fn said<'a>(text: &'a str, kind: &str) -> Vec<&'a str> {
    let mut out: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix(kind)).collect();
    out.sort_unstable();
    out
}

#[test]
fn settings_that_hold_tables_are_checked() {
    let dir = std::env::temp_dir().join(format!("dovy-config-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["src", "config"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("dovy.toml"), "[package]\nname = \"held\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(dir.join("src/main.dovy"), PROGRAM).unwrap();
    for (name, text) in [("app.toml", TOML), ("app.yaml", YAML), ("app.json", JSON)] {
        let file = dir.join("config").join(name);
        std::fs::write(&file, text).unwrap();
        let (ok, out) = dovy(&dir, &["check"]);
        assert!(ok, "{name}: {out}");
        assert_eq!(said(&out, "error: "), Vec::<&str>::new(), "{name}: {out}");
        let variant = if name == "app.toml" { "remote" } else { "Remote" };
        let mut wanted: Vec<String> = [
            "all.password",
            "keys.k",
            "pools.main.password",
            &format!("store.{variant}.at.password"),
            "stores.Remote.at.password",
            "words",
            "wrapped",
        ]
        .iter()
        .map(|k| format!("`{k}` is a secret (`@Hidden`), written here in plain text"))
        .collect();
        wanted.sort_unstable();
        assert_eq!(said(&out, "warning: "), wanted, "{name}: {out}");
        assert!(out.contains("\"${env:APP_POOLS_MAIN_PASSWORD}\""), "{name}: {out}");
        // What the check accepts, the program reads.
        let (ok, out) = dovy(&dir, &["run"]);
        assert!(ok && out.lines().any(|l| l == "2 2 1 2"), "{name}: {out}");
        std::fs::remove_file(&file).unwrap();
    }

    // `[subscribers]` is of the compiler (`@Published(to = [...])`), whatever
    // configuration types the program has.
    let file = dir.join("config/app.toml");
    std::fs::write(&file, "[subscribers.sync]\npassword = \"${env:SYNC}\"\n").unwrap();
    let (ok, out) = dovy(&dir, &["check"]);
    assert!(ok && said(&out, "error: ").is_empty(), "{out}");
    std::fs::remove_file(&file).unwrap();

    std::fs::write(
        dir.join("config/app.json"),
        r#"{"store": "Remote", "stores": [{"Local": {}}], "names": [{"a": 1}]}"#,
    )
    .unwrap();
    let (ok, out) = dovy(&dir, &["check"]);
    assert!(!ok, "{out}");
    for wrong in [
        "`Remote` holds values: it is written as a table of one key, `Remote`",
        "`stores` has no variant `Local` that holds values: `Remote`",
        "`names` is a list of strings, so it has no key `a`",
    ] {
        assert!(said(&out, "error: ").contains(&wrong), "no error `{wrong}` in\n{out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

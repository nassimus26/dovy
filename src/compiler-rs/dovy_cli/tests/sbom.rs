// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The bill of materials, provenance and signatures of chapter 18.12.

use std::path::Path;
use std::process::{Command, Output};

fn dovy(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env_remove("SOURCE_DATE_EPOCH")
        .output()
        .expect("dovy runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (path, content) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }
}

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// An application with two path dependencies, one of which it never
/// calls.
fn project(t: &Path) -> std::path::PathBuf {
    write_tree(
        &t.join("util"),
        &[
            ("dovy.toml", "[package]\nname = \"util\"\nversion = \"0.3.1\"\nlicense = \"MIT\"\n"),
            ("src/lib.dovy", "pub fun twice(x: Int): Int = x * 2\n"),
        ],
    );
    write_tree(
        &t.join("unused"),
        &[
            ("dovy.toml", "[package]\nname = \"unused\"\nversion = \"1.0.0\"\n"),
            ("src/lib.dovy", "pub fun nothing(): Int = 0\n"),
        ],
    );
    let app = t.join("app");
    write_tree(
        &app,
        &[
            (
                "dovy.toml",
                "[package]\nname = \"app\"\nversion = \"2.0.0\"\nlicense = \"Apache-2.0\"\n\n[dependencies]\nutil = { path = \"../util\" }\nunused = { path = \"../unused\" }\n",
            ),
            ("src/main.dovy", "import util.twice\n\nfun main() {\n    print(twice(21))\n}\n"),
        ],
    );
    app
}

#[test]
fn builds_list_what_they_contain_and_are_signed() {
    let tmp = tempfile::tempdir().unwrap();
    let app = project(tmp.path());
    let out = dovy(&app, &["build", "--sbom", "--provenance"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let exe = app.join(if cfg!(windows) { "target/dev/app.exe" } else { "target/dev/app" });
    let sbom_path = std::path::PathBuf::from(format!("{}.sbom.json", exe.display()));
    let prov_path = std::path::PathBuf::from(format!("{}.provenance.json", exe.display()));
    let bom = json(&sbom_path);
    assert_eq!(bom["bomFormat"], "CycloneDX");
    assert_eq!(bom["specVersion"], "1.6");
    assert!(bom["serialNumber"].as_str().unwrap().starts_with("urn:uuid:"));
    // No clock without SOURCE_DATE_EPOCH.
    assert!(bom["metadata"].get("timestamp").is_none());
    let root = &bom["metadata"]["component"];
    assert_eq!(root["name"], "app");
    assert_eq!(root["version"], "2.0.0");
    assert_eq!(root["licenses"][0]["expression"], "Apache-2.0");
    let exe_hash = root["hashes"][0]["content"].as_str().unwrap().to_string();
    assert_eq!(exe_hash.len(), 64);
    let names: Vec<&str> = bom["components"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"util") && names.contains(&"dovy-std") && names.contains(&"dovy-runtime"), "{names:?}");
    // Only what is in the output.
    assert!(!names.contains(&"unused"), "{names:?}");
    let util = bom["components"].as_array().unwrap().iter().find(|c| c["name"] == "util").unwrap();
    assert_eq!(util["licenses"][0]["expression"], "MIT");
    let runtime = bom["components"].as_array().unwrap().iter().find(|c| c["name"] == "dovy-runtime").unwrap();
    assert!(runtime["properties"].as_array().unwrap().iter().any(|p| p["value"] == "core"), "{runtime}");
    let props = bom["metadata"]["properties"].as_array().unwrap();
    assert!(props.iter().any(|p| p["name"] == "dovy:mode" && p["value"] == "dev"));
    // The same build writes the same bill.
    // A dev build can link objects from a cache other tests are writing
    // to, so its bytes may differ under load; then only the program's hash
    // and the serial number made from it may change.
    let first = std::fs::read(&sbom_path).unwrap();
    let first_exe = std::fs::read(&exe).unwrap();
    let again = dovy(&app, &["build", "--sbom"]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    if std::fs::read(&exe).unwrap() == first_exe {
        assert_eq!(std::fs::read(&sbom_path).unwrap(), first);
    } else {
        let strip = |mut v: serde_json::Value| {
            v["metadata"]["component"].as_object_mut().unwrap().remove("hashes");
            v.as_object_mut().unwrap().remove("serialNumber");
            v
        };
        assert_eq!(strip(json(&sbom_path)), strip(serde_json::from_slice(&first).unwrap()));
    }

    // Provenance: an in-toto statement naming the output and the sources.
    let prov = json(&prov_path);
    assert_eq!(prov["_type"], "https://in-toto.io/Statement/v1");
    assert_eq!(prov["predicateType"], "https://slsa.dev/provenance/v1");
    assert_eq!(prov["subject"][0]["digest"]["sha256"], exe_hash.as_str());
    let deps = prov["predicate"]["buildDefinition"]["resolvedDependencies"].as_array().unwrap();
    assert!(deps.iter().any(|d| d["uri"] == "src/main.dovy"), "{deps:?}");
    assert!(deps.iter().any(|d| d["uri"] == "dovy.lock"), "{deps:?}");

    // `dovy sbom` prints it.
    let shown = dovy(&app, &["sbom", exe.to_str().unwrap()]);
    assert!(shown.status.success(), "{}", text(&shown.stderr));
    assert_eq!(shown.stdout, std::fs::read(&sbom_path).unwrap());

    // SPDX on request.
    let spdx = dovy(&app, &["build", "--sbom", "spdx"]);
    assert!(spdx.status.success(), "{}", text(&spdx.stderr));
    let doc = json(&sbom_path);
    assert_eq!(doc["spdxVersion"], "SPDX-2.3");
    assert!(doc["packages"].as_array().unwrap().iter().any(|p| p["name"] == "util"));

    // Signing: the three files together, checked with the public key.
    let key = tmp.path().join("release.key");
    let made = dovy(&app, &["sign", "--new-key", key.to_str().unwrap()]);
    assert!(made.status.success(), "{}", text(&made.stderr));
    let signed = dovy(&app, &["sign", exe.to_str().unwrap(), "--key", key.to_str().unwrap()]);
    assert!(signed.status.success(), "{}", text(&signed.stderr));
    let public = tmp.path().join("release.key.pub");
    let verified = dovy(&app, &["verify", exe.to_str().unwrap(), "--key", public.to_str().unwrap()]);
    assert!(verified.status.success(), "{}", text(&verified.stderr));
    assert!(text(&verified.stderr).contains("sbom.json") && text(&verified.stderr).contains("provenance.json"));
    // A changed provenance is caught.
    let mut changed = std::fs::read_to_string(&prov_path).unwrap();
    changed.push(' ');
    std::fs::write(&prov_path, changed).unwrap();
    let broken = dovy(&app, &["verify", exe.to_str().unwrap(), "--key", public.to_str().unwrap()]);
    assert!(!broken.status.success());
    assert!(text(&broken.stderr).contains("changed after it was signed"), "{}", text(&broken.stderr));
}

#[test]
fn release_builds_write_cyclonedx_and_dev_builds_do_not() {
    let tmp = tempfile::tempdir().unwrap();
    let app = project(tmp.path());
    let dev = dovy(&app, &["build"]);
    assert!(dev.status.success(), "{}", text(&dev.stderr));
    let name = if cfg!(windows) { "app.exe" } else { "app" };
    assert!(!app.join(format!("target/dev/{name}.sbom.json")).exists());
    let release = dovy(&app, &["build", "--release"]);
    assert!(release.status.success(), "{}", text(&release.stderr));
    let bom = json(&app.join(format!("target/release/{name}.sbom.json")));
    assert_eq!(bom["bomFormat"], "CycloneDX");
    let props = bom["metadata"]["properties"].as_array().unwrap();
    assert!(props.iter().any(|p| p["name"] == "dovy:mode" && p["value"] == "release"));
    let none = dovy(&app, &["build", "--release", "--sbom", "none", "-o", "plain"]);
    assert!(none.status.success(), "{}", text(&none.stderr));
    assert!(!app.join("plain.sbom.json").exists());
}

#[cfg(not(windows))]
#[test]
fn embed_sbom_stores_the_bill_inside_the_program() {
    let tmp = tempfile::tempdir().unwrap();
    let app = project(tmp.path());
    let manifest = app.join("dovy.toml");
    let before = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, format!("{before}\n[build]\nembed-sbom = true\n")).unwrap();
    let out = dovy(&app, &["build", "--sbom", "none"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let exe = app.join("target/dev/app");
    assert!(!app.join("target/dev/app.sbom.json").exists());
    // The program still runs, and `dovy sbom` reads the bill from inside it.
    let run = Command::new(&exe).output().unwrap();
    assert_eq!(text(&run.stdout).trim(), "42");
    let shown = dovy(&app, &["sbom", exe.to_str().unwrap()]);
    assert!(shown.status.success(), "{}", text(&shown.stderr));
    let bom: serde_json::Value = serde_json::from_slice(&shown.stdout).unwrap();
    assert_eq!(bom["bomFormat"], "CycloneDX");
    let names: Vec<&str> = bom["components"].as_array().unwrap().iter().filter_map(|c| c["name"].as_str()).collect();
    assert!(names.contains(&"util"), "{names:?}");
    assert!(!names.contains(&"unused"), "{names:?}");
    // A program cannot hold its own hash.
    assert!(bom["metadata"]["component"].get("hashes").is_none());
    let bad = std::fs::read_to_string(&manifest).unwrap().replace("embed-sbom = true", "embed-sbom = \"yes\"");
    std::fs::write(&manifest, bad).unwrap();
    let refused = dovy(&app, &["build"]);
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("embed-sbom"), "{}", text(&refused.stderr));
}

#[test]
fn the_bill_lists_the_cryptography_the_program_reaches() {
    let tmp = tempfile::tempdir().unwrap();
    let app = project(tmp.path());
    let release = dovy(&app, &["build", "--release"]);
    assert!(release.status.success(), "{}", text(&release.stderr));
    let name = if cfg!(windows) { "app.exe" } else { "app" };
    let bom = json(&app.join(format!("target/release/{name}.sbom.json")));
    let components = bom["components"].as_array().unwrap();
    assert!(!components.iter().any(|c| c["type"] == "cryptographic-asset"), "{bom:#}");
    std::fs::write(
        app.join("src/main.dovy"),
        "import crypto\n\nfun main() {\n    print(crypto.sha256(\"hi\".bytes()).count)\n}\n",
    )
    .unwrap();
    let release = dovy(&app, &["build", "--release"]);
    assert!(release.status.success(), "{}", text(&release.stderr));
    let bom = json(&app.join(format!("target/release/{name}.sbom.json")));
    let assets: Vec<&serde_json::Value> =
        bom["components"].as_array().unwrap().iter().filter(|c| c["type"] == "cryptographic-asset").collect();
    let sha = assets.iter().find(|c| c["name"] == "SHA-256").expect("SHA-256 is listed");
    assert_eq!(sha["cryptoProperties"]["algorithmProperties"]["primitive"], "hash");
    assert_eq!(sha["cryptoProperties"]["oid"], "2.16.840.1.101.3.4.2.1");
    assert!(!assets.iter().any(|c| c["name"] == "TLS 1.3"), "TLS is not reached");
    let depends = bom["dependencies"][0]["dependsOn"].as_array().unwrap();
    assert!(depends.iter().any(|d| d == "crypto-SHA-256"));
}

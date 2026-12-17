// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy doc --openapi` (chapter 24.5): one OpenAPI document of every
//! controller of a project, in any of its packages.

use std::process::Command;

#[test]
fn the_document_has_every_controllers_routes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src/admin")).unwrap();
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"shop\"\nversion = \"2.1.0\"\nedition = \"2027\"\n")
        .unwrap();
    std::fs::write(
        root.join("src/main.dovy"),
        "import web\n\nvalue Item(pub id: Int, pub name: String)\n\n@Controller(\"/items\")\nshared class Items() {\n    @Get(\"/{id}\")\n    fun find(id: Int): Item? = null\n}\n\nfun main() {\n    print(\"serving\")\n}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("src/admin/admin.dovy"),
        "import web\n\n@Controller(\"/admin\")\npub shared class Admin() {\n    @Get(\"/{id}\")\n    fun find(id: Int): String = \"x\"\n}\n",
    )
    .unwrap();
    let out = root.join("openapi.json");
    let status = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["doc", "--openapi", "--out"])
        .arg(&out)
        .current_dir(root)
        .status()
        .unwrap();
    assert!(status.success());
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(doc["info"]["title"], "shop");
    assert_eq!(doc["info"]["version"], "2.1.0");
    assert_eq!(doc["paths"]["/items/{id}"]["get"]["operationId"], "find");
    // Operation ids stay unique across controllers.
    assert_eq!(doc["paths"]["/admin/{id}"]["get"]["operationId"], "find2");
    assert!(doc["components"]["schemas"]["Item"].is_object());
}

#[test]
fn the_graphql_schema_is_written_in_sdl() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"shop\"\nversion = \"1.0.0\"\nedition = \"2027\"\n")
        .unwrap();
    std::fs::write(
        root.join("src/main.dovy"),
        "import graphql\nimport http\nimport json\n\nvalue Item(pub id: Int, pub name: String?)\n\n@GraphQL\nshared class Shop() {\n    @Query\n    fun items(first: Int = 10): List<Item> = []\n}\n\nfun main() {\n    print(\"serving\")\n}\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy")).args(["doc", "--graphql"]).current_dir(root).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let sdl = String::from_utf8_lossy(&out.stdout);
    assert!(sdl.contains("type Query {\n  items(first: Int! = 10): [Item!]!\n}"), "{sdl}");
    assert!(sdl.contains("type Item {\n  id: Int!\n  name: String\n}"), "{sdl}");
}

/// Writes a project of `files` (path, text) under `root`.
fn project(root: &std::path::Path, name: &str, files: &[(&str, &str)]) {
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("dovy.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nedition = \"2027\"\n"),
    )
    .unwrap();
    for (path, text) in files {
        let f = root.join(path);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
}

const OWNER: &str = "@Published(\"customers\", version = 1, to = [\"billing\"])\n@Table(\"customers\")\nvalue CustomerV1(@Id id: Int, name: String, active: Bool)\n\n@Table(\"invoices\")\nvalue Invoice(@Id id: Int, total: Int)\n\nfun main() {\n    print(customerV1Publication())\n}\n";

/// `dovy doc --data` (24.6): one page with each service's tables, what it
/// publishes and to whom, and what it copies and from where.
#[test]
fn the_data_map_shows_publications_and_their_copies() {
    let dir = tempfile::tempdir().unwrap();
    let accounts = dir.path().join("accounts");
    let billing = dir.path().join("billing");
    project(
        &accounts,
        "accounts",
        &[("src/main.dovy", OWNER), ("config/app.toml", "[subscribers.billing]\npassword = \"x\"\n")],
    );
    project(
        &billing,
        "billing",
        &[(
            "src/main.dovy",
            "@Published(\"customers\", version = 1)\nvalue CustomerV1(@Id id: Int, name: String, active: Bool)\n\n@Table(\"clients\")\n@Replicated(from = \"accounts\", publication = \"customers\", version = 1, filter = \"active\", maxLag = 5s)\nvalue Client(@Id id: Int, name: String)\n\nfun main() {}\n",
        )],
    );
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["doc", "--data", "--with"])
        .arg(&billing)
        .current_dir(&accounts)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let page = String::from_utf8_lossy(&out.stdout);
    assert!(page.starts_with("<!DOCTYPE html>"));
    let start = page.find("<script type=\"application/json\" id=\"model\">").unwrap() + 43;
    let end = start + page[start..].find("</script>").unwrap();
    let model: serde_json::Value = serde_json::from_str(&page[start..end]).unwrap();
    assert_eq!(model["title"], "accounts, billing");
    let owner = &model["services"][0];
    assert_eq!(owner["name"], "accounts");
    assert_eq!(owner["tables"][0]["name"], "invoices");
    assert_eq!(owner["publications"][0]["name"], "customers");
    assert_eq!(owner["publications"][0]["to"], serde_json::json!(["billing"]));
    let copy = &model["services"][1]["replicas"][0];
    assert_eq!(copy["table"], "clients");
    assert_eq!(copy["from"], "accounts");
    assert_eq!(copy["filter"], "active");
    assert_eq!(copy["maxLag"], "5s");
    // The billing contract (no rows of its own) is not a publication of billing.
    assert_eq!(model["services"][1]["publications"], serde_json::json!([]));
}

/// A database named in `to` that the owner's configuration does not list
/// is an error at build time, with the nearest listed name.
#[test]
fn a_publication_to_an_unlisted_database_does_not_build() {
    let dir = tempfile::tempdir().unwrap();
    project(
        dir.path(),
        "accounts",
        &[("src/main.dovy", OWNER), ("config/app.toml", "[subscribers.biling]\npassword = \"x\"\n")],
    );
    let out = Command::new(env!("CARGO_BIN_EXE_dovy")).args(["check"]).current_dir(dir.path()).output().unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(
            "`CustomerV1` publishes `customers` version 1 to `billing`, a database the configuration does not list"
        ),
        "{err}"
    );
    assert!(err.contains("did you mean `biling`?"), "{err}");
    std::fs::write(dir.path().join("config/app.toml"), "[subscribers.billing]\npassword = \"x\"\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy")).args(["check"]).current_dir(dir.path()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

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

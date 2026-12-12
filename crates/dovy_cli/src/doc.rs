// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy doc` (chapter 18). `--graphql` writes the schema of every
//! `@GraphQL` class in SDL, and `--openapi` writes the OpenAPI 3.1 document of
//! every controller of the project (24.5): the project is built with a
//! generated entry point that gathers each controller's operations into
//! one document and prints it.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::{Failure, project};

#[derive(clap::Args, Debug)]
pub struct DocArgs {
    /// A directory inside the project; the current one by default.
    path: Option<PathBuf>,
    /// Write the OpenAPI 3.1 document of the project's controllers.
    #[arg(long)]
    openapi: bool,
    /// Write the GraphQL schema of the project's `@GraphQL` classes, in SDL.
    #[arg(long)]
    graphql: bool,
    /// Where to write it; standard output by default.
    #[arg(long, short)]
    out: Option<PathBuf>,
    /// The document's title; the project's name by default.
    #[arg(long)]
    title: Option<String>,
}

pub fn run(args: &DocArgs, offline: bool) -> Result<ExitCode, Failure> {
    if args.openapi == args.graphql {
        return Err("`dovy doc` writes HTML documentation in Phase 4; `dovy doc --openapi` writes the OpenAPI document of the project's controllers, and `dovy doc --graphql` the GraphQL schema of its `@GraphQL` classes".to_string().into());
    }
    let deps = project::DepOptions { offline, ..Default::default() };
    let tmp = std::env::temp_dir().join("dovy-doc");
    let unit = project::load(args.path.as_deref(), crate::targets::host_triple(), &tmp, &deps)?;
    let Some(root) = unit.root.clone() else {
        return Err("`dovy doc --openapi` runs in a project".to_string().into());
    };
    let marker = if args.graphql { "GraphQL" } else { "Controller" };
    let controllers = classes(&unit, &root, marker);
    if controllers.is_empty() {
        return Err(format!("the project has no `@{marker}` class").into());
    }
    let title = args.title.clone().unwrap_or_else(|| unit.name.clone());
    let version = std::fs::read_to_string(root.join("dovy.toml"))
        .ok()
        .and_then(|t| t.parse::<toml::Table>().ok())
        .and_then(|t| t.get("package")?.get("version")?.as_str().map(str::to_string))
        .unwrap_or_else(|| "1.0.0".into());
    let mut unit = unit;
    let package = unit.files.first().map(|f| f.package.clone()).unwrap_or_default();
    unit.files.push(project::File {
        display: "<openapi writer>".into(),
        path: root.join("<openapi writer>"),
        text: if args.graphql { schema_writer(&controllers) } else { writer(&title, &version, &controllers) },
        package,
        generated: true,
        script: false,
    });
    if !unit.file_scope.is_empty() {
        unit.file_scope.push(0);
    }
    let runner = unit.files.len() - 1;
    let mut test_files = vec![false; unit.files.len()];
    test_files[runner] = true;
    let view = dovy_hir::testing::TestView { test_files, runner: Some(runner) };
    let mir = crate::check_and_lower(&unit, Some(&view))?;
    let out_dir = root.join("target").join("doc");
    unit.out_dir = out_dir.clone();
    let exe = out_dir.join(project::exe_name(&format!("{}_openapi", unit.name), crate::targets::host_triple()));
    crate::emit(&unit, &mir, &exe, false, &crate::Extra::default())?;
    let output = std::process::Command::new(&exe)
        .current_dir(&root)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    if !output.status.success() {
        return Err(format!(
            "writing the document failed ({}):\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    match &args.out {
        Some(path) => std::fs::write(path, &text).map_err(|e| format!("cannot write {}: {e}", path.display()))?,
        None => print!("{text}"),
    }
    Ok(ExitCode::SUCCESS)
}

/// Each controller of the project's own files that is not generic, as
/// its package and name.
fn classes(unit: &project::Unit, root: &Path, marker: &str) -> Vec<(String, String)> {
    use dovy_syntax::SyntaxKind::*;
    let mut out = Vec::new();
    for f in &unit.files {
        if f.generated || !f.path.starts_with(root) || !f.text.contains(&format!("@{marker}")) {
            continue;
        }
        let stem = f.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if stem.ends_with("_test") || f.path.starts_with(root.join("tests")) {
            continue;
        }
        let parse = f.parse();
        for decl in parse.tree().decls().filter(|d| d.kind() == CLASS_DECL) {
            let marked = decl
                .children()
                .filter(|n| n.kind() == ANNOTATION)
                .any(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == marker));
            if !marked || decl.children().any(|n| n.kind() == TYPE_PARAMS) {
                continue;
            }
            if let Some(name) = decl.children().find(|n| n.kind() == NAME) {
                out.push((f.package.clone(), name.text().to_string()));
            }
        }
    }
    out
}

/// The entry point that prints the document.
fn writer(title: &str, version: &str, controllers: &[(String, String)]) -> String {
    let root = controllers.iter().map(|(p, _)| p.as_str()).min_by_key(|p| p.len()).unwrap_or("");
    let mut imports = String::from("import web\nimport json\n");
    let mut calls = String::new();
    for (i, (package, class)) in controllers.iter().enumerate() {
        if package.is_empty() || package == root {
            calls.push_str(&format!("    {class}.__openApi(doc)\n"));
        } else {
            imports.push_str(&format!("import {package} as __p{i}\n"));
            calls.push_str(&format!("    __p{i}.{class}.__openApi(doc)\n"));
        }
    }
    let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
    let (title, version) = (quote(title), quote(version));
    format!(
        "{imports}\nfun __main() {{\n    let doc = web.OpenApi(\"{title}\", \"{version}\")\n{calls}    print(json.encode(doc.document(), pretty = true))\n}}\n"
    )
}

/// The entry point that prints the schema of each `@GraphQL` class.
fn schema_writer(classes: &[(String, String)]) -> String {
    let root = classes.iter().map(|(p, _)| p.as_str()).min_by_key(|p| p.len()).unwrap_or("");
    let mut imports = String::new();
    let mut calls = String::new();
    for (i, (package, class)) in classes.iter().enumerate() {
        if package.is_empty() || package == root {
            calls.push_str(&format!("    print({class}.graphqlSchema())\n"));
        } else {
            imports.push_str(&format!("import {package} as __p{i}\n"));
            calls.push_str(&format!("    print(__p{i}.{class}.graphqlSchema())\n"));
        }
    }
    format!("{imports}\nfun __main() {{\n{calls}}}\n")
}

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
    /// Write the data map: an HTML page, with zoom, of the project's
    /// tables, what it publishes and to whom, and what it copies and from
    /// where (24.6); `--with` adds the other services of the system.
    #[arg(long)]
    data: bool,
    /// Another service's project to draw on the data map (repeatable).
    #[arg(long = "with", value_name = "PATH")]
    with: Vec<PathBuf>,
    /// Where to write it; standard output by default.
    #[arg(long, short)]
    out: Option<PathBuf>,
    /// The document's title; the project's name by default.
    #[arg(long)]
    title: Option<String>,
}

pub fn run(args: &DocArgs, offline: bool) -> Result<ExitCode, Failure> {
    if args.data {
        return data_map(args, offline);
    }
    if args.openapi == args.graphql {
        return Err("`dovy doc` writes HTML documentation in Phase 2; `dovy doc --openapi` writes the OpenAPI document of the project's controllers, `dovy doc --graphql` the GraphQL schema of its `@GraphQL` classes, and `dovy doc --data` the map of its data and replication".to_string().into());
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
    let mir = crate::check_and_lower(&unit, Some(&view), None)?;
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
        if stem.ends_with("_test") || f.path.starts_with(root.join("tests")) || f.path.starts_with(root.join("benches"))
        {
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

/// A service of the data map: its package's name, its own files, the
/// files of its dependencies that declare publications, and its own text.
pub struct Project {
    pub name: String,
    pub files: Vec<dovy_syntax::Parse>,
    pub deps: Vec<dovy_syntax::Parse>,
    pub own_text: String,
}

/// The page `dovy doc --data` fills in.
const DATA_MAP: &str = include_str!("../../../std/doc/datamap.html");

/// The model of the data map: each project's service (its package's
/// name), from the `@Table`, `@Published` and `@Replicated` types of its
/// own files, tests left out.
pub fn data_model(projects: &[Project], title: &str) -> String {
    let services: Vec<String> =
        projects.iter().map(|p| dovy_hir::replicated::data_model(&p.name, &p.files, &p.deps, &p.own_text)).collect();
    format!("{{\"title\":{},\"services\":[{}]}}", dovy_hir::replicated::json(title), services.join(","))
}

/// The page, with `model` in it.
pub fn data_page(model: &str) -> String {
    DATA_MAP.replace("/*DOVY_MODEL*/", model)
}

fn data_map(args: &DocArgs, offline: bool) -> Result<ExitCode, Failure> {
    let deps = project::DepOptions { offline, ..Default::default() };
    let tmp = std::env::temp_dir().join("dovy-doc");
    let mut paths: Vec<Option<&Path>> = vec![args.path.as_deref()];
    paths.extend(args.with.iter().map(|p| Some(p.as_path())));
    let mut projects = Vec::new();
    for path in paths {
        let unit = project::load(path, crate::targets::host_triple(), &tmp, &deps)?;
        let Some(root) = unit.root.clone() else {
            return Err("`dovy doc --data` runs in a project".to_string().into());
        };
        let mut p = Project { name: unit.name.clone(), files: Vec::new(), deps: Vec::new(), own_text: String::new() };
        for (i, f) in unit.files.iter().enumerate() {
            let stem = f.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if f.generated
                || stem.ends_with("_test")
                || f.path.starts_with(root.join("tests"))
                || f.path.starts_with(root.join("benches"))
            {
                continue;
            }
            if unit.file_scope.get(i).copied().unwrap_or(0) == 0 && f.path.starts_with(&root) {
                p.own_text.push_str(&f.text);
                p.own_text.push('\n');
                p.files.push(f.parse());
            } else if f.text.contains("@Published") {
                p.deps.push(f.parse());
            }
        }
        projects.push(p);
    }
    let title =
        args.title.clone().unwrap_or_else(|| projects.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "));
    let text = data_page(&data_model(&projects, &title));
    match &args.out {
        Some(path) => std::fs::write(path, &text).map_err(|e| format!("cannot write {}: {e}", path.display()))?,
        None => print!("{text}"),
    }
    Ok(ExitCode::SUCCESS)
}

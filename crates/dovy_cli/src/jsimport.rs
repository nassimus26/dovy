// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import js "./chart.js"` and packages of npm (chapter 23.5). One program
//! in JavaScript, which both compilers hold, does what reads JavaScript: it
//! finds a module with all it imports, reads its TypeScript declarations and
//! writes its binding, a package over `jsbridge` and `browser`; and it has
//! npm resolve `[js-dependencies]`, kept in `dovy.lock` package by package.
//! Node runs it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use dovy_syntax::ast::ForeignImport;
use serde_json::{Value, json};

use crate::project::{File, Unit};

const PROGRAM: &str = include_str!("../../../compiler/src/driver/jsbind.mjs");

/// The modules of JavaScript a program loads, copied for a page.
#[derive(Default, Clone)]
pub struct Modules {
    /// The folder with the copies.
    pub dir: PathBuf,
    /// Those the program names, which its loader loads first.
    pub first: Vec<String>,
    pub files: Vec<String>,
    /// The packages of npm they are of: name, version and license.
    pub packages: Vec<(String, String, String)>,
}

/// Bind every module the unit's files import with `import js`.
pub fn add_bindings(unit: &mut Unit) -> Result<(), String> {
    // (project, module, file that imports it first).
    let mut wanted: Vec<(Option<usize>, String, usize)> = Vec::new();
    for (i, f) in unit.files.iter().enumerate() {
        if !f.text.contains("js") || f.generated {
            continue;
        }
        let parse = unit.scan_parse(i);
        for decl in parse.tree().decls() {
            let Some(imp) = ForeignImport::of(&decl) else { continue };
            if imp.lang != "js" {
                continue;
            }
            let scope = unit.file_scope.get(i).copied();
            match wanted.iter().find(|(s, t, _)| *s == scope && *t == imp.target) {
                None => wanted.push((scope, imp.target, i)),
                Some((_, t, first)) if t.starts_with('.') && folder(unit, *first) != folder(unit, i) => {
                    let (at, other) = (&f.display, &unit.files[*first].display);
                    return Err(format!(
                        "{at}: `import js \"{t}\"` names another file than in {other}, which is in another directory: import it in one of them"
                    ));
                }
                Some(_) => {}
            }
        }
    }
    let Some(&(_, _, first)) = wanted.first() else { return Ok(()) };
    let shown = unit.files[first].display.clone();
    let wrap = |e: String| format!("{shown}: `import js`: {e}");
    let dir = unit.out_dir.join("js");
    let npm = match &unit.root {
        Some(root) => install(root, None).map_err(wrap)?,
        None => dir.clone(),
    };
    let name = |scope: Option<usize>, target: &str| {
        let package =
            ForeignImport { lang: "js".into(), target: target.into(), alias: None, target_range: Default::default() }
                .package();
        match scope.and_then(|s| unit.scopes.get(s)) {
            Some(s) if !s.prefix.is_empty() => format!("{}.{package}", s.prefix),
            _ => package,
        }
    };
    let imports: Vec<Value> = wanted
        .iter()
        .map(|(scope, t, i)| json!({ "target": t, "package": name(*scope, t), "from": folder(unit, *i) }))
        .collect();
    let made = ask(&dir, &json!({ "do": "bind", "imports": imports, "npm": npm, "out": dir })).map_err(wrap)?;
    let texts = |key: &str| -> Vec<String> {
        made[key].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
    };
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let packages = made["packages"].as_array().into_iter().flatten();
    let packages = packages.map(|p| (text(&p["name"]), text(&p["version"]), text(&p["license"]))).collect();
    unit.js = Modules { dir: dir.join("modules"), first: texts("modules"), files: texts("files"), packages };
    for (scope, target, _) in wanted {
        let package = name(scope, &target);
        let path = dir.join(format!("{package}.dovy"));
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        unit.files.push(File {
            display: format!("<js \"{target}\">"),
            path,
            text,
            package,
            generated: true,
            script: false,
        });
        if let Some(s) = scope {
            unit.file_scope.push(s);
        }
    }
    Ok(())
}

fn folder(unit: &Unit, file: usize) -> PathBuf {
    let p = unit.files[file].path.parent().map(Path::to_path_buf).unwrap_or_default();
    std::path::absolute(&p).unwrap_or(p)
}

/// Run the program with a request, and give its answer.
fn ask(dir: &Path, request: &Value) -> Result<Value, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let program = dir.join("jsbind.mjs");
    if std::fs::read_to_string(&program).map_or(true, |t| t != PROGRAM) {
        std::fs::write(&program, PROGRAM).map_err(|e| format!("cannot write {}: {e}", program.display()))?;
    }
    let node = std::env::var("DOVY_NODE").unwrap_or_else(|_| "node".into());
    let mut child = Command::new(&node)
        .arg(&program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("JavaScript is read with Node, and `{node}` does not run: {e}; install Node 22 or later (https://nodejs.org), or name it with DOVY_NODE"))?;
    {
        use std::io::Write;
        let mut input = child.stdin.take().expect("a pipe");
        input.write_all(request.to_string().as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("reading JavaScript failed\n{}", String::from_utf8_lossy(&out.stderr)));
    }
    let answer: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("reading JavaScript failed: {e}"))?;
    match answer["error"].as_str() {
        Some(e) => Err(e.to_string()),
        None => Ok(answer),
    }
}

/// `[js-dependencies]` of the project at `root`, for npm: a range of
/// versions, or a folder of the project's.
fn manifest(root: &Path) -> Result<serde_json::Map<String, Value>, String> {
    let path = root.join("dovy.toml");
    let mut out = serde_json::Map::new();
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(out) };
    let doc: toml::Table = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    let Some(deps) = doc.get("js-dependencies") else { return Ok(out) };
    let deps = deps.as_table().ok_or_else(|| {
        format!("{}: [js-dependencies] must be a table, like `\"chart.js\" = \"4.4\"`", path.display())
    })?;
    for (key, v) in deps {
        let range = match v {
            toml::Value::String(s) => s.clone(),
            toml::Value::Table(t) => match (t.get("version"), t.get("path")) {
                (Some(toml::Value::String(s)), None) => s.clone(),
                (None, Some(toml::Value::String(p))) => {
                    format!("file:{}", std::path::absolute(root.join(p)).map_err(|e| e.to_string())?.display())
                }
                _ => String::new(),
            },
            _ => String::new(),
        };
        if range.is_empty() {
            return Err(format!(
                "{}: JavaScript dependency `{key}` must be a version (\"4.4\") or a table with `version` or `path`",
                path.display()
            ));
        }
        out.insert(key.clone(), range.into());
    }
    Ok(out)
}

/// Install `[js-dependencies]` as `dovy.lock` pins them, and keep there what
/// npm resolved; `update` names packages to resolve again, all of them when
/// it is empty. The folder that holds `node_modules`.
pub fn install(root: &Path, update: Option<&[String]>) -> Result<PathBuf, String> {
    let npm = std::path::absolute(root.join("target").join("js")).map_err(|e| e.to_string())?;
    let dependencies = manifest(root)?;
    let old = crate::lockfile::read(root).unwrap_or_else(|| dovy_pkg::lock::HEADER.to_string());
    let (own, mut foreign): (Vec<_>, Vec<_>) =
        dovy_pkg::lock::parse_foreign(&old)?.into_iter().partition(|f| f.kind == KIND);
    if dependencies.is_empty() && own.is_empty() {
        return Ok(npm);
    }
    let locked: Vec<Value> = own
        .iter()
        .filter(|f| update.is_none_or(|names| !names.is_empty() && !names.contains(&f.name)))
        .map(|f| json!({ "name": f.name, "version": f.version, "source": f.source, "checksum": f.sha256.as_deref().unwrap_or("") }))
        .collect();
    let now = if dependencies.is_empty() {
        Vec::new()
    } else {
        let offline = crate::OFFLINE.get().copied().unwrap_or(false);
        let request =
            json!({ "do": "install", "dependencies": dependencies, "locked": locked, "npm": npm, "offline": offline });
        ask(&npm, &request)?["locked"].as_array().cloned().unwrap_or_default()
    };
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    foreign.extend(now.iter().map(|p| dovy_pkg::lock::Foreign {
        kind: KIND.into(),
        name: text(&p["name"]).unwrap_or_default(),
        version: text(&p["version"]),
        source: text(&p["source"]).unwrap_or_default(),
        sha256: text(&p["checksum"]),
        ..Default::default()
    }));
    let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &foreign);
    if new != old {
        crate::lockfile::write(root, &new)?;
    }
    Ok(npm)
}

/// The kind of npm's packages in `dovy.lock`.
const KIND: &str = "npm";

/// `dovy add --js chart.js[@4]`, or `--js --path js/lib`: written
/// into `[js-dependencies]`, resolved, locked and installed.
pub fn add(
    root: &Path,
    doc: &mut toml_edit::DocumentMut,
    name: &str,
    path: Option<&str>,
) -> Result<Vec<String>, String> {
    let dir = scratch();
    let mut entries: Vec<(String, toml_edit::Item, String)> = Vec::new();
    match path {
        Some(p) => {
            let about = std::fs::read_to_string(root.join(p).join("package.json")).ok();
            let about: Option<Value> = about.and_then(|t| serde_json::from_str(&t).ok());
            let Some(name) = about.as_ref().and_then(|a| a["name"].as_str()) else {
                return Err(format!(
                    "{p} has no package.json with a name: a folder is a package of npm's; a module of the project's own is imported by its file, `import js \"./{p}/file.js\"`"
                ));
            };
            let mut t = toml_edit::InlineTable::new();
            t.insert("path", p.into());
            let name = name.to_string();
            entries.push((name, toml_edit::value(t), p.to_string()));
        }
        None => {
            let found = ask(&dir, &json!({ "do": "find", "name": name }))?;
            let mut push = |p: &Value| {
                let (n, v) = (p["name"].as_str().unwrap_or(name), p["version"].as_str().unwrap_or(""));
                entries.push((n.to_string(), toml_edit::value(format!("^{v}")), v.to_string()));
            };
            push(&found);
            if !found["types"].is_null() {
                push(&found["types"]);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    let table = doc
        .entry("js-dependencies")
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_mut()
        .ok_or("[js-dependencies] in dovy.toml is not a table")?;
    let key = &entries[0].0;
    if table.contains_key(key) {
        return Err(format!(
            "`{key}` is already a JavaScript dependency; remove it first with `dovy remove --js {key}`"
        ));
    }
    let mut said = Vec::new();
    for (key, value, version) in &entries {
        table.insert(key, value.clone());
        said.push(format!("Added js {key} {version}"));
    }
    let bind = ForeignImport { lang: "js".into(), target: key.clone(), alias: None, target_range: Default::default() };
    let name = bind.bind();
    let known = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let alias: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    said.push(format!("  use  import js \"{key}\"{}", if known { String::new() } else { format!(" as {alias}") }));
    Ok(said)
}

/// A folder of its own for a request outside a build.
fn scratch() -> PathBuf {
    std::env::temp_dir().join(format!("dovy-js-{}", std::process::id()))
}

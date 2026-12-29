// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A folder of scripts (chapter 31.7): a `script.toml` names the host's
//! API file and the packages scripts may import, and every tool reads a
//! script of the folder with them. `dovy check` and `dovy lsp` see the
//! host's functions with nothing behind them; `dovy run` and `dovy test`
//! have `stubs.dovy` answer them.
//!
//! A script stays the first file of its unit, as long as it was: the
//! imports the compiler has no package for (the host's API, a file by its
//! path, the packages as scripts know them) are blanked. The other files
//! of the unit are what those imports bring: the files, the API with each
//! trait as a class of static functions, and `text`, `math`, `time` and
//! `fs` as `std/script/packages.dovy` lists them.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use dovy_syntax::ast::AstNode;
use dovy_syntax::{SyntaxKind, SyntaxNode, TextRange};

use crate::project::{File, Unit};
use crate::script_worker::{Refusal, blanked, imports};

/// `dovy run` and `dovy test` run scripts: the host's functions are those
/// of `stubs.dovy`.
pub static RUNS: AtomicBool = AtomicBool::new(false);

/// `dovy run --api FILE`.
static API: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn set_api(file: PathBuf) {
    *API.lock().unwrap() = Some(file);
}

/// The settings of a folder of scripts, and what a script of it reaches.
#[derive(Clone, Default)]
pub struct Folder {
    pub dir: PathBuf,
    /// The API file's name as `script.toml` gives it.
    pub api: Option<String>,
    pub allow: Vec<String>,
    /// The declarations of the API file, and the names of its APIs.
    decls: String,
    apis: Vec<String>,
    /// What the script of this unit imports by path, and the packages it
    /// has as scripts know them, each with the names it uses.
    pub wants: Vec<String>,
    /// Problems of the script the compiler does not see.
    pub refused: Vec<Refused>,
    /// Where each piece of the API stands in the file it was written in,
    /// by the unit's file: `(offset in the unit, bytes added before it)`.
    pub moved: Vec<(usize, Vec<(usize, usize)>)>,
}

#[derive(Clone)]
pub struct Refused {
    pub file: usize,
    pub range: TextRange,
    pub message: String,
    pub help: Option<&'static str>,
}

/// The folder of scripts `path` is in: the nearest above it with a
/// `script.toml`, unless `dovy run --api` names the API file.
fn of(path: &Path) -> Result<Option<Folder>, String> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let parent = path.parent().unwrap_or(Path::new("."));
    let given = API.lock().unwrap().clone();
    let found = parent.ancestors().find(|d| d.join("script.toml").is_file());
    let mut folder = match (found, &given) {
        (Some(dir), _) => settings(dir)?,
        // Without a `script.toml`, what a host allows by itself.
        (None, Some(_)) => Folder {
            dir: parent.to_path_buf(),
            allow: ["math", "text", "json", "time"].map(String::from).to_vec(),
            ..Folder::default()
        },
        (None, None) => return Ok(None),
    };
    let file = match given {
        Some(file) => Some(file),
        None => folder.api.as_ref().map(|a| folder.dir.join(a)),
    };
    if let Some(file) = file {
        folder.decls = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        folder.api = Some(crate::project::display(&file));
        folder.apis = traits(&folder.decls);
    }
    Ok(Some(folder))
}

/// Reads the `script.toml` of `dir`.
fn settings(dir: &Path) -> Result<Folder, String> {
    let manifest = dir.join("script.toml");
    let text = std::fs::read_to_string(&manifest).map_err(|e| format!("cannot read {}: {e}", manifest.display()))?;
    let table: toml::Table = text.parse().map_err(|e| format!("{}: {e}", manifest.display()))?;
    let script = table.get("script").and_then(|v| v.as_table()).cloned().unwrap_or_default();
    let allow = script
        .get("allow")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let api = script.get("api").and_then(|v| v.as_str()).map(str::to_string);
    Ok(Folder { dir: dir.to_path_buf(), api, allow, ..Folder::default() })
}

fn name_of(node: &SyntaxNode) -> Option<String> {
    let name = node.children().find(|n| n.kind() == SyntaxKind::NAME)?;
    Some(name.text().to_string().trim().to_string())
}

/// The names of the traits an API file declares: what scripts import.
fn traits(decls: &str) -> Vec<String> {
    let parse = dovy_syntax::parse(decls);
    parse.tree().decls().filter(|d| d.kind() == SyntaxKind::TRAIT_DECL).filter_map(|d| name_of(&d)).collect()
}

/// Makes a unit of one file that is a script of a folder of scripts into
/// one that sees what the host gives it.
pub fn add(unit: &mut Unit, path: &Path) -> Result<(), String> {
    let Some(folder) = of(path)? else { return Ok(()) };
    unit.script = Some(folder);
    // The scripts of a folder are called by the host: none needs a `main`.
    unit.library = !RUNS.load(Ordering::Relaxed);
    fill(unit);
    Ok(())
}

/// The script's text as the compiler reads it, what it asks for and what
/// its sandbox refuses.
pub struct Read {
    pub text: String,
    pub wants: Vec<String>,
    pub refused: Vec<Refusal>,
}

impl Folder {
    /// Reads the text of the script or of a file it imports.
    pub fn read(&self, text: &str) -> Read {
        let parse = dovy_syntax::parse_snippet(text);
        let mut out = Read { text: text.to_string(), wants: Vec::new(), refused: Vec::new() };
        let mut blank: Vec<TextRange> = Vec::new();
        let taken = packages(&parse.syntax(), &self.allow);
        let mut known: Vec<&str> = self.apis.iter().map(String::as_str).collect();
        for (name, used) in &taken {
            known.push(name);
            out.wants.push(format!("{name}.{}", used.join(",")));
        }
        for decl in parse.tree().decls().filter(|d| d.kind() == SyntaxKind::IMPORT) {
            if let Some((file, range)) = file_import(text, &decl) {
                out.wants.push(file);
                blank.push(range);
            }
        }
        let allow: Vec<&str> = self.allow.iter().map(String::as_str).collect();
        let found = imports(&parse.tree(), &known, &allow);
        out.refused =
            found.refused.into_iter().filter(|r| !blank.iter().any(|b| b.start() == r.range.start())).collect();
        blank.extend(found.blank);
        for r in blank {
            let (s, e) = (usize::from(r.start()), usize::from(r.end()));
            // The end of the line stays outside the import.
            out.text.replace_range(s..e, &blanked(&text[s..e]));
        }
        out
    }
}

/// The path of `import "lib/menu.dovy"`, alone on its line, and where the
/// import is: the grammar has no such import.
fn file_import(text: &str, decl: &SyntaxNode) -> Option<(String, TextRange)> {
    let word = decl.descendants_with_tokens().filter_map(|e| e.into_token()).find(|t| t.text() == "import")?;
    let start = usize::from(word.text_range().start());
    let line = text[start..].lines().next()?;
    let code = line.split("//").next().unwrap_or("").trim_end();
    let path = code.strip_prefix("import")?.trim().strip_prefix('"')?.strip_suffix('"')?;
    let range = TextRange::at((start as u32).into(), (code.len() as u32).into());
    (!path.contains(['"', '$', '\\'])).then(|| (path.to_string(), range))
}

/// The packages the file has as scripts know them, with the names it uses
/// of each: those it imports whole, of which it names nothing else.
fn packages(root: &SyntaxNode, allow: &[String]) -> Vec<(String, Vec<String>)> {
    let table = table();
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for decl in root.children().filter(|d| d.kind() == SyntaxKind::IMPORT) {
        let text = decl.text().to_string();
        let name = text.trim_start().strip_prefix("import").unwrap_or("").trim().to_string();
        if allow.contains(&name)
            && table.iter().any(|(k, _)| k.split('.').next() == Some(&name))
            && !out.iter().any(|(n, _)| *n == name)
        {
            out.push((name, Vec::new()));
        }
    }
    let words: Vec<_> = root
        .descendants_with_tokens()
        .filter_map(|e| e.into_token())
        .filter(|t| !t.kind().is_trivia())
        .map(|t| t.text().to_string())
        .collect();
    let mut other: Vec<String> = Vec::new();
    for i in 0..words.len().saturating_sub(2) {
        if words[i + 1] != "." || (i > 0 && [".", "?."].contains(&words[i - 1].as_str())) {
            continue;
        }
        let Some((name, used)) = out.iter_mut().find(|(n, _)| *n == words[i]) else { continue };
        let member = &words[i + 2];
        if !table.iter().any(|(k, _)| *k == format!("{name}.{member}")) {
            other.push(name.clone());
        } else if !used.contains(member) {
            used.push(member.clone());
        }
    }
    let library = ["PI", "E", "TAU", "sqrt", "abs", "log", "exp", "sin", "cos"];
    out.retain(|(n, used)| !other.contains(n) && !(n == "math" && used.iter().all(|u| library.contains(&u.as_str()))));
    out
}

/// `std/script/packages.dovy`'s table: a name such as `text.slug` and the
/// function's declaration, whose body `@String(s)` is a call of the host.
fn table() -> Vec<(String, String)> {
    let text = crate::stdlib::text("script/packages.dovy").unwrap_or("");
    text.lines()
        .filter_map(|l| {
            let (name, rest) = l.trim().strip_prefix('"')?.split_once("\": \"")?;
            let line = rest.strip_suffix("\",")?;
            name.contains('.').then(|| (name.to_string(), line.replace("\\$", "$").replace("\\\"", "\"")))
        })
        .collect()
}

/// Puts the files the script asks for behind it, in place of those there.
pub fn fill(unit: &mut Unit) {
    let Some(mut folder) = unit.script.take() else { return };
    let runs = RUNS.load(Ordering::Relaxed);
    unit.files.truncate(1);
    let main = unit.files[0].path.clone();
    let stubs = main.file_name().is_some_and(|n| n == "stubs.dovy");
    folder.refused.clear();
    folder.moved.clear();
    if stubs {
        // The stubs implement the API's traits as they are written.
        add_file(unit, folder.api.clone().unwrap_or_default(), folder.api_path(), folder.decls.clone());
        unit.script = Some(folder);
        return;
    }
    let read = folder.read(&unit.files[0].text);
    unit.files[0].text = read.text;
    keep(&mut folder, 0, read.refused);
    folder.wants = read.wants.clone();
    let mut wanted: Vec<(PathBuf, String)> =
        read.wants.iter().filter(|w| w.ends_with(".dovy")).map(|w| (main.clone(), w.clone())).collect();
    let mut used: Vec<String> = read.wants.iter().filter(|w| !w.ends_with(".dovy")).cloned().collect();
    let mut seen = vec![std::fs::canonicalize(&main).unwrap_or(main)];
    while let Some((from, path)) = wanted.pop() {
        let base =
            if path.starts_with('/') { folder.dir.clone() } else { from.parent().unwrap_or(&from).to_path_buf() };
        let full = base.join(path.trim_start_matches('/'));
        let Ok(full) = std::fs::canonicalize(&full).map_err(|_| ()).and_then(|f| {
            let root = std::fs::canonicalize(&folder.dir).unwrap_or(folder.dir.clone());
            if f.starts_with(root) { Ok(f) } else { Err(()) }
        }) else {
            missing(&mut folder, &path);
            continue;
        };
        if seen.contains(&full) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&full) else {
            missing(&mut folder, &path);
            continue;
        };
        seen.push(full.clone());
        let read = folder.read(&text);
        let at = unit.files.len();
        add_file(unit, crate::project::display(&full), full.clone(), read.text);
        keep(&mut folder, at, read.refused);
        for w in read.wants {
            if w.ends_with(".dovy") {
                wanted.push((full.clone(), w));
            } else {
                used.push(w);
            }
        }
    }
    if !folder.decls.is_empty() {
        let (text, moved) = served(&folder.decls, runs);
        folder.moved.push((unit.files.len(), moved));
        add_file(unit, folder.api.clone().unwrap_or_default(), folder.api_path(), text);
    }
    if !used.is_empty() {
        add_file(unit, "<script>/packages.dovy".into(), PathBuf::from("<script>/packages.dovy"), sources(&used, runs));
        if let Some(f) = unit.files.last_mut() {
            f.generated = true;
        }
    }
    if runs && !folder.apis.is_empty() {
        add_stubs(unit, &folder);
    }
    unit.script = Some(folder);
}

fn add_file(unit: &mut Unit, display: String, path: PathBuf, text: String) {
    unit.files.push(File { display, path, text, package: String::new(), generated: false, script: false });
}

fn keep(folder: &mut Folder, file: usize, refused: Vec<Refusal>) {
    folder.refused.extend(refused.into_iter().map(|r| Refused {
        file,
        range: r.range,
        message: r.message,
        help: r.help,
    }));
}

/// An import of a file that is not there, reported where it is written.
fn missing(folder: &mut Folder, path: &str) {
    // Its line is blank by now: the message names the path.
    let start = dovy_syntax::TextSize::from(0);
    folder.refused.push(Refused {
        file: 0,
        range: TextRange::empty(start),
        message: format!("cannot read `{path}`, which the script imports, in the folder of the scripts"),
        help: None,
    });
}

impl Folder {
    fn api_path(&self) -> PathBuf {
        let api = self.api.clone().unwrap_or_default();
        let here = self.dir.join(Path::new(&api).file_name().unwrap_or_default());
        if here.is_file() { here } else { PathBuf::from(api) }
    }

    /// Where `offset` of the unit's file `file` is in the file on disk.
    pub fn original(&self, file: usize, offset: usize) -> usize {
        let Some((_, moved)) = self.moved.iter().find(|(f, _)| *f == file) else { return offset };
        let added = moved.iter().take_while(|(at, _)| *at <= offset).last().map_or(0, |(_, n)| *n);
        offset.saturating_sub(added)
    }
}

/// The API file with each trait as a class of static functions, each line
/// kept: they fail, or call the stubs when the script runs.
fn served(decls: &str, runs: bool) -> (String, Vec<(usize, usize)>) {
    let parse = dovy_syntax::parse(decls);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for decl in parse.tree().decls().filter(|d| d.kind() == SyntaxKind::TRAIT_DECL) {
        let Some(name) = name_of(&decl) else { continue };
        for t in decl.children_with_tokens().filter_map(|e| e.into_token()) {
            if t.text() == "trait" {
                let r = t.text_range();
                edits.push((r.start().into(), r.end().into(), "class".into()));
            }
        }
        let body = decl.children().find(|n| n.kind() == SyntaxKind::BODY);
        for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == SyntaxKind::FUN_DECL) {
            let Some(f) = dovy_syntax::ast::FunDecl::cast(fun.clone()) else { continue };
            // After the documentation, which stays its own.
            let Some(first) = fun.descendants_with_tokens().filter_map(|e| e.into_token()).find(|t| t.text() == "fun")
            else {
                continue;
            };
            let start: usize = first.text_range().start().into();
            edits.push((start, start, "pub static ".into()));
            let method = f.name().map(|n| n.text().to_string()).unwrap_or_default();
            let args: Vec<String> = f
                .param_list()
                .iter()
                .flat_map(|l| l.params().collect::<Vec<_>>())
                .filter_map(|p| name_of(p.syntax()))
                .collect();
            let end = usize::from(fun.text_range().start()) + fun.text().to_string().trim_end().len();
            let call = if runs {
                format!("__{name}Stub().{method}({})", args.join(", "))
            } else {
                format!("fail(\"`{name}` is answered by the host\")")
            };
            let body = if f.ret_type().is_some() { format!(" {{ return {call} }}") } else { format!(" {{ {call} }}") };
            edits.push((end, end, body));
        }
    }
    edits.sort_by_key(|e| e.0);
    let mut out = String::new();
    let mut moved = Vec::new();
    let (mut at, mut added) = (0, 0);
    for (s, e, text) in edits {
        out.push_str(&decls[at..s]);
        out.push_str(&text);
        added += text.len() - (e - s);
        moved.push((out.len(), added));
        at = e;
    }
    out.push_str(&decls[at..]);
    (out, moved)
}

/// The API's traits under another name, `stubs.dovy` implementing them,
/// and the object that answers each.
fn add_stubs(unit: &mut Unit, folder: &Folder) {
    let mut glue = String::new();
    for decl in dovy_syntax::parse(&folder.decls).tree().decls().filter(|d| d.kind() == SyntaxKind::TRAIT_DECL) {
        let text = decl.text().to_string();
        let name = name_of(&decl).unwrap_or_default();
        glue.push_str(&text.replacen(&format!("trait {name}"), &format!("trait {name}Api"), 1));
        glue.push('\n');
    }
    let path = folder.dir.join("stubs.dovy");
    let stubs = std::fs::read_to_string(&path).unwrap_or_default();
    let parse = dovy_syntax::parse(&stubs);
    let mut edits: Vec<usize> = Vec::new();
    for api in &folder.apis {
        let mut answers = None;
        for decl in parse.tree().decls().filter(|d| d.kind() == SyntaxKind::CLASS_DECL) {
            let whole = decl.text().to_string();
            let head_end = decl
                .children()
                .find(|n| n.kind() == SyntaxKind::BODY)
                .map_or(whole.len(), |b| usize::from(b.text_range().start() - decl.text_range().start()));
            // The API's name among what the class extends and implements.
            let words: Vec<_> = decl
                .descendants_with_tokens()
                .filter_map(|e| e.into_token())
                .filter(|t| !t.kind().is_trivia())
                .take_while(|t| usize::from(t.text_range().start() - decl.text_range().start()) < head_end)
                .collect();
            if let Some(t) = words.iter().skip(2).find(|t| t.text() == api) {
                edits.push(t.text_range().end().into());
                let shared = words.iter().any(|t| t.text() == "shared");
                answers = name_of(&decl).map(|n| (n, shared));
            }
        }
        glue.push_str(&match answers {
            Some((class, true)) => {
                format!("lazy let __{api}Stubs: {class} = {class}()\nfun __{api}Stub(): {class} = __{api}Stubs\n")
            }
            Some((class, false)) => format!("fun __{api}Stub(): {class} = {class}()\n"),
            None => format!(
                "class __{api}None(): {api}Api {{\n{}}}\nfun __{api}Stub(): __{api}None = __{api}None()\n",
                unanswered(&folder.decls, api)
            ),
        });
    }
    edits.sort_unstable();
    let mut text = stubs.clone();
    for at in edits.into_iter().rev() {
        text.insert_str(at, "Api");
    }
    if !text.is_empty() {
        let read = folder.read(&text);
        add_file(unit, crate::project::display(&path), path, read.text);
    }
    add_file(unit, "<script>/stubs.dovy".into(), PathBuf::from("<script>/stubs.dovy"), glue);
    if let Some(f) = unit.files.last_mut() {
        f.generated = true;
    }
}

/// The functions of an API no class of `stubs.dovy` implements.
fn unanswered(decls: &str, api: &str) -> String {
    let mut out = String::new();
    for decl in dovy_syntax::parse(decls).tree().decls().filter(|d| name_of(d).as_deref() == Some(api)) {
        let body = decl.children().find(|n| n.kind() == SyntaxKind::BODY);
        for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == SyntaxKind::FUN_DECL) {
            let text = fun.text().to_string();
            let from = text.find("fun ").unwrap_or(0);
            out.push_str(&format!(
                "    {} {{\n        fail(\"nothing answers `{api}`: write a class that implements it in `stubs.dovy`, beside the scripts\")\n    }}\n",
                text[from..].trim_end()
            ));
        }
    }
    out
}

/// The packages `wants` name (`text.slug,format`) as Dovy source.
fn sources(wants: &[String], runs: bool) -> String {
    let table = table();
    let mut names: Vec<(String, Vec<String>)> = Vec::new();
    for w in wants {
        let Some((pkg, used)) = w.split_once('.') else { continue };
        if !names.iter().any(|(p, _)| p == pkg) {
            names.push((pkg.to_string(), Vec::new()));
        }
        let Some((_, all)) = names.iter_mut().find(|(p, _)| p == pkg) else { continue };
        for u in used.split(',').filter(|u| !u.is_empty()) {
            if !all.iter().any(|a| a == u) {
                all.push(u.to_string());
            }
        }
    }
    let mut out = String::new();
    if runs {
        out.push_str("import json\nimport script\n\n");
    }
    out.push_str("const __dovyNone: String = \"\\u{0}-\"\n");
    for (pkg, used) in names {
        // An editor offers what the package has, not only what is used.
        out.push_str(&format!("pub class {pkg} {{\n"));
        for (name, line) in &table {
            let Some((p, member)) = name.split_once('.') else { continue };
            if p == pkg && (!runs || used.iter().any(|u| u == member)) {
                out.push_str(&format!("    pub static {}\n", with_call(line, p, member, runs)));
            }
        }
        out.push_str("}\n");
    }
    out
}

/// A line of the table with its call written out.
fn with_call(line: &str, pkg: &str, name: &str, runs: bool) -> String {
    let Some((head, call)) = line.split_once("= @") else { return line.to_string() };
    let Some((ty, args)) = call.split_once('(') else { return line.to_string() };
    if !runs {
        return format!("{head}{{ fail(\"`{pkg}.{name}` is answered by the host\") }}");
    }
    let args = args.strip_suffix(')').unwrap_or(args);
    let args: Vec<String> = args.split(", ").filter(|a| !a.is_empty()).map(|a| format!("json.encode({a})")).collect();
    let send = format!("script.packageCall(\"{pkg}\", \"{name}\", [{}])", args.join(", "));
    let wrong = format!("fail(\"`{pkg}.{name}` gave another value\")");
    if let Some(ok) = ty.strip_prefix('!') {
        let value = if ok == "Unit" {
            "()".to_string()
        } else {
            format!("json.decode<{ok}>(t.drop(6).dropLast(1)).ok() ?? {wrong}")
        };
        return format!(
            "{head}{{\n        let t = {send}\n        if t.startsWith(\"[\\\"Ok\\\",\") {{\n            return Ok({value})\n        }}\n        return Err(json.decode<String>(t.drop(7).dropLast(1)).ok() ?? {wrong})\n    }}"
        );
    }
    if let Some(some) = ty.strip_suffix('?') {
        return format!(
            "{head}{{\n        let t = {send}\n        return if t == \"null\" {{ null }} else {{ json.decode<{some}>(t).ok() }}\n    }}"
        );
    }
    format!("{head}= json.decode<{ty}>({send}).ok() ?? {wrong}")
}

/// The scripts of `dir`, but `stubs.dovy`.
pub fn scripts(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "dovy") && p.file_name().is_some_and(|n| n != "stubs.dovy"))
        .collect();
    files.sort();
    Ok(files)
}

/// `dovy check DIR` for a folder of scripts: each script against the API
/// file and the packages allowed. Prints the problems; false when there
/// are any.
pub fn check(dir: &Path) -> Result<bool, crate::Failure> {
    let folder = settings(dir)?;
    let files = scripts(dir)?;
    let stubs = dir.join("stubs.dovy");
    let mut clean = true;
    for file in files.iter().chain(stubs.is_file().then_some(&stubs)) {
        match crate::frontend(Some(file), &std::env::temp_dir()) {
            Ok(_) => {}
            Err(crate::Failure::Reported) => clean = false,
            Err(e) => return Err(e),
        }
    }
    if clean {
        println!(
            "{} script{} checked against {}",
            files.len(),
            if files.len() == 1 { "" } else { "s" },
            folder.api.as_deref().unwrap_or("no API")
        );
    }
    Ok(clean)
}

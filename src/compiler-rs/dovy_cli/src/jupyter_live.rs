// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The live session of a notebook (chapter 18.7): one process that stays
//! between the cells, so a new cell runs only its own statements, and the
//! values, open files and running tasks of the earlier ones are still
//! there.
//!
//! - `dovy jupyter host` builds that process: `jupyter.live.serve()`
//!   linked with the whole runtime, whose symbols it exports.
//! - `dovy jupyter build` compiles one cell into a shared library that
//!   calls the runtime of the process. Its source holds the notebook's
//!   imports and declarations, the earlier values the cell names, read by
//!   name (`jupyter.live.__kept`), the cell's statements, and calls that
//!   keep what it binds.
//! - What the libraries share though compiled apart (`lazy let`s, classes)
//!   is found by name too: `dovy_mir::lower::lower_for`.
//!
//! The directory `--state` holds the cells kept (`cell-NNNNN.dovy`) and
//! `session`, the values kept. A build writes what they become as
//! `cell.new` and `session.new`; the kernel puts those in place once the
//! cell has run, so a cell that fails leaves the session as it was.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::process::{Command, ExitCode};

use dovy_hir::live;
use dovy_syntax::{SyntaxKind, SyntaxNode, TextRange};

use crate::jupyter::{Parts, import_key, kept, split, stdin};
use crate::{Failure, project, targets};

/// A value the session keeps.
#[derive(Clone, PartialEq, Debug)]
struct Binding {
    /// `let`, `var`, or `use` for one its cell opened with `use`.
    kind: &'static str,
    name: String,
    /// The number of the build that declared it.
    number: u32,
    /// What its type is (`live::type_key`), how a cell writes it, and the
    /// packages that text names.
    key: String,
    source: String,
    packages: Vec<String>,
}

impl Binding {
    fn slot(&self) -> String {
        format!("{}@{}", self.name, self.number)
    }
}

/// The file `session`: a line for each value, for each type a trait value
/// holds and each trait type cast to, and for each `lazy let` with the
/// number of the build that declared it.
#[derive(Clone, Default)]
struct Session {
    values: Vec<Binding>,
    lazy: HashMap<String, u32>,
    traits: Vec<Carried>,
}

/// What the cells to come must know of the trait values of earlier ones;
/// `on` unless a cell cannot write its type.
#[derive(Clone, Debug, PartialEq)]
struct Carried {
    cast: bool,
    on: bool,
    key: String,
    source: String,
    packages: Vec<String>,
}

impl Session {
    fn read(state: &Path) -> Session {
        let mut out = Session::default();
        for line in std::fs::read_to_string(state.join("session")).unwrap_or_default().lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f[..] {
                ["lazy", name, n] => {
                    out.lazy.insert(name.into(), n.parse().unwrap_or(0));
                }
                [kind @ ("held" | "cast"), on, key, source, packages] => out.traits.push(Carried {
                    cast: kind == "cast",
                    on: on == "on",
                    key: key.into(),
                    source: source.into(),
                    packages: packages.split_whitespace().map(String::from).collect(),
                }),
                [kind, name, n, key, source, packages] => out.values.push(Binding {
                    kind: ["let", "var", "use"].into_iter().find(|k| *k == kind).unwrap_or("let"),
                    name: name.into(),
                    number: n.parse().unwrap_or(0),
                    key: key.into(),
                    source: source.into(),
                    packages: packages.split_whitespace().map(String::from).collect(),
                }),
                _ => {}
            }
        }
        out
    }

    fn text(&self) -> String {
        let mut out = String::new();
        for b in &self.values {
            let packages = b.packages.join(" ");
            out.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{packages}\n", b.kind, b.name, b.number, b.key, b.source));
        }
        for t in &self.traits {
            let (kind, on) = (if t.cast { "cast" } else { "held" }, if t.on { "on" } else { "off" });
            out.push_str(&format!("{kind}\t{on}\t{}\t{}\t{}\n", t.key, t.source, t.packages.join(" ")));
        }
        let mut lazy: Vec<_> = self.lazy.iter().collect();
        lazy.sort();
        for (name, n) in lazy {
            out.push_str(&format!("lazy\t{name}\t{n}\n"));
        }
        out
    }
}

/// The source of a cell's library.
#[derive(Default)]
struct Source {
    text: String,
    /// The lines written around the cell, and the value each is for.
    made: Vec<(TextRange, String)>,
    /// The new cell's own text, whose warnings are shown.
    own: Vec<TextRange>,
}

impl Source {
    fn own(&mut self, text: &str) {
        let start = self.text.len() as u32;
        self.text.push_str(text);
        self.own.push(TextRange::new(start.into(), (self.text.len() as u32).into()));
    }

    fn line(&mut self, name: &str, text: &str) {
        let start = self.text.len() as u32;
        self.text.push_str(text);
        self.made.push((TextRange::new(start.into(), (self.text.len() as u32).into()), name.to_string()));
        self.text.push('\n');
    }
}

/// What checking a cell's library needs besides its files, and finds.
pub(crate) struct Check {
    source: Source,
    /// The numbers of the `lazy let`s, for the lowering.
    pub lazy: HashMap<String, u32>,
    /// The type key each earlier value named was kept with, by its slot.
    expected: HashMap<String, String>,
    /// The values to leave out of the next attempt, and why.
    refused: Vec<(String, String)>,
    /// The type of each value kept: its slot, key, text and packages.
    found: Vec<(String, String, String, Vec<String>)>,
}

impl Check {
    /// Whether a diagnostic is about the lines around the cell; their
    /// values are then left out, and the cell is built again without them.
    pub fn refuses(&mut self, diags: &[dovy_hir::Diagnostic]) -> bool {
        for d in diags.iter().filter(|d| d.file == 0) {
            if let Some((_, name)) = self.source.made.iter().find(|(r, _)| r.contains_range(d.range))
                && !self.refused.iter().any(|(n, _)| n == name)
            {
                self.refused.push((name.clone(), d.message.clone()));
            }
        }
        !self.refused.is_empty()
    }

    /// Reads the types of the values the cell keeps and uses; false when
    /// one it uses was kept with another type.
    pub fn accepts(&mut self, hir: &dovy_hir::Hir) -> bool {
        for u in live::uses(hir) {
            let key = live::type_key(hir, &hir.tys, u.ty);
            let name = u.key.split('@').next().unwrap_or_default().to_string();
            if u.call == "__keep" {
                let mut packages = Vec::new();
                match live::type_source(hir, &hir.tys, u.ty, "", &mut packages) {
                    Some(text) => self.found.push((u.key, key, text, packages)),
                    None => self.refused.push((name, "its type has no name".into())),
                }
            } else if self.expected.get(&u.key).is_some_and(|k| *k != key) {
                self.refused.push((name, "its type was declared again".into()));
            }
        }
        self.refused.is_empty()
    }

    /// Whether to show a warning: only the new cell's own.
    pub fn shows(&self, d: &dovy_hir::Diagnostic) -> bool {
        d.file == 0 && self.source.own.iter().any(|r| r.contains_range(d.range))
    }
}

/// A value a cell binds.
struct Bound {
    kind: &'static str,
    name: String,
    /// The variable that holds the `Kept` of a `var`; none for one kept by
    /// a copy when the cell ends.
    shared: bool,
}

/// The values `stmt`, at the top of a cell, binds, and the statement as
/// the library has it: a `var` lives in a `Kept` from the start, and a
/// `use` stays open after the cell.
fn binding(stmt: &SyntaxNode) -> (Vec<Bound>, String) {
    let text = stmt.text().to_string();
    let base = usize::from(stmt.text_range().start());
    let token = |kind: SyntaxKind| {
        stmt.children_with_tokens()
            .filter_map(|t| t.into_token())
            .find(|t| t.kind() == kind)
            .map(|t| (usize::from(t.text_range().start()) - base, usize::from(t.text_range().end()) - base))
    };
    if stmt.kind() == SyntaxKind::USE_STMT {
        let name = stmt.descendants().find(|n| n.kind() == SyntaxKind::NAME);
        let (Some(name), Some((from, to)), Some((eq, _))) = (name, token(SyntaxKind::USE_KW), token(SyntaxKind::EQ))
        else {
            return (Vec::new(), text);
        };
        if usize::from(name.text_range().start()) - base > eq {
            return (Vec::new(), text);
        }
        let bound = Bound { kind: "use", name: name.text().to_string(), shared: false };
        return (vec![bound], format!("{}let{}", &text[..from], &text[to..]));
    }
    if stmt.kind() != SyntaxKind::LOCAL_DECL {
        return (Vec::new(), text);
    }
    let var = token(SyntaxKind::VAR_KW).is_some();
    let kind = if var { "var" } else { "let" };
    let Some(pat) = stmt.children().next() else { return (Vec::new(), text) };
    let names: Vec<String> =
        pat.descendants().filter(|n| n.kind() == SyntaxKind::NAME).map(|n| n.text().to_string()).collect();
    if var
        && pat.kind() == SyntaxKind::BIND_PAT
        && names.len() == 1
        && let Some((eq, value)) = token(SyntaxKind::EQ)
    {
        let name = &names[0];
        let ty = token(SyntaxKind::COLON).map(|(_, c)| text[c..eq].trim());
        let args = ty.map(|t| format!("<{t}>")).unwrap_or_default();
        let declared = ty.map(|t| format!(": {t}")).unwrap_or_default();
        let text = format!(
            "let __v_{name} = __live.Kept{args}({})\nvar {name}{declared} = __v_{name}.value",
            text[value..].trim()
        );
        return (vec![Bound { kind, name: name.clone(), shared: true }], text);
    }
    (names.into_iter().filter(|n| n != "_").map(|name| Bound { kind, name, shared: false }).collect(), text)
}

/// Whether `text` holds `name` as a word.
fn mentions(text: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(name).any(|(i, _)| {
        !text[..i].chars().next_back().is_some_and(word) && !text[i + name.len()..].chars().next().is_some_and(word)
    })
}

/// The library's source for the cell `new` after `cells`, without the
/// values `left`; with the values the cell binds.
fn compose(
    cells: &[Parts],
    new: &Parts,
    session: &Session,
    number: u32,
    left: &BTreeSet<String>,
) -> (Source, Vec<Bound>) {
    let mut out = Source::default();
    let mut body = String::new();
    let mut bound: Vec<Bound> = Vec::new();
    let mut stmts = Vec::new();
    for (i, s) in new.stmts.iter().enumerate() {
        let (names, text) = binding(s);
        body.push_str(&text);
        body.push('\n');
        bound.extend(names);
        let shown = i + 1 == new.stmts.len() && new.last_is_expr;
        stmts.push(if shown { format!("jupyter.show(\n{}\n)", text.trim()) } else { text.trim().to_string() });
    }
    bound.retain(|b| !left.contains(&b.name));
    let used: Vec<&Binding> =
        session.values.iter().filter(|b| !left.contains(&b.name) && mentions(&body, &b.name)).collect();
    let again: Vec<&Binding> =
        session.values.iter().filter(|b| !left.contains(&b.name) && bound.iter().any(|n| n.name == b.name)).collect();

    // A type declared again is written as before, and is now the new one.
    let mut told = BTreeSet::new();
    let traits: Vec<(usize, &Carried)> =
        session.traits.iter().enumerate().filter(|(_, t)| t.on && told.insert((t.cast, &t.source))).collect();
    let mut imports = vec!["import jupyter".to_string(), "import jupyter.live as __live".to_string()];
    let packages = used.iter().chain(&again).flat_map(|b| &b.packages);
    for p in packages.chain(traits.iter().flat_map(|(_, t)| &t.packages)) {
        imports.push(format!("import {p} as {}", live::alias(p)));
    }
    let mut decls: Vec<(&str, &str, bool)> = Vec::new();
    for (parts, own) in cells.iter().map(|c| (c, false)).chain([(new, true)]) {
        imports.extend(parts.imports.iter().cloned());
        for (key, text) in &parts.decls {
            match decls.iter_mut().find(|d| d.0 == key) {
                Some(d) => *d = (key, text, own),
                None => decls.push((key, text, own)),
            }
        }
    }
    let mut seen = BTreeSet::new();
    for i in imports.into_iter().filter(|i| seen.insert(import_key(i))) {
        out.text.push_str(&i);
        out.text.push('\n');
    }
    out.text.push('\n');
    for (_, text, own) in decls {
        if own {
            out.own(text.trim());
        } else {
            out.text.push_str(text.trim());
        }
        out.text.push_str("\n\n");
    }
    for (i, t) in traits {
        let name = if t.cast { "__cast" } else { "__held" };
        out.line(&format!("#{i}"), &format!("fun {name}{i}(x: {}) {{}}", t.source));
    }
    out.text.push_str("fun __cell(args: List<String>): Result<Unit> {\n");
    for b in used {
        let (name, ty, slot) = (&b.name, &b.source, b.slot());
        if b.kind == "var" {
            out.line(name, &format!("let __v_{name} = __live.__kept<{ty}>(\"{slot}\")"));
            out.line(name, &format!("var {name}: {ty} = __v_{name}.value"));
        } else {
            out.line(name, &format!("let {name}: {ty} = __live.__kept<{ty}>(\"{slot}\").value"));
        }
    }
    // A block of its own, so that the cell may bind a name again.
    out.text.push_str("if true {\n");
    for s in stmts {
        out.own(&s);
        out.text.push('\n');
    }
    for b in &bound {
        let name = &b.name;
        let kept = if b.shared { format!("__v_{name}") } else { format!("__live.Kept({name})") };
        out.line(name, &format!("__live.__keep(\"{name}@{number}\", {kept})"));
    }
    for b in again {
        // An error here is about the earlier value, which is only not let
        // go of then.
        out.line(&b.slot(), &format!("__live.__drop<{}>(\"{}\", {})", b.source, b.slot(), b.kind == "use"));
    }
    out.text.push_str("}\nreturn Ok(Unit)\n}\n\nfun main() {\n__live.__run { __cell([]) }\n}\n");
    (out, bound)
}

/// Whether this system loads cells into a running process.
fn supported() -> Result<(), String> {
    if cfg!(any(target_os = "macos", target_os = "linux")) && !targets::cross() && !targets::current().ends_with("musl")
    {
        return Ok(());
    }
    Err("a notebook's cells do not run in one process on this system".into())
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn load(file: &Path, state: &Path) -> Result<project::Unit, String> {
    project::load(Some(file), targets::current(), state, &crate::deps_options())
}

fn plain() -> crate::Extra {
    crate::Extra { explain: None, profile: dovy_codegen::Profile::None, cpu: None }
}

/// `dovy jupyter host`: builds the session's process and prints its path.
pub fn host(state: &Path) -> Result<ExitCode, Failure> {
    supported()?;
    std::fs::create_dir_all(state).map_err(|e| format!("cannot create {}: {e}", state.display()))?;
    let file = state.join("session_host.dovy");
    write(&file, "import jupyter.live as live\n\nfun main() = live.serve()\n")?;
    let unit = load(&file, state)?;
    let program = crate::check_and_lower(&unit, None, None)?;
    let (object, runtime, _held) = crate::emit_object(&unit, &program, false, &plain())?;
    // A later cell may import `crypto`, whose runtime has everything the
    // plain one has.
    if let Ok(bytes) = targets::crypto_runtime(targets::current()) {
        crate::write_if_changed(&runtime, bytes)?;
    }
    let mut cmd = Command::new(std::env::var("DOVY_LINKER").unwrap_or_else(|_| "cc".into()));
    cmd.arg(&object);
    // All of the runtime, not only what the host calls.
    if cfg!(target_os = "macos") {
        cmd.arg(format!("-Wl,-force_load,{}", runtime.display())).arg("-Wl,-export_dynamic");
    } else {
        cmd.arg("-Wl,--whole-archive").arg(&runtime).arg("-Wl,--no-whole-archive");
        cmd.args(["-rdynamic", "-lm", "-ldl", "-lpthread"]);
    }
    link(cmd.arg("-o").arg(&unit.executable))?;
    println!("{}", unit.executable.display());
    Ok(ExitCode::SUCCESS)
}

fn link(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("cannot run the linker: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!("linking failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
}

/// `dovy jupyter build`: compiles the cell on the standard input into a
/// library for the session's process and prints its path; nothing for an
/// empty cell.
pub fn build(state: &Path) -> Result<ExitCode, Failure> {
    supported()?;
    let new = stdin()?;
    if new.trim().is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    let texts = kept(state)?;
    let mut cells = Vec::new();
    for (i, text) in texts.iter().chain([&new]).enumerate() {
        match split(text, i + 1) {
            Ok(p) => cells.push(p),
            Err(e) => {
                eprintln!("{e}");
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    let new_parts = cells.pop().unwrap_or_default();
    std::fs::create_dir_all(state).map_err(|e| format!("cannot create {}: {e}", state.display()))?;
    // Each build has a number of its own, whether its cell is kept or not:
    // the process keeps what it loaded under that name.
    let counter = state.join("builds");
    let number = std::fs::read_to_string(&counter).ok().and_then(|n| n.trim().parse::<u32>().ok()).unwrap_or(0) + 1;
    write(&counter, &format!("{number}\n"))?;

    let mut session = Session::read(state);
    // A declaration takes the name from a value.
    let declared: Vec<&str> = new_parts.decls.iter().filter_map(|(k, _)| k.split_once(' ')).map(|(_, n)| n).collect();
    session.values.retain(|b| !declared.contains(&b.name.as_str()));
    for (key, _) in &new_parts.decls {
        if let Some(name) = key.strip_prefix("LET_DECL ") {
            session.lazy.insert(name.to_string(), number);
        }
    }

    let file = state.join("notebook.dovy");
    let mut left = BTreeSet::new();
    // About the cell's own values: shown when nothing else is wrong.
    let mut notes = Vec::new();
    let (unit, program, check, bound) = loop {
        let (source, bound) = compose(&cells, &new_parts, &session, number, &left);
        write(&file, &source.text)?;
        let expected = session.values.iter().map(|b| (b.slot(), b.key.clone())).collect();
        let mut check = Check { source, lazy: session.lazy.clone(), expected, refused: Vec::new(), found: Vec::new() };
        let unit = load(&file, state)?;
        match crate::check_and_lower(&unit, None, Some(&mut check)) {
            Ok(program) => break (unit, program, check, bound),
            Err(Failure::Reported) if !check.refused.is_empty() => {
                for (name, why) in std::mem::take(&mut check.refused) {
                    if let Some(i) = name.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()) {
                        session.traits[i].on = false;
                        continue;
                    }
                    // `name@number`: only the letting go of an old value.
                    match name.split_once('@') {
                        Some((_, _)) => session.values.retain(|b| b.slot() != name),
                        None => {
                            let note = format!("note: `{name}` is not kept: {why}");
                            if session.values.iter().any(|b| b.name == name) {
                                eprintln!("{note}");
                            } else {
                                notes.push(note);
                            }
                            session.values.retain(|b| b.name != name);
                            left.insert(name);
                        }
                    }
                }
            }
            Err(Failure::Reported) => return Ok(ExitCode::FAILURE),
            Err(e) => return Err(e),
        }
    };
    for note in notes {
        eprintln!("{note}");
    }
    let (object, _, _held) = crate::emit_object(&unit, &program, false, &plain())?;
    let lib = state.join(format!("cell-{number:05}.{}", if cfg!(target_os = "macos") { "dylib" } else { "so" }));
    let mut cmd = Command::new(std::env::var("DOVY_LINKER").unwrap_or_else(|_| "cc".into()));
    cmd.arg("-shared").arg("-o").arg(&lib).arg(&object);
    if cfg!(target_os = "macos") {
        // The runtime's symbols are the process's, found at load.
        cmd.args(["-undefined", "dynamic_lookup"]);
    } else {
        // The library's own functions, never the host's of the same name.
        cmd.args(["-Wl,-Bsymbolic", "-lm"]);
    }
    link(cmd.args(crate::link_libs(&unit, None)?))?;

    for b in &bound {
        session.values.retain(|v| v.name != b.name);
        let slot = format!("{}@{number}", b.name);
        if let Some((_, key, source, packages)) = check.found.iter().find(|f| f.0 == slot) {
            session.values.push(Binding {
                kind: b.kind,
                name: b.name.clone(),
                number,
                key: key.clone(),
                source: source.clone(),
                packages: packages.clone(),
            });
        }
    }
    // A package the notebook does not name itself may be one it cannot.
    let standard = crate::stdlib::modules();
    let named = |p: &String| {
        standard.contains(p.split('.').next().unwrap_or(p))
            || cells.iter().chain([&new_parts]).flat_map(|c| &c.imports).any(|i| mentions(i, p))
    };
    for t in &program.live {
        if !session.traits.iter().any(|s| s.cast == t.cast && s.key == t.key) && t.packages.iter().all(named) {
            session.traits.push(Carried {
                cast: t.cast,
                on: true,
                key: t.key.clone(),
                source: t.source.clone(),
                packages: t.packages.clone(),
            });
        }
    }
    write(&state.join("session.new"), &session.text())?;
    write(&state.join("cell.new"), &new)?;
    println!("{}", lib.display());
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(kind: &'static str, name: &str) -> Binding {
        Binding { kind, name: name.into(), number: 1, key: "Int".into(), source: "Int".into(), packages: Vec::new() }
    }

    #[test]
    fn a_cell_reads_only_the_values_it_names_and_keeps_its_own() {
        let session =
            Session { values: vec![value("let", "x"), value("var", "n"), value("let", "far")], ..Default::default() };
        let cells = vec![split("fun f(): Int = 1\nprint(\"once\")\n", 1).unwrap()];
        let new = split("let y = x + 1\nvar m: Int = n\nn += 1\nx\n", 2).unwrap();
        let (s, bound) = compose(&cells, &new, &session, 7, &BTreeSet::new());
        assert!(!s.text.contains("once") && !s.text.contains("far"), "{}", s.text);
        for line in [
            "fun f(): Int = 1",
            "let x: Int = __live.__kept<Int>(\"x@1\").value",
            "var n: Int = __v_n.value",
            "let __v_m = __live.Kept<Int>(n)",
            "__live.__keep(\"y@7\", __live.Kept(y))",
            "__live.__keep(\"m@7\", __v_m)",
            "jupyter.show(\nx\n)",
        ] {
            assert!(s.text.contains(line), "{line} in {}", s.text);
        }
        assert_eq!(bound.len(), 2);
    }

    #[test]
    fn a_session_reads_back_as_written() {
        let mut s = Session { values: vec![value("use", "f")], ..Default::default() };
        s.values[0].packages = vec!["fs".into(), "net.http".into()];
        s.lazy.insert("config".into(), 3);
        s.traits = vec![carried(true, "any Scored"), Carried { on: false, ..carried(false, "List<Int>") }];
        let dir = std::env::temp_dir().join(format!("dovy-session-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("session"), s.text()).unwrap();
        let back = Session::read(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((back.values, back.lazy, back.traits), (s.values, s.lazy, s.traits));
    }

    fn carried(cast: bool, source: &str) -> Carried {
        Carried { cast, on: true, key: format!("{source}#1"), source: source.into(), packages: vec!["fs".into()] }
    }

    #[test]
    fn a_cell_declares_what_earlier_trait_values_hold_once() {
        let off = Carried { on: false, ..carried(false, "Secret<Int>") };
        let again = Carried { key: "Box<Int>#2".into(), ..carried(false, "Box<Int>") };
        let traits = vec![carried(false, "Box<Int>"), off, carried(true, "any Scored"), again];
        let new = split("1\n", 1).unwrap();
        let (s, _) = compose(&[], &new, &Session { traits, ..Default::default() }, 2, &BTreeSet::new());
        assert!(s.text.contains("fun __held0(x: Box<Int>) {}\nfun __cast2(x: any Scored) {}\n"), "{}", s.text);
        assert!(s.text.contains("import fs as __t_fs") && !s.text.contains("Secret"), "{}", s.text);
        assert_eq!(s.text.matches("Box<Int>").count(), 1);
        assert_eq!(s.made.iter().map(|m| m.1.as_str()).collect::<Vec<_>>(), ["#0", "#2"]);
    }

    #[test]
    fn names_are_words() {
        assert!(mentions("print(\"$x\")", "x") && mentions("x", "x"));
        assert!(!mentions("xs + max", "x"));
    }
}

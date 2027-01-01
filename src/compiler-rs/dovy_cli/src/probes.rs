// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What `dovy check --compatibility` asks the checker about the values a
//! caller holds (chapter 33.5). The language does things with a value that
//! no signature says: it runs the `close()` of what the value holds, writes
//! its `show()`, compares it field by field. So each version is checked
//! with a few functions more, a line each after the text of the file that
//! declares the type: one lets go of a value, one shows it, one uses it as
//! a key. What such a function does is what a caller's would, and one that
//! does not compile is something a caller cannot do.
//!
//! The compiler written in Dovy has the same (`src/compiler/src/driver/probes.dovy`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::api::{Decl, Surface};

/// The variable naming the directory of the lines to add, a file for each
/// file of `src/` that has some.
pub const PLACE: &str = "DOVY_PROBES";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    LetGo,
    Show,
    Equal,
    Less,
    Key,
    Share,
    Each,
}

const KINDS: [Kind; 7] = [Kind::LetGo, Kind::Show, Kind::Equal, Kind::Less, Kind::Key, Kind::Share, Kind::Each];

impl Kind {
    /// The function that asks, `n` being its number and `t` the type.
    fn text(self, n: usize, t: &str) -> String {
        let f = format!("fun __probe{n}");
        match self {
            Kind::LetGo => format!("{f}(f: () -> {t}) {{ let _x = f() }}"),
            Kind::Show => format!("{f}(x: {t}): String = \"$x\""),
            Kind::Equal => format!("{f}(a: {t}, b: {t}): Bool = a == b"),
            Kind::Less => format!("{f}(a: {t}, b: {t}): Bool = a < b"),
            Kind::Key => format!("{f}(m: Map<{t}, Int>, x: {t}): Int? = m[x]"),
            Kind::Share => format!("{f}(x: {t}) {{ let _f: shared () -> Unit = {{ let _y = x }} }}"),
            Kind::Each => format!("{f}(x: {t}) {{ for _ in x {{}} }}"),
        }
    }

    fn does(self) -> &'static str {
        match self {
            Kind::LetGo => "letting go of one",
            Kind::Show => "showing one",
            Kind::Equal => "`==` on two",
            Kind::Less => "`<` on two",
            Kind::Key => "using one as a key",
            Kind::Share => "giving one to another task",
            Kind::Each => "a `for` over one",
        }
    }

    /// What is said of a type that no longer can.
    pub fn refused(self) -> &'static str {
        match self {
            Kind::LetGo => "can no longer be held",
            Kind::Show => "can no longer be shown",
            Kind::Equal => "can no longer be compared with `==`",
            Kind::Less => "can no longer be compared with `<`",
            Kind::Key => "can no longer be a key of a map",
            Kind::Share => "can no longer be given to another task",
            Kind::Each => "can no longer be gone over with `for`",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Probe {
    /// The declaration it asks about, as the surface names it.
    pub name: String,
    pub kind: Kind,
    /// The type is what `name` gives, not `name` itself.
    given: bool,
    file: String,
    ty: String,
}

impl Probe {
    pub fn does(&self) -> &'static str {
        if self.given { "letting go of what it gives" } else { self.kind.does() }
    }
}

/// The probes of two versions, the same ones for each: of the types that
/// both have, then of what their functions and properties give. One whose
/// signature changed was told already.
pub fn of(old: &Surface, new: &Surface) -> (Vec<Probe>, Vec<Probe>) {
    let mut out = (Vec::new(), Vec::new());
    let is_type = |d: &Decl| d.fun.ret.is_empty() && !d.signature.split(' ').any(|w| w == "get");
    let both = |given: bool| {
        old.iter().filter_map(move |(path, all)| match (&all[..], new.get(path).map(Vec::as_slice)) {
            ([a], Some([b])) if a.signature == b.signature && is_type(a) != given => Some((path, a, b)),
            _ => None,
        })
    };
    let mut asked: BTreeSet<(String, String)> = BTreeSet::new();
    for given in [false, true] {
        for (path, a, b) in both(given) {
            let (Some(t), Some(u)) = (&a.held, &b.held) else { continue };
            // The same type in one file is asked about once.
            if !asked.insert((a.file.clone(), t.clone())) || given && plain(t) {
                continue;
            }
            for kind in KINDS.iter().take(if given { 1 } else { KINDS.len() }) {
                let one = |d: &Decl, ty: &str| Probe {
                    name: path.clone(),
                    kind: *kind,
                    given,
                    file: d.file.clone(),
                    ty: ty.to_string(),
                };
                out.0.push(one(a, t));
                out.1.push(one(b, u));
            }
        }
    }
    out
}

/// Whether letting go of a value of the type `t` runs nothing.
fn plain(t: &str) -> bool {
    ["Int", "Bool", "String", "Char", "f64", "f32", "Unit", "( )"].contains(&t.trim_end_matches(" ?"))
}

/// The probe on each line that was added, by the file and the line.
pub type Lines = BTreeMap<(String, usize), usize>;

/// Writes the probes `asked` to a directory made for it, for [`PLACE`].
pub fn write(
    files: &[(String, String)],
    probes: &[Probe],
    asked: &[usize],
) -> Result<(tempfile::TempDir, Lines), String> {
    let failed = |e: std::io::Error| format!("cannot write a temporary file: {e}");
    let dir = tempfile::tempdir().map_err(failed)?;
    let mut lines = Lines::new();
    for (file, text) in files {
        let mine: Vec<usize> = asked.iter().copied().filter(|n| probes[*n].file == *file).collect();
        if mine.is_empty() {
            continue;
        }
        let first = text.matches('\n').count() + 2;
        let mut added = String::from("\n");
        for (i, n) in mine.into_iter().enumerate() {
            added += &format!("{}\n", probes[n].kind.text(n, &probes[n].ty));
            lines.insert((file.clone(), first + i), n);
        }
        let to = dir.path().join(file);
        to.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&to, added))
            .map_err(failed)?;
    }
    Ok((dir, lines))
}

/// The probes that the errors `said` are in.
pub fn refused(said: &str, lines: &Lines) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let mut error = false;
    for l in said.lines() {
        error = (error || l.starts_with("error: ")) && !l.starts_with("warning: ");
        let Some(place) = l.trim_start().strip_prefix("--> ").filter(|_| error) else { continue };
        let mut parts = place.rsplitn(3, ':');
        let (Some(_), Some(line), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(line) = line.parse::<usize>() else { continue };
        let path = path.replace('\\', "/");
        let at = lines.iter().filter(|((_, l), _)| *l == line);
        out.extend(at.filter(|((f, _), _)| path.ends_with(&format!("src/{f}"))).map(|(_, n)| *n));
    }
    out
}

/// How many errors are shown: all of them when there are probes, each being
/// an answer.
pub fn shown(most: usize) -> usize {
    if std::env::var_os(PLACE).is_some() { usize::MAX } else { most }
}

/// Adds the lines [`write`] wrote to the files of the project being checked.
pub fn add(unit: &mut crate::project::Unit) {
    let (Some(dir), Some(root)) = (std::env::var_os(PLACE), unit.root.clone()) else { return };
    let src = std::path::absolute(root.join("src")).unwrap_or_else(|_| root.join("src"));
    for f in &mut unit.files {
        if let Ok(at) = f.path.strip_prefix(&src)
            && let Ok(added) = std::fs::read_to_string(Path::new(&dir).join(at))
        {
            f.text += &added;
        }
    }
}

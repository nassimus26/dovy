// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `import wit "wasi:http/types"` and the functions a component gives,
//! `@Export("wasi:http/incoming-handler#handle")` (chapter 23.5).
//!
//! What reads WIT files, writes the bindings and makes the component is
//! written in Dovy (`compiler/src/driver/wit*.dovy`), the same for both
//! compilers. This one compiles it with itself the first time it is asked
//! for, into `~/.dovy/tools`, and then runs it.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_syntax::ast::ForeignImport;

use crate::project::{File, Unit};

/// The tool's files.
const TOOL: [(&str, &str); 6] = [
    ("wit.dovy", include_str!("../../../compiler/src/driver/wit.dovy")),
    ("witbind.dovy", include_str!("../../../compiler/src/driver/witbind.dovy")),
    ("witcomponent.dovy", include_str!("../../../compiler/src/driver/witcomponent.dovy")),
    ("witmain.dovy", include_str!("../../../compiler/src/driver/witmain.dovy")),
    ("wasi.wit", include_str!("../../../compiler/src/driver/wasi.wit")),
    (
        "main.dovy",
        r#"import fs

fun main(args: List<String>): Int {
    let answer = match fs.readText(args[0]) {
        Ok(request) -> witAsked(request)
        Err(e)      -> Err(e.message)
    }
    return match answer {
        Ok(text) -> {
            print(text.trimEnd())
            0
        }
        Err(e)   -> {
            printError(e)
            1
        }
    }
}
"#,
    ),
];

/// Set while the tool is built.
const BUILDING: &str = "DOVY_BUILDING_WIT";

/// What of a program makes it a component.
#[derive(Clone, Default)]
pub struct Component {
    /// The lines of a request that say where its interfaces are and which
    /// files may give functions; none when the program is not one.
    known: Vec<String>,
    asked: bool,
}

impl Component {
    pub fn is_one(&self) -> bool {
        self.asked
    }
}

/// Bind the interfaces that the unit's files import with `import wit`, and
/// the functions that they give.
pub fn add_bindings(unit: &mut Unit) -> Result<(), String> {
    // The tool itself is no component.
    if std::env::var_os(BUILDING).is_some() {
        return Ok(());
    }
    let scopes = unit.file_scope.iter().copied().max().map_or(1, |m| m + 1);
    let mut whole = Component::default();
    for scope in 0..scopes {
        let mut lines: Vec<String> = Vec::new();
        let mut targets: Vec<(String, String)> = Vec::new();
        let mut first = None;
        let mut add = |l: String| {
            if !lines.contains(&l) {
                lines.push(l);
            }
        };
        for (i, f) in unit.files.iter().enumerate() {
            if f.generated || unit.file_scope.get(i).copied().unwrap_or(0) != scope {
                continue;
            }
            let gives = gives(&f.text);
            let mut here: Vec<String> = Vec::new();
            if f.text.contains("wit") {
                for decl in unit.scan_parse(i).tree().decls() {
                    let Some(imp) = ForeignImport::of(&decl).filter(|imp| imp.lang == "wit") else { continue };
                    let package = imp.package();
                    here.push(format!("import\t{}\t{package}", imp.target));
                    if !targets.iter().any(|t| t.1 == package) {
                        targets.push((imp.target, package));
                    }
                }
            }
            if here.is_empty() && !gives {
                continue;
            }
            first.get_or_insert(i);
            add(format!("wit\t{}", folder(&f.path).display()));
            here.into_iter().for_each(&mut add);
            if gives {
                add(format!("file\t{}\t{}", absolute(&f.path).display(), f.package));
            }
        }
        let Some(first) = first else { continue };
        let shown = unit.files[first].display.clone();
        let dir = absolute(&unit.out_dir).join("wit").join(scope.to_string());
        let answer = ask(&lines, &[format!("out\t{}", dir.display())]).map_err(|e| format!("{shown}: {e}"))?;
        for l in lines {
            if !l.starts_with("import\t") && !whole.known.contains(&l) {
                whole.known.push(l);
            }
        }
        whole.asked = true;
        let prefix = unit.scopes.get(scope).map(|s| s.prefix.clone()).unwrap_or_default();
        for line in answer.lines().filter(|l| !l.is_empty()) {
            let (path, package) = line.split_once('\t').ok_or_else(|| format!("{shown}: `import wit`: {line}"))?;
            let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
            let gives = path.ends_with(".given.dovy");
            let target = targets.iter().find(|t| t.1 == package).map_or(package, |t| &t.0);
            unit.files.push(File {
                display: if gives { format!("<what `{shown}` gives>") } else { format!("<wit \"{target}\">") },
                path: path.into(),
                text,
                package: if prefix.is_empty() || gives { package.into() } else { format!("{prefix}.{package}") },
                generated: true,
                script: false,
            });
            if !unit.file_scope.is_empty() {
                unit.file_scope.push(scope);
            }
        }
    }
    unit.wit = whole;
    Ok(())
}

/// Whether a file gives a function of a component: only a name with `#` is
/// of one.
fn gives(text: &str) -> bool {
    text.split("@Export(\"").skip(1).any(|t| t.split('"').next().is_some_and(|name| name.contains('#')))
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The folder with the WIT files of the project that `file` is in: `wit`
/// beside its `dovy.toml`, or beside a file alone.
fn folder(file: &Path) -> PathBuf {
    let file = absolute(file);
    let own = file.parent().unwrap_or(Path::new("/"));
    let root = own.ancestors().find(|d| d.join("dovy.toml").is_file()).unwrap_or(own);
    root.join("wit")
}

/// Make a component of the linked program `module`.
pub fn make(of: &Component, module: &Path, to: &Path) -> Result<(), String> {
    let more = [format!("core\t{}", absolute(module).display()), format!("to\t{}", absolute(to).display())];
    ask(&of.known, &more).map(|_| ())
}

/// The tool's answer to a request.
fn ask(lines: &[String], more: &[String]) -> Result<String, String> {
    let request = std::env::temp_dir().join(format!("dovy-wit-{}", std::process::id()));
    let text = lines.iter().chain(more).map(|l| format!("{l}\n")).collect::<String>();
    std::fs::write(&request, text).map_err(|e| format!("cannot write {}: {e}", request.display()))?;
    let out = tool().and_then(|t| Command::new(&t).arg(&request).output().map_err(|e| format!("{}: {e}", t.display())));
    let _ = std::fs::remove_file(&request);
    let out = out?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The tool, compiled if it was not yet.
fn tool() -> Result<PathBuf, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (TOOL, env!("CARGO_PKG_VERSION")).hash(&mut h);
    let dir = dovy_pkg::resolve::dovy_home().join("tools");
    let name = format!("wit-{:016x}{}", h.finish(), std::env::consts::EXE_SUFFIX);
    let exe = dir.join(&name);
    if exe.is_file() {
        return Ok(exe);
    }
    let failed = |what: &Path, e: std::io::Error| format!("cannot write {}: {e}", what.display());
    // Beside its place, so that it comes there whole.
    let work = dir.join(format!("wit-{}.tmp", std::process::id()));
    let src = work.join("src");
    std::fs::create_dir_all(&src).map_err(|e| failed(&src, e))?;
    std::fs::write(work.join("dovy.toml"), "[package]\nname = \"wit\"\nversion = \"0.1.0\"\nedition = \"2026\"\n")
        .map_err(|e| failed(&work, e))?;
    for (file, text) in TOOL {
        std::fs::write(src.join(file), text).map_err(|e| failed(&src, e))?;
    }
    let made = work.join(&name);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = Command::new(me)
        .current_dir(&work)
        .args(["build", "--release", "-o"])
        .arg(&made)
        .arg(".")
        .env(BUILDING, "1")
        .output()
        .map_err(|e| e.to_string())?;
    let done = if out.status.success() {
        std::fs::rename(&made, &exe).map_err(|e| failed(&exe, e))
    } else {
        Err(format!("cannot build what makes components:\n{}", String::from_utf8_lossy(&out.stderr).trim()))
    };
    let _ = std::fs::remove_dir_all(&work);
    done.map(|()| exe)
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Finding what to build: a project described by `dovy.toml`, or a single
//! `.dovy` file (chapter 12).

use std::path::{Path, PathBuf};

pub struct File {
    /// The path shown in diagnostics, relative to where `dovy` runs when
    /// possible.
    pub display: String,
    /// The absolute path, for debug information.
    pub path: PathBuf,
    pub text: String,
}

pub struct Unit {
    /// The package name, used for symbols and the executable's name.
    pub name: String,
    /// The files of the root package, `src/*.dovy`.
    pub files: Vec<File>,
    /// Where build output goes.
    pub out_dir: PathBuf,
    /// The executable's path.
    pub executable: PathBuf,
}

pub fn exe_name(name: &str, triple: &str) -> String {
    if triple.contains("windows") { format!("{name}.exe") } else { name.to_string() }
}

fn display(path: &Path) -> String {
    let cwd = std::env::current_dir().ok();
    let shown = cwd.as_deref().and_then(|c| path.strip_prefix(c).ok()).unwrap_or(path);
    shown.display().to_string()
}

/// The absolute path, with `.` and `..` removed but symbolic links kept,
/// so it matches the path editors and debuggers were given (on macOS,
/// `/var/...` rather than `/private/var/...`).
fn absolute(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// Find the project or file to build. `path` may be a `.dovy` file, a
/// directory inside a project, or nothing (the current directory).
pub fn load(path: Option<&Path>, triple: &str, single_file_out: &Path) -> Result<Unit, String> {
    let path = path.map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    if path.extension().is_some_and(|e| e == "dovy") {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let stem = path.file_stem().unwrap().to_string_lossy();
        let name = package_name(&stem);
        return Ok(Unit {
            executable: single_file_out.join(exe_name(&name, triple)),
            out_dir: single_file_out.join(".dovy-build"),
            name,
            files: vec![File { display: display(&path), path: absolute(&path), text }],
        });
    }
    std::fs::metadata(&path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let start = absolute(&path);
    let root = start
        .ancestors()
        .find(|dir| dir.join("dovy.toml").is_file())
        .ok_or_else(|| {
            format!(
                "no dovy.toml in {} or above it; create a project with `dovy new <name>`, or pass a .dovy file",
                path.display()
            )
        })?
        .to_path_buf();
    let manifest =
        std::fs::read_to_string(root.join("dovy.toml")).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let manifest: toml::Table = manifest.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let name = manifest
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .ok_or("dovy.toml has no [package] name")?
        .to_string();

    let src = root.join("src");
    if !src.join("main.dovy").is_file() {
        return Err(format!("{} has no src/main.dovy; an application starts at `fun main` there", root.display()));
    }
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&src)
        .map_err(|e| format!("cannot read {}: {e}", src.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "dovy"))
        // `*_test.dovy` files are compiled only by `dovy test`.
        .filter(|p| !p.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("_test")))
        .collect();
    // `main.dovy` first, then the rest in a stable order.
    paths.sort_by_key(|p| (p.file_name() != Some("main.dovy".as_ref()), p.clone()));
    let mut files = Vec::new();
    for p in paths {
        let text = std::fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        files.push(File { display: display(&p), path: absolute(&p), text });
    }
    let out_dir = root.join("target").join("dev");
    Ok(Unit { executable: out_dir.join(exe_name(&name, triple)), name, files, out_dir })
}

/// A package name from a file or directory name: `hello-world` → `hello_world`.
pub fn package_name(raw: &str) -> String {
    let mut name: String = raw.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    if name.chars().next().is_none_or(|c| c.is_numeric()) {
        name.insert(0, '_');
    }
    name
}

/// `dovy new <name>`: a project that prints a greeting.
pub fn create(dir: &Path) -> Result<(), String> {
    if dir.exists() {
        return Err(format!("{} already exists", dir.display()));
    }
    let raw = dir.file_name().ok_or("give the project a name")?.to_string_lossy();
    let name = package_name(&raw);
    std::fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
    let manifest = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2027\"\n");
    let main = "fun main() {\n    print(\"Hello, Dovy\")\n}\n";
    let write = |rel: &str, text: &str| std::fs::write(dir.join(rel), text).map_err(|e| e.to_string());
    write("dovy.toml", &manifest)?;
    write("src/main.dovy", main)?;
    write(".gitignore", "/target/\n")?;
    Ok(())
}

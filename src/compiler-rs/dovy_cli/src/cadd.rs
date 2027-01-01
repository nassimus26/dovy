// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy add --c` and `dovy remove --c` (chapters 12.4 and 12.11): a C
//! library written into `[c-dependencies]`, found or built at once, with
//! the header that `import c` names. `src/compiler/src/driver/cadd.dovy` does
//! the same.

use std::path::Path;
use std::process::Command;

use crate::project::DepOptions;

#[derive(Default)]
pub struct AddC {
    /// `sqlite3`, `libpng@1.6`, or Conan's `zstd/1.5.6`.
    pub spec: String,
    pub vcpkg: bool,
    pub git: Option<String>,
    pub tag: Option<String>,
    pub branch: Option<String>,
    pub rev: Option<String>,
    pub header: Option<String>,
}

/// `dovy add --c`: what to say. A failure leaves `dovy.toml` and
/// `dovy.lock` as they were.
pub fn add(root: &Path, a: &AddC, offline: bool) -> Result<String, String> {
    let toml_path = root.join("dovy.toml");
    let before = std::fs::read_to_string(&toml_path).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let lock = crate::lockfile::read(root);
    let done = add_entry(root, &toml_path, &before, a, offline);
    if done.is_err() {
        let _ = std::fs::write(&toml_path, &before);
        match lock {
            Some(l) => _ = crate::lockfile::write(root, &l),
            None => _ = std::fs::remove_file(root.join("dovy.lock")),
        }
    }
    done
}

fn add_entry(root: &Path, toml_path: &Path, before: &str, a: &AddC, offline: bool) -> Result<String, String> {
    let (spec, version) = a.spec.split_once('@').map_or((a.spec.as_str(), None), |(n, v)| (n, Some(v.trim())));
    let conan = spec.contains('/');
    if conan && (a.vcpkg || a.git.is_some()) {
        return Err(format!("`{spec}` is a Conan reference; it goes with no --vcpkg and no --git"));
    }
    let key = spec.split('/').next().unwrap_or(spec);
    if key.is_empty() {
        return Err("name a C library, such as `dovy add --c sqlite3`".into());
    }
    let system = !conan && !a.vcpkg && a.git.is_none();
    if version.is_some() && !system {
        return Err("a version is for an installed library, `NAME@1.6`; Conan's is in `NAME/1.6.0`, and a repository takes --tag, --branch or --rev".into());
    }
    let mut doc: toml_edit::DocumentMut = before.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let mut entry = toml_edit::InlineTable::new();
    let source = match &a.git {
        Some(url) => ("git", url.as_str()),
        None if conan => ("conan", spec),
        None if a.vcpkg => ("vcpkg", spec),
        None => ("system", spec),
    };
    entry.insert(source.0, source.1.into());
    for (k, v) in [("tag", &a.tag), ("branch", &a.branch), ("rev", &a.rev)] {
        if let Some(v) = v {
            entry.insert(k, v.as_str().into());
        }
    }
    if let Some(v) = version {
        entry.insert("version", v.into());
    }
    let table = doc
        .entry("c-dependencies")
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_mut()
        .ok_or("[c-dependencies] in dovy.toml is not a table")?;
    if table.contains_key(key) {
        return Err(format!("`{key}` is already a C dependency; remove it first with `dovy remove --c {key}`"));
    }
    let mut write = |entry: &toml_edit::InlineTable| {
        doc["c-dependencies"][key] = toml_edit::value(entry.clone());
        std::fs::write(toml_path, doc.to_string()).map_err(|e| format!("cannot write dovy.toml: {e}"))
    };
    write(&entry)?;
    let opts = DepOptions { offline, ..Default::default() };
    let graph = crate::project::graph(root, &opts)?;
    let libs = crate::project::c_libraries(root, &graph, crate::targets::host_triple(), &opts)?;
    // The header `import c` names.
    let bare = key.strip_prefix("lib").unwrap_or(key);
    let tried = match &a.header {
        Some(h) => vec![h.clone()],
        None => vec![format!("{key}.h"), format!("{bare}.h"), format!("{key}/{key}.h"), format!("{bare}/{bare}.h")],
    };
    let mut header = None;
    for h in &tried {
        if header.is_none() && has_header(h, &libs.cflags)? {
            header = Some(h.clone());
        }
    }
    if let (Some(h), None) = (&a.header, &header) {
        return Err(format!("the C library `{key}` has no header `{h}` that clang finds"));
    }
    let known = !libs.unverified.iter().any(|(_, why)| why.contains(&format!("of `{key}` may not be installed")));
    if system && !known && header.is_none() {
        return Err(format!(
            "the C library `{spec}` is not installed here: pkg-config does not know it, and clang finds no `{}`\nhelp: install it with the system's package manager, or have `dovy` build it: `dovy add --c {spec} --vcpkg`, or `--git` with its repository",
            tried[0]
        ));
    }
    if let Some(h) = &header {
        entry.insert("header", h.as_str().into());
        write(&entry)?;
    }
    let locked = dovy_pkg::lock::parse_foreign(&crate::lockfile::read(root).unwrap_or_default())?;
    let own = locked.into_iter().find(|f| f.kind == "c" && f.name == key).unwrap_or_default();
    let commit = own.commit.unwrap_or_default();
    let from = match source.0 {
        "git" => format!("from Git, {}", own.tag.unwrap_or_else(|| commit[..commit.len().min(12)].to_string())),
        "conan" => format!("{} from Conan", own.version.unwrap_or_default()),
        "vcpkg" => format!("{} from vcpkg", own.version.unwrap_or_default()),
        _ => "installed on this machine".into(),
    };
    let used = match &header {
        Some(h) => format!("import c \"{h}\""),
        None => "import c with one of its headers".into(),
    };
    Ok(format!("Added c {key}, {from}\n  use      {used}"))
}

/// Whether clang finds `header` with `flags`.
fn has_header(header: &str, flags: &[String]) -> Result<bool, String> {
    let out = Command::new(crate::cimport::clang())
        .args(flags)
        .args(["-M", "-x", "c", "-include", header, if cfg!(windows) { "NUL" } else { "/dev/null" }])
        .output()
        .map_err(|e| crate::cimport::no_clang(&e))?;
    Ok(out.status.success())
}

/// `dovy remove --c <name>`: the entry, and its pin in the lock file.
pub fn remove(root: &Path, name: &str) -> Result<String, String> {
    let toml_path = root.join("dovy.toml");
    let text = std::fs::read_to_string(&toml_path).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    if !doc.get_mut("c-dependencies").and_then(|t| t.as_table_mut()).is_some_and(|t| t.remove(name).is_some()) {
        return Err(format!("`{name}` is not a C dependency"));
    }
    std::fs::write(&toml_path, doc.to_string()).map_err(|e| format!("cannot write dovy.toml: {e}"))?;
    if let Some(old) = crate::lockfile::read(root) {
        let mut foreign = dovy_pkg::lock::parse_foreign(&old)?;
        foreign.retain(|f| f.kind != "c" || f.name != name);
        let new = dovy_pkg::lock::write_all(&dovy_pkg::lock::parse(&old)?, &foreign);
        if new != old {
            crate::lockfile::write(root, &new)?;
        }
    }
    Ok(format!("Removed c {name}"))
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Workspaces and their groups (chapter 12.6): `[workspace] members`
//! names the projects of a repository, and `[workspace.groups]` names
//! sets of them, so one repository can hold a core and packages built
//! only when asked for.

use std::path::{Path, PathBuf};

/// A `[workspace]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    /// The directory of its `dovy.toml`.
    pub root: PathBuf,
    /// Paths relative to the root; a path may end in `*`.
    pub members: Vec<String>,
    /// Each group with what it lists: member paths (which may end in
    /// `*`) or the names of other groups.
    pub groups: Vec<(String, Vec<String>)>,
}

fn strings(v: &toml::Value, what: &str) -> Result<Vec<String>, String> {
    let a = v.as_array().ok_or_else(|| format!("{what} is a list of paths, like [\"packages/*\"]"))?;
    a.iter().map(|x| x.as_str().map(str::to_string).ok_or_else(|| format!("{what} lists paths, as strings"))).collect()
}

/// The `[workspace]` of a manifest, if it has one.
pub fn parse(text: &str, root: &Path) -> Result<Option<Workspace>, String> {
    let table: toml::Table = text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let Some(ws) = table.get("workspace") else { return Ok(None) };
    let ws = ws.as_table().ok_or("[workspace] must be a table")?;
    if let Some(k) = ws.keys().find(|k| *k != "members" && *k != "groups") {
        return Err(format!("[workspace]: unknown key `{k}`; [workspace] takes `members` and `groups`"));
    }
    let members = match ws.get("members") {
        Some(v) => strings(v, "[workspace] members")?,
        None => return Err("[workspace] needs `members`, the paths of its projects".into()),
    };
    let mut groups = Vec::new();
    if let Some(g) = ws.get("groups") {
        let g = g.as_table().ok_or("[workspace.groups] must be a table")?;
        for (name, v) in g {
            if name == "all" {
                return Err("[workspace.groups]: `all` is every member, and cannot be declared".into());
            }
            groups.push((name.clone(), strings(v, &format!("[workspace.groups] {name}"))?));
        }
    }
    for m in members.iter().chain(groups.iter().flat_map(|(_, l)| l)) {
        if m.starts_with('/') || m.split('/').any(|p| p == "..") {
            return Err(format!("[workspace]: `{m}` must be a path inside the workspace"));
        }
    }
    Ok(Some(Workspace { root: root.to_path_buf(), members, groups }))
}

/// The nearest workspace at or above `dir`.
pub fn find(dir: &Path) -> Result<Option<Workspace>, String> {
    for d in dir.ancestors() {
        let manifest = d.join("dovy.toml");
        if !manifest.is_file() {
            continue;
        }
        let text =
            std::fs::read_to_string(&manifest).map_err(|e| format!("cannot read {}: {e}", manifest.display()))?;
        if let Some(ws) = parse(&text, d)? {
            return Ok(Some(ws));
        }
    }
    Ok(None)
}

/// The root of the workspace whose member the project at `project` is,
/// or which it is itself: where its members keep one build cache.
pub fn root_of(project: &Path) -> Option<PathBuf> {
    let ws = find(project).ok()??;
    if ws.root == project {
        return Some(ws.root);
    }
    let members = ws.members().ok()?;
    members.iter().any(|m| m == project).then_some(ws.root)
}

/// Whether the manifest at `dir` is a workspace without a package of its
/// own.
pub fn is_virtual(dir: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join("dovy.toml")) else { return false };
    let Ok(table) = text.parse::<toml::Table>() else { return false };
    table.contains_key("workspace") && !table.contains_key("package")
}

impl Workspace {
    /// The projects a path names: itself, or with a final `*` every
    /// directory beside it that holds a `dovy.toml`. A path without `*`
    /// must be a project; a pattern may match nothing yet.
    fn expand(&self, pattern: &str) -> Result<Vec<PathBuf>, String> {
        let pattern = pattern.trim_end_matches('/');
        let Some(prefix) = pattern.strip_suffix('*') else {
            let dir = self.root.join(pattern);
            if !dir.join("dovy.toml").is_file() {
                return Err(format!("[workspace]: `{pattern}` has no dovy.toml"));
            }
            return Ok(vec![dir]);
        };
        let (parent, start) = match prefix.rfind('/') {
            Some(i) => (&prefix[..i], &prefix[i + 1..]),
            None => ("", prefix),
        };
        let dir = self.root.join(parent);
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with(start) && !name.starts_with('.') && e.path().join("dovy.toml").is_file() {
                    out.push(e.path());
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// Every member, in a fixed order.
    pub fn members(&self) -> Result<Vec<PathBuf>, String> {
        let mut out = Vec::new();
        for m in &self.members {
            for p in self.expand(m)? {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        Ok(out)
    }

    fn group(&self, name: &str, members: &[PathBuf], seen: &mut Vec<String>) -> Result<Vec<PathBuf>, String> {
        if name == "all" {
            return Ok(members.to_vec());
        }
        let Some((_, list)) = self.groups.iter().find(|(n, _)| n == name) else {
            let mut known: Vec<&str> = self.groups.iter().map(|(n, _)| n.as_str()).collect();
            known.push("all");
            return Err(format!("the workspace has no group `{name}`; its groups are {}", known.join(", ")));
        };
        if seen.iter().any(|s| s == name) {
            return Err(format!("[workspace.groups]: `{name}` includes itself"));
        }
        seen.push(name.to_string());
        let mut out = Vec::new();
        for entry in list {
            let found = if self.groups.iter().any(|(n, _)| n == entry) {
                self.group(entry, members, seen)?
            } else {
                let found = self.expand(entry)?;
                if let Some(p) = found.iter().find(|p| !members.contains(p)) {
                    return Err(format!(
                        "[workspace.groups] {name}: {} is not a member of the workspace",
                        p.strip_prefix(&self.root).unwrap_or(p).display()
                    ));
                }
                found
            };
            for p in found {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        seen.pop();
        Ok(out)
    }

    /// What a command covers: the groups of `groups` (`a,b`, or `all`),
    /// the one member `package` (by directory, path or package name), or
    /// without either the `default` group if declared and every member
    /// otherwise.
    pub fn select(&self, groups: Option<&str>, package: Option<&str>) -> Result<Vec<PathBuf>, String> {
        let members = self.members()?;
        if let Some(p) = package {
            let found = members.iter().find(|m| {
                m.strip_prefix(&self.root).is_ok_and(|r| r == Path::new(p))
                    || m.file_name().is_some_and(|n| n == p)
                    || package_name(m).as_deref() == Some(p)
            });
            return found.map(|m| vec![m.clone()]).ok_or_else(|| {
                let names: Vec<String> =
                    members.iter().map(|m| m.strip_prefix(&self.root).unwrap_or(m).display().to_string()).collect();
                format!("the workspace has no member `{p}`; its members are {}", names.join(", "))
            });
        }
        let names: Vec<&str> = match groups {
            Some(g) => g.split(',').map(str::trim).filter(|s| !s.is_empty()).collect(),
            None if self.groups.iter().any(|(n, _)| n == "default") => vec!["default"],
            None => vec!["all"],
        };
        let mut out = Vec::new();
        for n in names {
            for p in self.group(n, &members, &mut Vec::new())? {
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        Ok(out)
    }
}

/// `[package] name` of the project at `dir`.
fn package_name(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("dovy.toml")).ok()?;
    let table: toml::Table = text.parse().ok()?;
    Some(table.get("package")?.get("name")?.as_str()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(root: &Path, path: &str, name: &str) {
        std::fs::create_dir_all(root.join(path)).unwrap();
        std::fs::write(root.join(path).join("dovy.toml"), format!("[package]\nname = \"{name}\"\n")).unwrap();
    }

    #[test]
    fn groups_select_members() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        project(root, "packages/sql-postgres", "postgres");
        project(root, "packages/sql-sqlite", "sqlite");
        project(root, "packages/kafka", "kafka");
        project(root, "db/server", "server");
        std::fs::create_dir_all(root.join("db/docs")).unwrap();
        let text = "[workspace]\nmembers = [\"packages/*\", \"db/*\"]\n\n[workspace.groups]\ndrivers = [\"packages/sql-*\"]\nkafka = [\"packages/kafka\"]\ndb = [\"db/*\"]\ndefault = [\"drivers\"]\n";
        let ws = parse(text, root).unwrap().unwrap();
        let rel = |v: Vec<PathBuf>| -> Vec<String> {
            v.iter().map(|p| p.strip_prefix(root).unwrap().display().to_string().replace('\\', "/")).collect()
        };
        assert_eq!(ws.members().unwrap().len(), 4);
        assert_eq!(rel(ws.select(None, None).unwrap()), ["packages/sql-postgres", "packages/sql-sqlite"]);
        assert_eq!(rel(ws.select(Some("kafka,db"), None).unwrap()), ["packages/kafka", "db/server"]);
        assert_eq!(ws.select(Some("all"), None).unwrap().len(), 4);
        assert_eq!(rel(ws.select(None, Some("sqlite")).unwrap()), ["packages/sql-sqlite"]);
        assert_eq!(rel(ws.select(None, Some("db/server")).unwrap()), ["db/server"]);
        assert!(ws.select(Some("nope"), None).unwrap_err().contains("no group `nope`"));
        assert!(ws.select(None, Some("nope")).unwrap_err().contains("no member `nope`"));
        let looping = "[workspace]\nmembers = [\"db/*\"]\n\n[workspace.groups]\na = [\"b\"]\nb = [\"a\"]\n";
        assert!(parse(looping, root).unwrap().unwrap().select(Some("a"), None).unwrap_err().contains("itself"));
        let outside = "[workspace]\nmembers = [\"db/*\"]\n\n[workspace.groups]\nk = [\"packages/kafka\"]\n";
        assert!(parse(outside, root).unwrap().unwrap().select(Some("k"), None).unwrap_err().contains("not a member"));
        assert!(parse("[workspace]\nmembers = [\"../x\"]\n", root).is_err());
    }
}

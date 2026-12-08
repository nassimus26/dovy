// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy.toml` (chapter 12.3): the package and its dependencies.

use std::path::{Path, PathBuf};

use crate::version::{Req, Version};

#[derive(Debug, Clone)]
pub struct Manifest {
    pub name: String,
    pub version: Option<Version>,
    pub dependencies: Vec<Dep>,
    pub dev_dependencies: Vec<Dep>,
    /// `[patch]`: a package, by its identity, replaced everywhere.
    pub patches: Vec<(String, Source)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dep {
    /// The key: the name the code imports.
    pub key: String,
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// `{ path = "../utils" }`, relative to the manifest's directory.
    Path(PathBuf),
    Git(Git),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Git {
    /// The URL fetched from.
    pub url: String,
    /// The package's identity: its normalized URL and directory.
    pub id: String,
    /// The directory of the package's `dovy.toml` in the repository.
    pub dir: String,
    pub select: Select,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Select {
    Version(Req),
    Tag(String),
    Branch(String),
    Rev(String),
    /// None given: the newest version tag.
    Newest,
}

impl std::fmt::Display for Select {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Select::Version(r) => write!(f, "{r}"),
            Select::Tag(t) => write!(f, "tag {t}"),
            Select::Branch(b) => write!(f, "branch {b}"),
            Select::Rev(r) => write!(f, "commit {r}"),
            Select::Newest => write!(f, "the newest version"),
        }
    }
}

/// A repository URL as written, normalized: `github.com/owner/repo` is
/// `https://github.com/owner/repo`, `.git` and a trailing `/` go, an SSH
/// address stays SSH. Plain `http://` and `git://` are refused. Returns
/// the URL to fetch and the identity, which ignores the scheme, and the
/// case of GitHub paths.
pub fn normalize_url(raw: &str) -> Result<(String, String), String> {
    let raw = raw.trim().trim_end_matches('/');
    if raw.starts_with("http://") || raw.starts_with("git://") {
        return Err(format!("`{raw}` is not fetched: plain `http://` and `git://` are refused; use `https://` or SSH"));
    }
    let strip = |s: &str| s.strip_suffix(".git").unwrap_or(s).to_string();
    let (url, host_path) = if let Some(rest) = raw.strip_prefix("https://") {
        (format!("https://{}", strip(rest)), strip(rest))
    } else if let Some(rest) = raw.strip_prefix("ssh://") {
        let rest = rest.split_once('@').map_or(rest, |(_, r)| r);
        (raw.to_string(), strip(rest))
    } else if let Some(path) = raw.strip_prefix("file://") {
        (raw.to_string(), format!("file/{}", strip(path).trim_start_matches('/')))
    } else if let Some((user_host, path)) = raw.split_once(':').filter(|(h, _)| h.contains('@')) {
        // `git@github.com:acme/internal.git`
        let host = user_host.split_once('@').map_or(user_host, |(_, h)| h);
        (raw.to_string(), format!("{host}/{}", strip(path)))
    } else if raw.contains('/') && raw.split('/').next().is_some_and(|h| h.contains('.')) {
        (format!("https://{}", strip(raw)), strip(raw))
    } else {
        return Err(format!("`{raw}` is not a repository URL; write it like `github.com/owner/repo`"));
    };
    let (host, path) = host_path.split_once('/').unwrap_or((&host_path, ""));
    let host = host.to_ascii_lowercase();
    let path = if host == "github.com" { path.to_ascii_lowercase() } else { path.to_string() };
    Ok((url, format!("{host}/{path}")))
}

fn is_import_name(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn str_field<'t>(t: &'t toml::Table, key: &str, ctx: &str) -> Result<Option<&'t str>, String> {
    match t.get(key) {
        None => Ok(None),
        Some(toml::Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("{ctx}: `{key}` must be a string")),
    }
}

/// One entry of `[dependencies]`, relative to `base`.
pub fn parse_dep(key: &str, value: &toml::Value, base: &Path) -> Result<Dep, String> {
    let ctx = format!("dependency `{key}`");
    if !is_import_name(key) {
        return Err(format!(
            "{ctx}: the key is the name the code imports, so it is a lowercase identifier (`http`, `my_utils`)"
        ));
    }
    let source = match value {
        toml::Value::String(s) => {
            let (repo, req) = match s.rsplit_once('@') {
                Some((r, v)) if !r.contains(':') || r.contains('/') => (r, Some(v)),
                _ => (s.as_str(), None),
            };
            if Req::parse(s).is_ok() && !s.contains('/') {
                return Err(format!(
                    "{ctx}: a bare version needs a registry, which Dovy does not have yet; name the repository: `{key} = \"github.com/owner/{key}@{s}\"`"
                ));
            }
            let (url, id) = normalize_url(repo).map_err(|e| format!("{ctx}: {e}"))?;
            let select = match req {
                Some(r) => Select::Version(Req::parse(r).map_err(|e| format!("{ctx}: {e}"))?),
                None => Select::Newest,
            };
            Source::Git(Git { url, id, dir: String::new(), select })
        }
        toml::Value::Table(t) => {
            const KNOWN: [&str; 11] =
                ["git", "path", "version", "tag", "branch", "rev", "dir", "features", "optional", "link", "load"];
            if let Some(k) = t.keys().find(|k| !KNOWN.contains(&k.as_str())) {
                return Err(format!("{ctx}: unknown field `{k}`"));
            }
            match (str_field(t, "git", &ctx)?, str_field(t, "path", &ctx)?) {
                (Some(_), Some(_)) => return Err(format!("{ctx}: give `git` or `path`, not both")),
                (None, Some(p)) => {
                    if ["version", "tag", "branch", "rev", "dir"].iter().any(|k| t.contains_key(*k)) {
                        return Err(format!("{ctx}: a `path` dependency is used as it is, without a version"));
                    }
                    Source::Path(base.join(p))
                }
                (Some(g), None) => {
                    let (url, id) = normalize_url(g).map_err(|e| format!("{ctx}: {e}"))?;
                    let picks: Vec<&str> =
                        ["version", "tag", "branch", "rev"].into_iter().filter(|k| t.contains_key(*k)).collect();
                    if picks.len() > 1 {
                        return Err(format!(
                            "{ctx}: give exactly one of `version`, `tag`, `branch` or `rev`, not `{}`",
                            picks.join("` and `")
                        ));
                    }
                    let select = match picks.first() {
                        None => Select::Newest,
                        Some(&k) => {
                            let v = str_field(t, k, &ctx)?.unwrap_or_default().to_string();
                            match k {
                                "version" => Select::Version(Req::parse(&v).map_err(|e| format!("{ctx}: {e}"))?),
                                "tag" => Select::Tag(v),
                                "branch" => Select::Branch(v),
                                _ => {
                                    if v.len() < 7 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                                        return Err(format!("{ctx}: `rev` is a commit hash, at least 7 hex digits"));
                                    }
                                    Select::Rev(v.to_ascii_lowercase())
                                }
                            }
                        }
                    };
                    let dir = str_field(t, "dir", &ctx)?.unwrap_or("").trim_matches('/').to_string();
                    let id = if dir.is_empty() { id } else { format!("{id}#{dir}") };
                    Source::Git(Git { url, id, dir, select })
                }
                (None, None) => return Err(format!("{ctx}: give `git = \"...\"` or `path = \"...\"`")),
            }
        }
        _ => return Err(format!("{ctx}: write a string such as \"github.com/owner/repo@1.0\", or a table")),
    };
    Ok(Dep { key: key.to_string(), source })
}

/// Parse a manifest; `dir` is its directory, which `path` entries are
/// relative to.
pub fn parse(text: &str, dir: &Path) -> Result<Manifest, String> {
    let table: toml::Table = text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let package = table.get("package").and_then(|p| p.as_table()).ok_or("dovy.toml has no [package] table")?;
    let name = package.get("name").and_then(|n| n.as_str()).ok_or("dovy.toml has no [package] name")?.to_string();
    let version = match package.get("version") {
        None => None,
        Some(v) => {
            let s = v.as_str().ok_or("[package] version must be a string")?;
            Some(Version::parse(s).ok_or_else(|| format!("[package] version `{s}` is not a version like `1.4.2`"))?)
        }
    };
    let deps = |section: &str| -> Result<Vec<Dep>, String> {
        let Some(t) = table.get(section) else { return Ok(Vec::new()) };
        let t = t.as_table().ok_or_else(|| format!("[{section}] must be a table"))?;
        let mut out: Vec<Dep> = t.iter().map(|(k, v)| parse_dep(k, v, dir)).collect::<Result<_, _>>()?;
        out.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(out)
    };
    let dependencies = deps("dependencies")?;
    let dev_dependencies = deps("dev-dependencies")?;
    if let Some(d) = dev_dependencies.iter().find(|d| dependencies.iter().any(|x| x.key == d.key)) {
        return Err(format!("`{}` is in both [dependencies] and [dev-dependencies]", d.key));
    }
    let mut patches = Vec::new();
    if let Some(t) = table.get("patch") {
        let t = t.as_table().ok_or("[patch] must be a table")?;
        for (k, v) in t {
            let (_, id) = normalize_url(k).map_err(|e| format!("[patch] \"{k}\": {e}"))?;
            let dep =
                parse_dep("patch", v, dir).map_err(|e| e.replace("dependency `patch`", &format!("[patch] \"{k}\"")))?;
            patches.push((id, dep.source));
        }
    }
    Ok(Manifest { name, version, dependencies, dev_dependencies, patches })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dep(key: &str, toml_value: &str) -> Result<Dep, String> {
        let t: toml::Table = format!("x = {toml_value}").parse().unwrap();
        parse_dep(key, &t["x"], Path::new("/p"))
    }

    #[test]
    fn urls_are_normalized_to_one_identity() {
        let id = |s: &str| normalize_url(s).unwrap().1;
        assert_eq!(id("github.com/Acme/ORM.git"), id("https://github.com/acme/orm"));
        assert_eq!(normalize_url("github.com/acme/orm").unwrap().0, "https://github.com/acme/orm");
        assert_eq!(id("git@github.com:acme/internal.git"), "github.com/acme/internal");
        assert_eq!(id("https://gitlab.example.com/Ops/Metrics"), "gitlab.example.com/Ops/Metrics");
        assert!(normalize_url("http://github.com/a/b").is_err());
        assert!(normalize_url("git://github.com/a/b").is_err());
    }

    #[test]
    fn every_form_of_dependency_parses() {
        let git = |d: Dep| match d.source {
            Source::Git(g) => g,
            Source::Path(_) => panic!("not git"),
        };
        let g = git(dep("http", "\"github.com/dovy-lang/http@1.4\"").unwrap());
        assert_eq!(g.url, "https://github.com/dovy-lang/http");
        assert!(matches!(g.select, Select::Version(_)));
        assert_eq!(git(dep("http", "\"github.com/dovy-lang/http\"").unwrap()).select, Select::Newest);
        let g =
            git(dep("core", "{ git = \"github.com/acme/platform\", dir = \"packages/core\", version = \"2\" }")
                .unwrap());
        assert_eq!((g.dir.as_str(), g.id.as_str()), ("packages/core", "github.com/acme/platform#packages/core"));
        assert_eq!(
            git(dep("t", "{ git = \"github.com/a/t\", branch = \"main\" }").unwrap()).select,
            Select::Branch("main".into())
        );
        assert_eq!(dep("u", "{ path = \"../utils\" }").unwrap().source, Source::Path(PathBuf::from("/p/../utils")));
        assert!(
            dep("x", "{ git = \"github.com/a/x\", tag = \"v1\", branch = \"main\" }")
                .unwrap_err()
                .contains("exactly one")
        );
        assert!(dep("x", "\"1.4\"").unwrap_err().contains("registry"));
        assert!(dep("Http", "\"github.com/a/http\"").unwrap_err().contains("lowercase"));
        assert!(dep("x", "{ git = \"github.com/a/x\", rev = \"zz\" }").is_err());
    }
}

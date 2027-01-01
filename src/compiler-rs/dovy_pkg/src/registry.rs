// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The registry (chapter 12.4, *The registry*): an index of Git
//! repositories and their version tags, kept in a Git repository of its
//! own. There is no server: the index is read with the built-in Git
//! client, packages are added to it by pull request, and the search page
//! is a static site built from it.
//!
//! The index holds one file per published version, at
//! `src/packages/<ab>/<name>/<version>.toml`, where `<ab>` is the first two
//! characters of the name. A file is never changed once merged, except
//! to set `yanked = true`, so pull requests that publish never conflict
//! and the index's history is an audit log.

use std::path::{Path, PathBuf};

use crate::git;
use crate::manifest::normalize_url;
use crate::version::Version;

/// The name of the default registry.
pub const DEFAULT_NAME: &str = "dovy";

/// The repository of the default registry's index. `DOVY_REGISTRY`
/// replaces it.
pub const DEFAULT_INDEX: &str = "https://github.com/nassimus26/dovy-index";

/// The branch of an index that is read.
pub const BRANCH: &str = "main";

/// One published version of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub version: Version,
    /// The repository, as written: `github.com/owner/repo`.
    pub repository: String,
    /// The package's directory in the repository; `""` for the root.
    pub dir: String,
    pub tag: String,
    /// The full hash of the tagged commit.
    pub commit: String,
    /// The checksum of the package's source files (as in the lock file).
    pub checksum: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub license: Option<String>,
    pub yanked: bool,
}

impl Entry {
    /// The repository's URL to fetch, and the package's identity.
    pub fn source(&self) -> Result<(String, String), String> {
        let (url, id) = normalize_url(&self.repository)?;
        Ok((url, if self.dir.is_empty() { id } else { format!("{id}#{}", self.dir) }))
    }
}

/// The directory of a package's files in an index.
pub fn package_dir(name: &str) -> String {
    let ab: String = name.chars().chain(std::iter::repeat('_')).take(2).collect();
    format!("packages/{ab}/{name}")
}

/// The path of a version's file in an index.
pub fn entry_path(name: &str, version: &Version) -> String {
    format!("{}/{version}.toml", package_dir(name))
}

fn is_name(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && s.len() <= 64
}

/// Parse a version's file.
pub fn parse_entry(text: &str) -> Result<Entry, String> {
    let t: toml::Table = text.parse().map_err(|e| format!("not valid TOML: {e}"))?;
    const KNOWN: [&str; 11] = [
        "name",
        "version",
        "repository",
        "dir",
        "tag",
        "commit",
        "checksum",
        "description",
        "keywords",
        "license",
        "yanked",
    ];
    if let Some(k) = t.keys().find(|k| !KNOWN.contains(&k.as_str())) {
        return Err(format!("unknown key `{k}`"));
    }
    let s = |k: &str| -> Result<Option<String>, String> {
        match t.get(k) {
            None => Ok(None),
            Some(toml::Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(format!("`{k}` must be a string")),
        }
    };
    let need = |k: &str| -> Result<String, String> { s(k)?.ok_or_else(|| format!("`{k}` is missing")) };
    let name = need("name")?;
    if !is_name(&name) {
        return Err(format!("`{name}` is not a package name: a lowercase identifier of at most 64 characters"));
    }
    let v = need("version")?;
    let version = Version::parse(&v).ok_or_else(|| format!("`{v}` is not a version like `1.4.2`"))?;
    let repository = need("repository")?;
    normalize_url(&repository)?;
    let commit = need("commit")?;
    if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
        return Err("`commit` is a full commit hash: 40 lowercase hex digits".into());
    }
    let checksum = need("checksum")?;
    if !checksum.strip_prefix("sha256:").is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err("`checksum` is `sha256:` and 64 hex digits".into());
    }
    let keywords = match t.get("keywords") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|x| x.as_str().map(str::to_string).ok_or("`keywords` lists strings"))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err("`keywords` lists strings".into()),
    };
    let yanked = match t.get("yanked") {
        None => false,
        Some(toml::Value::Boolean(b)) => *b,
        Some(_) => return Err("`yanked` is true or false".into()),
    };
    Ok(Entry {
        name,
        version,
        repository,
        dir: s("dir")?.unwrap_or_default().trim_matches('/').to_string(),
        tag: need("tag")?,
        commit,
        checksum,
        description: s("description")?.unwrap_or_default(),
        keywords,
        license: s("license")?,
        yanked,
    })
}

fn quote(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

/// A version's file, as `dovy publish` writes it.
pub fn write_entry(e: &Entry) -> String {
    let mut out = String::new();
    out.push_str(&format!("name = {}\n", quote(&e.name)));
    out.push_str(&format!("version = {}\n", quote(&e.version.to_string())));
    out.push_str(&format!("repository = {}\n", quote(&e.repository)));
    if !e.dir.is_empty() {
        out.push_str(&format!("dir = {}\n", quote(&e.dir)));
    }
    out.push_str(&format!("tag = {}\n", quote(&e.tag)));
    out.push_str(&format!("commit = {}\n", quote(&e.commit)));
    out.push_str(&format!("checksum = {}\n", quote(&e.checksum)));
    if !e.description.is_empty() {
        out.push_str(&format!("description = {}\n", quote(&e.description)));
    }
    if !e.keywords.is_empty() {
        let k: Vec<String> = e.keywords.iter().map(|k| quote(k)).collect();
        out.push_str(&format!("keywords = [{}]\n", k.join(", ")));
    }
    if let Some(l) = &e.license {
        out.push_str(&format!("license = {}\n", quote(l)));
    }
    if e.yanked {
        out.push_str("yanked = true\n");
    }
    out
}

/// The index repository of a registry: `None` for the default one, else
/// a name from `declared` (a manifest's `[registries]`), then from
/// `~/.dovy/config.toml`.
pub fn index_url(name: Option<&str>, declared: &[(String, String)], home: &Path) -> Result<String, String> {
    let name = name.unwrap_or(DEFAULT_NAME);
    if let Some((_, u)) = declared.iter().find(|(n, _)| n == name) {
        return Ok(normalize_url(u)?.0);
    }
    if let Some(u) = configured(home).into_iter().find(|(n, _)| n == name).map(|(_, u)| u) {
        return Ok(normalize_url(&u)?.0);
    }
    if name == DEFAULT_NAME {
        let u = std::env::var("DOVY_REGISTRY").unwrap_or_else(|_| DEFAULT_INDEX.to_string());
        return Ok(normalize_url(&u)?.0);
    }
    Err(format!(
        "no registry named `{name}`: name its index under [registries] in dovy.toml or ~/.dovy/config.toml, like `{name} = \"github.com/acme/dovy-index\"`"
    ))
}

/// `[registries]` in `~/.dovy/config.toml`.
fn configured(home: &Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(home.join("config.toml")) else { return Vec::new() };
    let Ok(t) = text.parse::<toml::Table>() else { return Vec::new() };
    let Some(r) = t.get("registries").and_then(|r| r.as_table()) else { return Vec::new() };
    r.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()
}

/// A registry's index at one commit.
#[derive(Debug, Clone)]
pub struct Index {
    pub url: String,
    pub commit: String,
    cache: PathBuf,
}

impl Index {
    /// The index as last fetched into `cache`, without the network.
    pub fn cached(url: &str, cache: &Path) -> Option<Index> {
        let commit = git::cached_ref(url, &format!("refs/heads/{BRANCH}"), cache)?;
        Some(Index { url: url.to_string(), commit, cache: cache.to_path_buf() })
    }

    /// The index's newest commit, fetched into `cache` (only that commit,
    /// never the history).
    pub fn fetch(url: &str, cache: &Path) -> Result<Index, String> {
        let commit = git::fetch(url, &format!("refs/heads/{BRANCH}"), cache)
            .map_err(|e| format!("cannot read the registry index {url}: {e}"))?;
        Ok(Index { url: url.to_string(), commit, cache: cache.to_path_buf() })
    }

    /// The cached index, or the fetched one when there is none or
    /// `offline` is false and `fresh` asks for the newest.
    pub fn open(url: &str, cache: &Path, offline: bool, fresh: bool) -> Result<Index, String> {
        if offline || !fresh {
            if let Some(i) = Index::cached(url, cache) {
                return Ok(i);
            }
            if offline {
                return Err(format!(
                    "the registry index {url} is not in the cache, and this is an offline build; run `dovy fetch` while online"
                ));
            }
        }
        Index::fetch(url, cache)
    }

    /// The published versions of a package, newest first; empty when it
    /// is not in the index.
    pub fn versions(&self, name: &str) -> Result<Vec<Entry>, String> {
        let Some(files) = git::files_if_any(&self.url, &self.commit, &package_dir(name), &self.cache)? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for (path, bytes) in files {
            let text = String::from_utf8_lossy(&bytes);
            let e = parse_entry(&text)
                .map_err(|e| format!("the registry index {} has a bad entry {}: {e}", self.url, path.display()))?;
            out.push(e);
        }
        out.sort_by(|a, b| b.version.cmp(&a.version));
        Ok(out)
    }

    /// Every package of the index, each with its versions newest first.
    pub fn packages(&self) -> Result<Vec<Vec<Entry>>, String> {
        let files = git::files_if_any(&self.url, &self.commit, "packages", &self.cache)?.unwrap_or_default();
        let mut by_name: std::collections::BTreeMap<String, Vec<Entry>> = Default::default();
        for (path, bytes) in files {
            if path.extension().is_none_or(|x| x != "toml") {
                continue;
            }
            // A bad entry is skipped here; the index's checks keep them out.
            if let Ok(e) = parse_entry(&String::from_utf8_lossy(&bytes)) {
                by_name.entry(e.name.clone()).or_default().push(e);
            }
        }
        Ok(by_name
            .into_values()
            .map(|mut v| {
                v.sort_by(|a, b| b.version.cmp(&a.version));
                v
            })
            .collect())
    }
}

/// The packages that match every word of `query`, by name, keyword or
/// description, best first: an exact name, then a name that contains a
/// word, then the rest.
pub fn search<'a>(packages: &'a [Vec<Entry>], query: &str) -> Vec<&'a Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_ascii_lowercase).collect();
    let mut hits: Vec<(u8, &Entry)> = Vec::new();
    for versions in packages {
        let Some(e) = versions.iter().find(|e| !e.yanked && !e.version.is_pre()).or(versions.first()) else {
            continue;
        };
        let text =
            format!("{} {} {}", e.name, e.keywords.join(" "), e.description).to_ascii_lowercase().replace('_', " ");
        if !words.iter().all(|w| text.contains(&w.replace('_', " ")) || e.name.contains(w.as_str())) {
            continue;
        }
        let rank = if words.len() == 1 && e.name == words[0] {
            0
        } else if words.iter().any(|w| e.name.contains(w.as_str())) {
            1
        } else {
            2
        };
        hits.push((rank, e));
    }
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    hits.into_iter().map(|(_, e)| e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        Entry {
            name: "http".into(),
            version: Version::parse("1.4.3").unwrap(),
            repository: "github.com/dovy-lang/http".into(),
            dir: String::new(),
            tag: "v1.4.3".into(),
            commit: "9c52799e1b2f4a7d0c3e5b8a6f1d2c4e7a9b0c1d".into(),
            checksum: format!("sha256:{}", "6f".repeat(32)),
            description: "HTTP/1.1, HTTP/2 and HTTP/3".into(),
            keywords: vec!["web".into(), "client".into()],
            license: Some("MIT".into()),
            yanked: false,
        }
    }

    #[test]
    fn entries_round_trip() {
        let e = entry();
        assert_eq!(parse_entry(&write_entry(&e)).unwrap(), e);
        assert_eq!(entry_path("http", &e.version), "packages/ht/http/1.4.3.toml");
        assert_eq!(package_dir("x"), "packages/x_/x");
    }

    #[test]
    fn bad_entries_are_refused() {
        let text = write_entry(&entry());
        assert!(parse_entry(&text.replace("9c52799e", "9C52799E")).is_err());
        assert!(parse_entry(&format!("{text}owner = \"me\"\n")).is_err());
        assert!(parse_entry(&text.replace("name = \"http\"", "name = \"Http\"")).is_err());
    }

    #[test]
    fn search_ranks_names_first() {
        let mut other = entry();
        other.name = "router".into();
        other.description = "A router for http servers".into();
        let packages = vec![vec![entry()], vec![other]];
        let names: Vec<&str> = search(&packages, "http").iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["http", "router"]);
        assert_eq!(search(&packages, "router servers").len(), 1);
        assert!(search(&packages, "database").is_empty());
    }
}

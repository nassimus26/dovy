// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Resolution (chapter 12.4): from the manifests to one version of each
//! package, its commit and its source in the cache.
//!
//! The search is complete: it tries the candidate versions of each package
//! newest first, and goes back to an earlier choice when a later package
//! cannot be satisfied, so it finds a solution whenever one exists. The
//! lock file's choices are tried first, and are kept unless a requirement
//! no longer accepts them or `dovy update` asks for newer ones. A package
//! is identified by its normalized URL and directory; requirements on it
//! that stay inside one major version (one minor before 1.0) share one
//! version, and two major versions may coexist as different packages.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::git;
use crate::lock::Locked;
use crate::manifest::{self, Dep, Git, Manifest, Select, Source};
use crate::registry::{self, Entry, Index};
use crate::version::{self, Version};

/// How to resolve.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// `~/.dovy/cache`.
    pub cache: PathBuf,
    /// Use only the cache and `vendor/`; never reach the network.
    pub offline: bool,
    /// `dovy update`: `Some(empty)` moves every package to the newest
    /// version its requirements allow and follows branches; `Some(names)`
    /// only those packages.
    pub update: Option<Vec<String>>,
    /// Include the root's `[dev-dependencies]` (for `dovy test`).
    pub dev: bool,
}

/// A package of the resolved graph.
#[derive(Debug, Clone)]
pub struct Package {
    /// The name its packages are imported under: the key that first
    /// required it, made unique in the graph; `""` for the root.
    pub name: String,
    /// The directory holding its `dovy.toml`.
    pub root: PathBuf,
    pub manifest: Manifest,
    /// Its dependencies, by the key it imports them under.
    pub deps: Vec<(String, usize)>,
    /// Its entry in the lock file; `None` for the root.
    pub locked: Option<Locked>,
}

#[derive(Debug, Clone)]
pub struct Graph {
    /// The root first.
    pub packages: Vec<Package>,
    pub lock: Vec<Locked>,
    pub warnings: Vec<String>,
}

/// The package a requirement lands on.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum NodeKey {
    Path(PathBuf),
    /// A version requirement, on one compatibility line.
    Line(String, (u64, u64)),
    /// A tag, branch or commit.
    Fixed(String, String),
}

#[derive(Debug, Clone)]
struct Choice {
    version: Option<Version>,
    tag: Option<String>,
    branch: Option<String>,
    commit: Option<String>,
    checksum: Option<String>,
    root: PathBuf,
    manifest: Manifest,
}

/// A requirement, with who has it.
#[derive(Debug, Clone)]
struct Need {
    from: String,
    key: String,
    source: Source,
}

struct Resolver<'a> {
    opts: &'a Options,
    root_dir: PathBuf,
    root: Manifest,
    lock: Vec<Locked>,
    /// Version tags by URL: version, tag name, commit.
    tags: HashMap<String, Vec<(Version, String, String)>>,
    /// Every ref by URL.
    refs: HashMap<String, Vec<git::RemoteRef>>,
    warnings: Vec<String>,
    vendor: HashMap<String, PathBuf>,
    /// Registry indexes read, by URL, and whether each is the newest.
    indexes: HashMap<String, (Index, bool)>,
    /// The published versions of packages required from a registry, by
    /// identity: only these are chosen, and their commits and checksums
    /// must match the index.
    published: HashMap<String, (String, String, Vec<Entry>)>,
}

/// The line of a range requirement, which may span several: it joins the
/// one line other requirements on the package settle on, if there is one.
const ANY_LINE: (u64, u64) = (u64::MAX, u64::MAX);

/// A solution in progress: the choice of each package.
type Assign = BTreeMap<NodeKey, Choice>;

/// Why a search failed, as a sentence.
type Conflict = String;

/// Resolve `manifest`, in `root_dir`, against `lock` (the lock file's
/// entries, empty if there is none).
pub fn resolve(root_dir: &Path, manifest: &Manifest, lock: &[Locked], opts: &Options) -> Result<Graph, String> {
    let mut r = Resolver {
        opts,
        root_dir: root_dir.to_path_buf(),
        root: manifest.clone(),
        lock: lock.to_vec(),
        tags: HashMap::new(),
        refs: HashMap::new(),
        warnings: Vec::new(),
        vendor: read_vendor(&root_dir.join("vendor")),
        indexes: HashMap::new(),
        published: HashMap::new(),
    };
    let assign = r.solve(Assign::new(), 0)?;
    r.graph(assign)
}

/// `vendor/<dir>/.dovy-checksum` names the checksum of each vendored
/// package.
fn read_vendor(dir: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if let Ok(sum) = std::fs::read_to_string(e.path().join(".dovy-checksum")) {
            out.insert(sum.trim().to_string(), e.path());
        }
    }
    out
}

/// The checksum of a package's files: SHA-256 over each path and its
/// bytes with line endings normalized, in path order, independent of Git.
pub fn checksum(files: &[(PathBuf, Vec<u8>)]) -> String {
    let mut sorted: Vec<&(PathBuf, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut all = Vec::new();
    for (p, bytes) in sorted {
        let path = p.to_string_lossy().replace('\\', "/");
        all.extend_from_slice(path.as_bytes());
        all.push(0);
        let mut prev_cr = false;
        for &b in bytes {
            if prev_cr && b == b'\n' {
                all.pop();
            }
            all.push(b);
            prev_cr = b == b'\r';
        }
        all.push(0);
    }
    format!("sha256:{}", crate::hex_digest(&all))
}

/// Every file under `dir`, relative to it, skipping `.git` and `target`.
pub fn read_tree(dir: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>, String> {
    fn walk(base: &Path, at: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) -> Result<(), String> {
        let entries = std::fs::read_dir(at).map_err(|e| format!("cannot read {}: {e}", at.display()))?;
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name();
            if name == ".git" || name == "target" || name == ".dovy-checksum" {
                continue;
            }
            if p.is_dir() {
                walk(base, &p, out)?;
            } else {
                let bytes = std::fs::read(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
                out.push((p.strip_prefix(base).unwrap().to_path_buf(), bytes));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

impl Resolver<'_> {
    fn updating(&self, key: &str) -> bool {
        self.opts.update.as_ref().is_some_and(|u| u.is_empty() || u.iter().any(|n| n == key))
    }

    fn locked_for(&self, id: &str) -> Vec<&Locked> {
        self.lock.iter().filter(|l| l.id().is_some_and(|(i, _)| i == id)).collect()
    }

    fn network(&self, what: &str) -> Result<(), String> {
        if self.opts.offline {
            return Err(format!(
                "{what} needs the network, and this is an offline build; run `dovy fetch` while online"
            ));
        }
        Ok(())
    }

    /// The version tags of a repository, newest first.
    fn tags_of(&mut self, g: &Git) -> Result<Vec<(Version, String, String)>, String> {
        if let Some(t) = self.tags.get(&g.url) {
            return Ok(t.clone());
        }
        self.network(&format!("listing the versions of {}", g.url))?;
        let refs = git::list_refs(&g.url, &self.opts.cache)?;
        let mut tags: Vec<(Version, String, String)> = refs
            .iter()
            .filter_map(|r| {
                let tag = r.name.strip_prefix("refs/tags/")?;
                Some((Version::from_tag(tag, &g.dir)?, tag.to_string(), r.commit.clone()))
            })
            .collect();
        tags.sort_by(|a, b| b.0.cmp(&a.0));
        if let Some((index, name, _)) = self.published.get(&g.id).cloned() {
            // From a registry: only its published versions, at the commits
            // it recorded.
            let entries = self.index(&index, true)?.versions(&name)?;
            let mut kept = Vec::new();
            for t in tags {
                match entries.iter().find(|e| e.version == t.0) {
                    Some(e) if e.yanked => {}
                    Some(e) if e.commit != t.2 => self.warnings.push(format!(
                        "version {} of `{name}` is skipped: its tag {} of {} now points to commit {}, and the registry recorded {}",
                        t.0, t.1, g.url, t.2, e.commit
                    )),
                    Some(_) => kept.push(t),
                    None => {}
                }
            }
            tags = kept;
            self.published.insert(g.id.clone(), (index, name, entries));
        }
        self.tags.insert(g.url.clone(), tags.clone());
        self.refs.insert(g.url.clone(), refs);
        Ok(tags)
    }

    /// The source of a commit in the cache (or `vendor/`), fetching it by
    /// `refname` when missing. With `expect`, the checksum must match.
    fn materialize(
        &mut self,
        g: &Git,
        refname: &str,
        commit: Option<&str>,
        expect: Option<&str>,
    ) -> Result<(String, String, PathBuf), String> {
        if let Some(sum) = expect {
            if let Some(dir) = self.vendor.get(sum) {
                return Ok((commit.unwrap_or_default().to_string(), sum.to_string(), dir.clone()));
            }
            let dir = src_dir(&self.opts.cache, sum);
            if dir.join("dovy.toml").is_file() {
                return Ok((commit.unwrap_or_default().to_string(), sum.to_string(), dir));
            }
        }
        self.network(&format!("fetching {} of {}", refname.trim_start_matches("refs/tags/"), g.url))
            .map_err(|e| format!("{e} (it is in neither the cache nor `vendor/`)"))?;
        let got = git::fetch(&g.url, refname, &self.opts.cache)?;
        if let Some(c) = commit
            && c != got
        {
            let tag = refname.trim_start_matches("refs/tags/");
            return Err(format!(
                "the tag {tag} of {} moved: it pointed to commit {c} when the lock file was written, and now points to {got}; if that is expected, run `dovy update`",
                g.url
            ));
        }
        let files = git::files(&g.url, &got, &g.dir, &self.opts.cache)?;
        let sum = checksum(&files);
        if let Some(e) = expect
            && e != sum
        {
            return Err(format!(
                "the source of {} at commit {got} does not match the lock file's checksum ({e}, found {sum})",
                g.url
            ));
        }
        let dir = src_dir(&self.opts.cache, &sum);
        if !dir.join("dovy.toml").is_file() {
            extract(&files, &dir)?;
        }
        Ok((got, sum, dir))
    }

    fn manifest_in(&self, dir: &Path, what: &str) -> Result<Manifest, String> {
        let text = std::fs::read_to_string(dir.join("dovy.toml")).map_err(|_| format!("{what} has no dovy.toml"))?;
        manifest::parse(&text, dir).map_err(|e| format!("{what}: {e}"))
    }

    /// The node a requirement lands on: for a version requirement, the
    /// line of its newest matching version.
    fn node_of(&mut self, need: &Need) -> Result<NodeKey, String> {
        Ok(match &need.source {
            Source::Path(p) => {
                let p = std::fs::canonicalize(p)
                    .map_err(|e| format!("`{}` needs the path dependency {}: {e}", need.from, p.display()))?;
                NodeKey::Path(p)
            }
            Source::Git(g) => match &g.select {
                Select::Version(r) if r.is_range() => NodeKey::Line(g.id.clone(), ANY_LINE),
                Select::Version(_) | Select::Newest => {
                    let req = match &g.select {
                        Select::Version(r) => Some(r.clone()),
                        _ => None,
                    };
                    // A locked version that still matches, without the network.
                    let locked = self
                        .locked_for(&g.id)
                        .into_iter()
                        .filter(|l| l.tag.is_some())
                        .filter_map(|l| Version::parse(l.version.as_deref()?))
                        .filter(|v| req.as_ref().is_none_or(|r| r.matches(v)))
                        .max();
                    match locked {
                        Some(v) if !self.updating(&need.key) => NodeKey::Line(g.id.clone(), version::line(&v)),
                        _ => {
                            let tags = self.tags_of(g)?;
                            let newest = tags
                                .iter()
                                .map(|t| &t.0)
                                .find(|v| match &req {
                                    Some(r) => r.matches(v),
                                    None => !v.is_pre(),
                                })
                                .ok_or_else(|| match &req {
                                    _ if tags.is_empty() => format!(
                                        "{} has no version tags (like `v1.0.0`); `{}` can name a `tag`, `branch` or `rev` instead",
                                        g.url, need.from
                                    ),
                                    Some(r) => format!(
                                        "`{}` needs `{}` {r}, and no version tag of {} matches it (the newest is {})",
                                        need.from, need.key, g.url, tags[0].0
                                    ),
                                    None => format!("{} has only pre-release tags; ask for one in a requirement", g.url),
                                })?;
                            NodeKey::Line(g.id.clone(), version::line(newest))
                        }
                    }
                }
                Select::Tag(t) => NodeKey::Fixed(g.id.clone(), format!("tag {t}")),
                Select::Branch(b) => NodeKey::Fixed(g.id.clone(), format!("branch {b}")),
                Select::Rev(c) => NodeKey::Fixed(g.id.clone(), format!("commit {c}")),
            },
            Source::Registry(r) => return Err(format!("`{}` from a registry was not looked up", r.package)),
        })
    }

    /// Every requirement reachable from the root through the packages
    /// chosen so far, by the node it lands on.
    fn collect(&mut self, assign: &Assign) -> Result<BTreeMap<NodeKey, Vec<Need>>, String> {
        let mut out: BTreeMap<NodeKey, Vec<Need>> = BTreeMap::new();
        let mut todo: Vec<(String, Vec<Dep>)> = Vec::new();
        let mut root_deps = self.root.dependencies.clone();
        if self.opts.dev {
            root_deps.extend(self.root.dev_dependencies.clone());
        }
        todo.push((self.root.name.clone(), root_deps));
        let mut seen: HashSet<NodeKey> = HashSet::new();
        while let Some((from, deps)) = todo.pop() {
            for d in deps {
                let source = self.concrete(&d)?;
                let need = Need { from: from.clone(), key: d.key.clone(), source };
                let node = self.node_of(&need)?;
                out.entry(node.clone()).or_default().push(need);
                if seen.insert(node.clone())
                    && let Some(c) = assign.get(&node)
                {
                    todo.push((d.key.clone(), c.manifest.dependencies.clone()));
                }
            }
        }
        // A range joins the single line its package has elsewhere.
        let ranges: Vec<NodeKey> =
            out.keys().filter(|k| matches!(k, NodeKey::Line(_, l) if *l == ANY_LINE)).cloned().collect();
        for r in ranges {
            let NodeKey::Line(id, _) = &r else { continue };
            let lines: Vec<NodeKey> =
                out.keys().filter(|k| matches!(k, NodeKey::Line(i, l) if i == id && *l != ANY_LINE)).cloned().collect();
            if let [one] = lines.as_slice() {
                let moved = out.remove(&r).unwrap_or_default();
                out.get_mut(one).unwrap().extend(moved);
            }
        }
        Ok(out)
    }

    /// The node a dependency of a chosen package lands on, after ranges
    /// join their package's line.
    fn settle(&mut self, need: &Need, assign: &Assign) -> Result<NodeKey, String> {
        let node = self.node_of(need)?;
        if let NodeKey::Line(id, l) = &node
            && *l == ANY_LINE
        {
            let lines: Vec<&NodeKey> =
                assign.keys().filter(|k| matches!(k, NodeKey::Line(i, l) if i == id && *l != ANY_LINE)).collect();
            if let [one] = lines.as_slice() {
                return Ok((*one).clone());
            }
        }
        Ok(node)
    }

    /// A registry's index, the cached one unless `fresh` asks for the
    /// newest.
    fn index(&mut self, url: &str, fresh: bool) -> Result<&Index, String> {
        let have = self.indexes.get(url).map(|(_, f)| *f);
        let want_fetch = match have {
            None => true,
            Some(f) => fresh && !f && !self.opts.offline,
        };
        if want_fetch {
            let fresh = fresh || Index::cached(url, &self.opts.cache).is_none();
            let i = Index::open(url, &self.opts.cache, self.opts.offline, fresh)?;
            self.indexes.insert(url.to_string(), (i, fresh && !self.opts.offline));
        }
        Ok(&self.indexes[url].0)
    }

    /// A dependency's source with a registry package turned into its Git
    /// repository, and `[patch]` applied.
    fn concrete(&mut self, d: &Dep) -> Result<Source, String> {
        let Source::Registry(r) = &d.source else { return Ok(self.patched(d.source.clone())) };
        let home = self.opts.cache.parent().map(Path::to_path_buf).unwrap_or_else(dovy_home);
        let url = match &r.index {
            Some(u) => manifest::normalize_url(u)?.0,
            None => registry::index_url(r.registry.as_deref(), &self.root.registries, &home)?,
        };
        let updating = self.updating(&d.key);
        let mut entries = match self.index(&url, updating) {
            Ok(i) => i.versions(&r.package)?,
            Err(e) => {
                // Offline without the index: the lock file knows where it was.
                if let Some(l) = self.lock.iter().find(|l| l.name == d.key && l.source.starts_with("git+")) {
                    let (u, id) = manifest::normalize_url(&l.source["git+".len()..])?;
                    let id = if l.dir.is_empty() { id } else { format!("{id}#{}", l.dir) };
                    let g = Git { url: u, id, dir: l.dir.clone(), select: Select::Version(r.req.clone()) };
                    return Ok(self.patched(Source::Git(g)));
                }
                return Err(e);
            }
        };
        if entries.is_empty() && !self.opts.offline && !updating {
            entries = self.index(&url, true)?.versions(&r.package)?;
        }
        let Some(newest) = entries.first() else {
            return Err(format!(
                "`{}` is not in the registry {url}; find packages with `dovy search`, or name its repository: `{} = \"github.com/owner/repo@{}\"`",
                r.package, d.key, r.req
            ));
        };
        let (fetch, id) = newest.source()?;
        let g = Git { url: fetch, id: id.clone(), dir: newest.dir.clone(), select: Select::Version(r.req.clone()) };
        self.published.insert(id, (url, r.package.clone(), entries));
        Ok(self.patched(Source::Git(g)))
    }

    fn patched(&self, s: Source) -> Source {
        if let Source::Git(g) = &s
            && let Some((_, p)) = self.root.patches.iter().find(|(id, _)| *id == g.id)
        {
            return p.clone();
        }
        s
    }

    /// Whether a choice satisfies every requirement on its node.
    fn satisfies(c: &Choice, needs: &[Need]) -> bool {
        needs.iter().all(|n| match &n.source {
            Source::Git(Git { select: Select::Version(r), .. }) => c.version.as_ref().is_some_and(|v| r.matches(v)),
            _ => true,
        })
    }

    /// The candidates for a node, best first.
    fn candidates(&mut self, node: &NodeKey, needs: &[Need]) -> Result<Vec<Choice>, String> {
        let first = &needs[0];
        match (node, &first.source) {
            (NodeKey::Path(p), _) => {
                let m = self.manifest_in(p, &format!("the path dependency {}", p.display()))?;
                Ok(vec![Choice {
                    version: m.version.clone(),
                    tag: None,
                    branch: None,
                    commit: None,
                    checksum: None,
                    root: p.clone(),
                    manifest: m,
                }])
            }
            (NodeKey::Line(id, line), Source::Git(g)) => {
                let updating = needs.iter().any(|n| self.updating(&n.key));
                let mut out = Vec::new();
                // The locked version first, if it still fits.
                let locked: Vec<Locked> = self.locked_for(id).into_iter().cloned().collect();
                if !updating {
                    for l in &locked {
                        let Some(v) = l.version.as_deref().and_then(Version::parse) else { continue };
                        if (*line != ANY_LINE && version::line(&v) != *line) || l.tag.is_none() {
                            continue;
                        }
                        let tag = l.tag.clone().unwrap();
                        let c = self.choice(
                            g,
                            &format!("refs/tags/{tag}"),
                            Some(v),
                            Some(tag),
                            None,
                            l.commit.as_deref(),
                            l.checksum.as_deref(),
                        )?;
                        if Self::satisfies(&c, needs) {
                            out.push(c);
                        }
                    }
                    if !out.is_empty() {
                        return Ok(out);
                    }
                }
                let tags = self.tags_of(g)?;
                let wants_pre = needs.iter().any(|n| matches!(&n.source, Source::Git(Git { select: Select::Version(r), .. }) if r.text().contains('-')));
                for (v, tag, _) in tags {
                    if (*line != ANY_LINE && version::line(&v) != *line) || (v.is_pre() && !wants_pre) {
                        continue;
                    }
                    let probe = Choice {
                        version: Some(v.clone()),
                        tag: None,
                        branch: None,
                        commit: None,
                        checksum: None,
                        root: PathBuf::new(),
                        manifest: self.root.clone(),
                    };
                    if !Self::satisfies(&probe, needs) {
                        continue;
                    }
                    let c = self.choice(
                        g,
                        &format!("refs/tags/{tag}"),
                        Some(v.clone()),
                        Some(tag.clone()),
                        None,
                        None,
                        None,
                    )?;
                    // The tagged commit's manifest must say the same version.
                    if c.manifest.version.as_ref() != Some(&v) {
                        let found = c.manifest.version.as_ref().map_or("none".to_string(), |v| v.to_string());
                        self.warnings
                            .push(format!("the tag {tag} of {} is ignored: its dovy.toml says version {found}", g.url));
                        continue;
                    }
                    out.push(c);
                }
                Ok(out)
            }
            (NodeKey::Fixed(id, _), Source::Git(g)) => {
                let locked: Option<Locked> = self
                    .locked_for(id)
                    .into_iter()
                    .find(|l| match &g.select {
                        Select::Tag(t) => l.tag.as_ref() == Some(t),
                        Select::Branch(b) => l.branch.as_ref() == Some(b),
                        Select::Rev(r) => l.commit.as_ref().is_some_and(|c| c.starts_with(r.as_str())),
                        _ => false,
                    })
                    .cloned();
                let keep = locked.filter(|_| !needs.iter().any(|n| self.updating(&n.key)));
                let c = match (&g.select, keep) {
                    (Select::Tag(t), l) => self.choice(
                        g,
                        &format!("refs/tags/{t}"),
                        None,
                        Some(t.clone()),
                        None,
                        l.as_ref().and_then(|l| l.commit.as_deref()),
                        l.as_ref().and_then(|l| l.checksum.as_deref()),
                    )?,
                    (Select::Branch(b), Some(l)) => {
                        let commit = l.commit.clone().unwrap_or_default();
                        // The locked commit goes with the cached source, so the lock
                        // file keeps it.
                        self.choice(
                            g,
                            &commit,
                            None,
                            None,
                            Some(b.clone()),
                            l.commit.as_deref(),
                            l.checksum.as_deref(),
                        )?
                    }
                    (Select::Branch(b), None) => {
                        self.network(&format!("following the branch {b} of {}", g.url))?;
                        let refs = git::list_refs(&g.url, &self.opts.cache)?;
                        let head = refs
                            .iter()
                            .find(|r| r.name == format!("refs/heads/{b}"))
                            .ok_or_else(|| format!("{} has no branch {b}", g.url))?
                            .commit
                            .clone();
                        self.choice(g, &head, None, None, Some(b.clone()), None, None)?
                    }
                    (Select::Rev(r), l) => {
                        let full = match &l {
                            Some(l) => l.commit.clone().unwrap_or_default(),
                            None if r.len() == 40 => r.clone(),
                            None => {
                                self.network(&format!("finding commit {r} of {}", g.url))?;
                                git::resolve_prefix(&g.url, r, &self.opts.cache)?
                            }
                        };
                        self.choice(
                            g,
                            &full,
                            None,
                            None,
                            None,
                            l.as_ref().and_then(|l| l.commit.as_deref()),
                            l.as_ref().and_then(|l| l.checksum.as_deref()),
                        )?
                    }
                    _ => unreachable!("a fixed node has a tag, branch or commit"),
                };
                let mut c = c;
                c.version = c.manifest.version.clone();
                Ok(vec![c])
            }
            _ => unreachable!("a version or fixed node comes from Git"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn choice(
        &mut self,
        g: &Git,
        refname: &str,
        version: Option<Version>,
        tag: Option<String>,
        branch: Option<String>,
        commit: Option<&str>,
        checksum: Option<&str>,
    ) -> Result<Choice, String> {
        let (commit, sum, root) = self.materialize(g, refname, commit, checksum)?;
        if let (Some(v), Some((_, name, entries))) = (&version, self.published.get(&g.id))
            && let Some(e) = entries.iter().find(|e| &e.version == v)
            && (e.checksum != sum || (!commit.is_empty() && e.commit != commit))
        {
            return Err(format!(
                "version {v} of `{name}` from {} does not match the registry: it recorded commit {} with checksum {}, and found commit {commit} with checksum {sum}",
                g.url, e.commit, e.checksum
            ));
        }
        let manifest = self.manifest_in(&root, &g.url)?;
        if manifest.dependencies.iter().any(|d| matches!(d.source, Source::Path(_))) {
            return Err(format!("{} has a `path` dependency, which only works on its author's machine", g.url));
        }
        Ok(Choice { version, tag, branch, commit: Some(commit), checksum: Some(sum), root, manifest })
    }

    /// The search: settle the first package whose requirements the current
    /// choices do not meet, trying its candidates in turn.
    fn solve(&mut self, assign: Assign, depth: usize) -> Result<Assign, Conflict> {
        if depth > 10_000 {
            return Err("the dependency graph is too large to resolve".into());
        }
        let needs = self.collect(&assign)?;
        let open = needs.iter().find(|(k, n)| assign.get(*k).is_none_or(|c| !Self::satisfies(c, n)));
        let Some((node, node_needs)) = open else { return Ok(assign) };
        let (node, node_needs) = (node.clone(), node_needs.clone());
        if assign.contains_key(&node) {
            // A later requirement rejects an earlier choice: go back.
            return Err(explain(&node_needs));
        }
        let candidates = self.candidates(&node, &node_needs)?;
        if candidates.is_empty() {
            return Err(explain(&node_needs));
        }
        let mut last = None;
        for c in candidates {
            let mut next = assign.clone();
            next.insert(node.clone(), c);
            match self.solve(next, depth + 1) {
                Ok(done) => return Ok(done),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| explain(&node_needs)))
    }

    /// Name every package and pin it.
    fn graph(mut self, assign: Assign) -> Result<Graph, String> {
        let mut packages = vec![Package {
            name: String::new(),
            root: self.root_dir.clone(),
            manifest: self.root.clone(),
            deps: Vec::new(),
            locked: None,
        }];
        let mut index: HashMap<NodeKey, usize> = HashMap::new();
        let mut used: HashSet<String> = HashSet::new();
        // Breadth first from the root, so direct dependencies keep their
        // keys as names.
        let mut queue = vec![0usize];
        let mut head = 0;
        while head < queue.len() {
            let p = queue[head];
            head += 1;
            let mut deps = packages[p].manifest.dependencies.clone();
            if p == 0 && self.opts.dev {
                deps.extend(self.root.dev_dependencies.clone());
            }
            for d in deps {
                let from = if p == 0 { self.root.name.clone() } else { packages[p].name.clone() };
                let need = Need { from, key: d.key.clone(), source: self.concrete(&d)? };
                let node = self.settle(&need, &assign)?;
                let i = match index.get(&node) {
                    Some(i) => *i,
                    None => {
                        let c = &assign[&node];
                        let mut name = d.key.clone();
                        let mut n = 2;
                        while used.contains(&name) {
                            name = format!("{}~{n}", d.key);
                            n += 1;
                        }
                        used.insert(name.clone());
                        let locked = lock_entry(&name, &need.source, c, &self.root_dir);
                        packages.push(Package {
                            name,
                            root: c.root.clone(),
                            manifest: c.manifest.clone(),
                            deps: Vec::new(),
                            locked: Some(locked),
                        });
                        let i = packages.len() - 1;
                        index.insert(node.clone(), i);
                        queue.push(i);
                        i
                    }
                };
                packages[p].deps.push((d.key, i));
            }
        }
        if let Some(cycle) = dependency_cycle(&packages) {
            return Err(format!(
                "dependencies may not depend on each other in a cycle: {}; packages of one project may, so merge them into one project or move what they share into a third library",
                cycle.join(" → ")
            ));
        }
        // A library's own users cannot share a version with a branch or commit.
        for p in &packages[1..] {
            for d in &p.manifest.dependencies {
                if let Source::Git(Git { select: Select::Branch(_) | Select::Rev(_), .. }) = d.source {
                    self.warnings.push(format!(
                        "`{}` depends on `{}` by branch or commit, so its users cannot share a version of it",
                        p.name, d.key
                    ));
                }
            }
        }
        let lock = packages[1..].iter().filter_map(|p| p.locked.clone()).collect();
        Ok(Graph { packages, lock, warnings: self.warnings })
    }
}

fn lock_entry(name: &str, source: &Source, c: &Choice, root: &Path) -> Locked {
    match source {
        // Relative to the project, so the lock file is the same on every machine.
        Source::Path(p) => {
            Locked { name: name.into(), source: format!("path+{}", relative_path(root, p)), ..Default::default() }
        }
        // Resolution turns registry packages into their repositories first.
        Source::Registry(r) => {
            Locked { name: name.into(), source: format!("registry+{}", r.package), ..Default::default() }
        }
        Source::Git(g) => Locked {
            name: name.into(),
            source: format!("git+{}", g.url),
            dir: g.dir.clone(),
            version: c.version.as_ref().map(|v| v.to_string()),
            tag: c.tag.clone(),
            branch: c.branch.clone(),
            commit: c.commit.clone(),
            checksum: c.checksum.clone(),
        },
    }
}

/// `path` lexically: `.` dropped and `..` taking off the part before it.
fn lexical(path: &Path) -> Vec<std::path::Component<'_>> {
    use std::path::Component;
    let mut out: Vec<Component<'_>> = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir if matches!(out.last(), Some(Component::Normal(_))) => {
                out.pop();
            }
            _ => out.push(c),
        }
    }
    out
}

/// `path` without the `\\?\` that Windows writes before a path it has
/// resolved: `\\?\D:\app` and `D:\app` are the same folder.
fn plain(path: &Path) -> std::borrow::Cow<'_, Path> {
    #[cfg(windows)]
    if let Some(rest) = path.to_str().and_then(|p| p.strip_prefix(r"\\?\"))
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return Path::new(rest).into();
    }
    path.into()
}

/// `to` as a path from the directory `from`, with `/` between its parts
/// (`../utils`), worked out without reading the disk; as it is when the
/// two share no root.
pub fn relative_path(from: &Path, to: &Path) -> String {
    let (from, to) = (&*plain(from), &*plain(to));
    let (a, b) = (lexical(from), lexical(to));
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 || from.is_absolute() != to.is_absolute() {
        return to.display().to_string();
    }
    let mut parts: Vec<String> = vec!["..".to_string(); a.len() - common];
    parts.extend(b[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    if parts.is_empty() { ".".to_string() } else { parts.join("/") }
}

/// A conflict as a chain of who needs what.
fn explain(needs: &[Need]) -> String {
    let parts: Vec<String> = needs
        .iter()
        .map(|n| match &n.source {
            Source::Git(g) => format!("`{}` needs `{}` {}", n.from, n.key, g.select),
            Source::Path(p) => format!("`{}` needs `{}` from {}", n.from, n.key, p.display()),
            Source::Registry(r) => format!("`{}` needs `{}` {}", n.from, n.key, r.req),
        })
        .collect();
    let key = &needs[0].key;
    match parts.len() {
        1 => format!("{}, and no version of `{key}` satisfies it", parts[0]),
        _ => format!("{}, and no version of `{key}` satisfies them all", parts.join(", ")),
    }
}

/// Where a package's source is kept in the cache, by its checksum.
pub fn src_dir(cache: &Path, checksum: &str) -> PathBuf {
    cache.join("src").join(checksum.trim_start_matches("sha256:").get(..32).unwrap_or(checksum))
}

/// Write a package's files into `dir`, read-only, atomically.
fn extract(files: &[(PathBuf, Vec<u8>)], dir: &Path) -> Result<(), String> {
    let tmp = dir.with_extension(format!("tmp{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    for (p, bytes) in files {
        let path = tmp.join(p);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("cannot write the cache: {e}"))?;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("cannot write the cache: {e}"))?;
        if let Ok(meta) = std::fs::metadata(&path) {
            let mut perm = meta.permissions();
            perm.set_readonly(true);
            let _ = std::fs::set_permissions(&path, perm);
        }
    }
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot write the cache: {e}"))?;
    }
    match std::fs::rename(&tmp, dir) {
        Ok(()) => Ok(()),
        // Another build extracted it first.
        Err(_) if dir.join("dovy.toml").is_file() => {
            let _ = std::fs::remove_dir_all(&tmp);
            Ok(())
        }
        Err(e) => Err(format!("cannot write the cache: {e}")),
    }
}

/// `~/.dovy`, or `DOVY_HOME`.
pub fn dovy_home() -> PathBuf {
    if let Some(h) = std::env::var_os("DOVY_HOME") {
        return PathBuf::from(h);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    PathBuf::from(home).join(".dovy")
}

/// Copy every dependency's source into `vendor/<name>-<version>`, with its
/// checksum beside it; returns the directories written.
pub fn vendor(graph: &Graph, root: &Path) -> Result<Vec<PathBuf>, String> {
    let vendor = root.join("vendor");
    let mut out = Vec::new();
    for p in &graph.packages[1..] {
        let Some(l) = &p.locked else { continue };
        let Some(sum) = &l.checksum else { continue };
        let label = l
            .version
            .clone()
            .or_else(|| l.commit.as_ref().map(|c| c[..12.min(c.len())].to_string()))
            .unwrap_or_default();
        let dir = vendor.join(format!("{}-{label}", p.name.replace('~', "-")));
        let files = read_tree(&p.root)?;
        let _ = std::fs::remove_dir_all(&dir);
        for (rel, bytes) in &files {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap())
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            std::fs::write(&path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        std::fs::write(dir.join(".dovy-checksum"), format!("{sum}\n")).map_err(|e| e.to_string())?;
        out.push(dir);
    }
    Ok(out)
}

/// A cycle among the libraries of the graph, by their names, if there is
/// one (chapter 12.2): versions and the lock file need an order in which
/// each library comes after what it depends on.
fn dependency_cycle(packages: &[Package]) -> Option<Vec<String>> {
    fn visit(p: usize, packages: &[Package], state: &mut [u8], stack: &mut Vec<usize>) -> Option<Vec<usize>> {
        state[p] = 1;
        stack.push(p);
        for &(_, q) in &packages[p].deps {
            if state[q] == 1 {
                let start = stack.iter().position(|x| *x == q).unwrap_or(0);
                let mut c = stack[start..].to_vec();
                c.push(q);
                return Some(c);
            }
            if state[q] == 0
                && let Some(c) = visit(q, packages, state, stack)
            {
                return Some(c);
            }
        }
        stack.pop();
        state[p] = 2;
        None
    }
    let mut state = vec![0u8; packages.len()];
    let cycle = visit(0, packages, &mut state, &mut Vec::new())?;
    Some(
        cycle
            .into_iter()
            .map(
                |i| {
                    if packages[i].name.is_empty() {
                        packages[i].manifest.name.clone()
                    } else {
                        packages[i].name.clone()
                    }
                },
            )
            .collect(),
    )
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn a_resolved_path_is_the_same_folder() {
        let rel = |a: &str, b: &str| relative_path(Path::new(a), Path::new(b));
        assert_eq!(rel(r"D:\ws", r"\\?\D:\ws\db\sql"), "db/sql");
        assert_eq!(rel(r"\\?\D:\ws", r"\\?\D:\ws\db\app\../sql"), "db/sql");
        assert_eq!(rel(r"C:\ws", r"D:\ws"), r"D:\ws");
    }
}

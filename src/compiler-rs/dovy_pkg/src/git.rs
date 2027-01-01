// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The built-in Git client (chapter 12.4): list a repository's tags and
//! branches over the Git protocol, fetch one commit without its history,
//! and read or extract its files. `dovy` needs no Git installed for
//! `https://` and SSH repositories.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use gix::remote::Direction;

/// A reference a repository advertises, with the commit it ends at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRef {
    /// `refs/tags/v1.4.2`, `refs/heads/main`.
    pub name: String,
    /// The full hash of the commit, after peeling an annotated tag.
    pub commit: String,
}

fn err(what: &str) -> impl Fn(&dyn std::fmt::Display) -> String + '_ {
    move |e| format!("{what}: {e}")
}

const SPECS: [&str; 2] = ["+refs/tags/*:refs/tags/*", "+refs/heads/*:refs/remotes/origin/*"];

/// The bare repository that caches fetched objects of `url`, under `cache`.
fn cache_repo(url: &str, cache: &Path) -> Result<gix::Repository, String> {
    let dir = cache.join("git").join(&crate::hex_digest(url.as_bytes())[..24]);
    if dir.join("HEAD").is_file() {
        return gix::open(&dir).map_err(|e| err("cannot open the cache")(&e));
    }
    std::fs::create_dir_all(&dir).map_err(|e| err("cannot create the cache")(&e))?;
    gix::init_bare(&dir).map_err(|e| err("cannot create the cache")(&e))
}

/// Every tag and branch of the repository at `url`, without fetching any
/// object. Uses `cache` for a bare repository to talk from.
pub fn list_refs(url: &str, cache: &Path) -> Result<Vec<RemoteRef>, String> {
    let repo = cache_repo(url, cache)?;
    let remote = repo
        .remote_at(url)
        .map_err(|e| err("invalid repository URL")(&e))?
        .with_refspecs(SPECS, Direction::Fetch)
        .map_err(|e| err("invalid refspec")(&e))?;
    let conn = remote.connect(Direction::Fetch).map_err(|e| err(&format!("cannot reach {url}"))(&e))?;
    let (map, _) = conn
        .ref_map(gix::progress::Discard, Default::default())
        .map_err(|e| err(&format!("cannot list the tags of {url}"))(&e))?;
    let mut out = Vec::new();
    for r in &map.remote_refs {
        use gix::protocol::handshake::Ref;
        let (name, commit) = match r {
            Ref::Peeled { full_ref_name, object, .. } | Ref::Direct { full_ref_name, object } => {
                (full_ref_name.to_string(), object.to_string())
            }
            Ref::Symbolic { .. } | Ref::Unborn { .. } => continue,
        };
        out.push(RemoteRef { name, commit });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Fetch the commit `refname` names (a tag or branch ref, or a commit
/// hash), without history, into the cache. Returns the commit's hash.
pub fn fetch(url: &str, refname: &str, cache: &Path) -> Result<String, String> {
    let repo = cache_repo(url, cache)?;
    let is_hash = refname.len() == 40 && refname.bytes().all(|b| b.is_ascii_hexdigit());
    if is_hash && repo.find_object(gix::ObjectId::from_hex(refname.as_bytes()).unwrap()).is_ok() {
        return Ok(refname.to_string());
    }
    let spec = if is_hash { refname.to_string() } else { format!("+{refname}:{refname}") };
    let remote = repo
        .remote_at(url)
        .map_err(|e| err("invalid repository URL")(&e))?
        .with_refspecs([spec.as_str()], Direction::Fetch)
        .map_err(|e| err("invalid refspec")(&e))?;
    let conn = remote.connect(Direction::Fetch).map_err(|e| err(&format!("cannot reach {url}"))(&e))?;
    let prepare = conn
        .prepare_fetch(gix::progress::Discard, Default::default())
        .map_err(|e| err(&format!("cannot fetch {refname} from {url}"))(&e))?
        .with_shallow(gix::remote::fetch::Shallow::DepthAtRemote(NonZeroU32::new(1).unwrap()));
    let interrupt = AtomicBool::new(false);
    prepare
        .receive(gix::progress::Discard, &interrupt)
        .map_err(|e| err(&format!("cannot fetch {refname} from {url}"))(&e))?;
    let repo = gix::open(repo.path()).map_err(|e| err("cannot open the cache")(&e))?;
    if is_hash {
        return Ok(refname.to_string());
    }
    let mut r = repo.find_reference(refname).map_err(|e| err(&format!("{url} has no {refname}"))(&e))?;
    let id = r.peel_to_id().map_err(|e| err(&format!("cannot read {refname}"))(&e))?;
    let commit = repo
        .find_object(id)
        .and_then(|o| o.peel_to_commit())
        .map_err(|e| err(&format!("{refname} is not a commit"))(&e))?;
    Ok(commit.id.to_string())
}

fn commit_tree<'r>(repo: &'r gix::Repository, commit: &str) -> Result<gix::Tree<'r>, String> {
    let id = gix::ObjectId::from_hex(commit.as_bytes()).map_err(|e| err("invalid commit")(&e))?;
    repo.find_object(id)
        .map_err(|e| err(&format!("commit {commit} is not fetched"))(&e))?
        .peel_to_tree()
        .map_err(|e| err(&format!("commit {commit} has no tree"))(&e))
}

/// The bytes of `path` in `commit`, if the file exists. The commit must
/// have been fetched from `url`.
pub fn read_file(url: &str, commit: &str, path: &str, cache: &Path) -> Result<Option<Vec<u8>>, String> {
    let repo = cache_repo(url, cache)?;
    let tree = commit_tree(&repo, commit)?;
    let Some(entry) = tree.lookup_entry_by_path(path).map_err(|e| err("cannot read the tree")(&e))? else {
        return Ok(None);
    };
    let obj = entry.object().map_err(|e| err("cannot read a file")(&e))?;
    Ok(Some(obj.data.clone()))
}

/// The files under `dir` (`""` for all) in `commit`, as relative paths
/// with their bytes, in path order.
pub fn files(url: &str, commit: &str, dir: &str, cache: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>, String> {
    files_if_any(url, commit, dir, cache)?.ok_or_else(|| format!("commit {commit} of {url} has no directory {dir}"))
}

/// As [`files`], with `None` when `commit` has no directory `dir`.
pub fn files_if_any(
    url: &str,
    commit: &str,
    dir: &str,
    cache: &Path,
) -> Result<Option<Vec<(PathBuf, Vec<u8>)>>, String> {
    let repo = cache_repo(url, cache)?;
    let mut tree = commit_tree(&repo, commit)?;
    if !dir.is_empty() {
        let Some(entry) = tree.lookup_entry_by_path(dir).map_err(|e| err("cannot read the tree")(&e))? else {
            return Ok(None);
        };
        tree = entry
            .object()
            .map_err(|e| err("cannot read a directory")(&e))?
            .peel_to_tree()
            .map_err(|e| err(&format!("{dir} is not a directory"))(&e))?;
    }
    let mut out = Vec::new();
    walk(&repo, tree, PathBuf::new(), &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Some(out))
}

/// The commit `refname` (such as `refs/heads/main`) was at when it was
/// last fetched from `url` into the cache, without the network.
pub fn cached_ref(url: &str, refname: &str, cache: &Path) -> Option<String> {
    let repo = cache_repo(url, cache).ok()?;
    let mut r = repo.find_reference(refname).ok()?;
    let id = r.peel_to_id().ok()?;
    Some(id.to_string())
}

fn walk(
    repo: &gix::Repository,
    tree: gix::Tree<'_>,
    at: PathBuf,
    out: &mut Vec<(PathBuf, Vec<u8>)>,
) -> Result<(), String> {
    for entry in tree.iter() {
        let entry = entry.map_err(|e| err("cannot read the tree")(&e))?;
        let name = entry.filename().to_string();
        let path = at.join(&name);
        let obj = repo.find_object(entry.oid()).map_err(|e| err("cannot read an object")(&e))?;
        if entry.mode().is_tree() {
            walk(repo, obj.into_tree(), path, out)?;
        } else if entry.mode().is_blob() {
            out.push((path, obj.data.clone()));
        }
    }
    Ok(())
}

/// The full hash of the commit an abbreviated hash names, fetching the
/// repository's branches and tags with their history to find it.
pub fn resolve_prefix(url: &str, prefix: &str, cache: &Path) -> Result<String, String> {
    let repo = cache_repo(url, cache)?;
    let remote = repo
        .remote_at(url)
        .map_err(|e| err("invalid repository URL")(&e))?
        .with_refspecs(SPECS, Direction::Fetch)
        .map_err(|e| err("invalid refspec")(&e))?;
    let conn = remote.connect(Direction::Fetch).map_err(|e| err(&format!("cannot reach {url}"))(&e))?;
    let interrupt = AtomicBool::new(false);
    conn.prepare_fetch(gix::progress::Discard, Default::default())
        .map_err(|e| err(&format!("cannot fetch from {url}"))(&e))?
        .receive(gix::progress::Discard, &interrupt)
        .map_err(|e| err(&format!("cannot fetch from {url}"))(&e))?;
    let repo = gix::open(repo.path()).map_err(|e| err("cannot open the cache")(&e))?;
    let id = repo
        .rev_parse_single(prefix)
        .map_err(|_| format!("{url} has no commit {prefix}, or more than one starts with it"))?;
    let commit =
        id.object().and_then(|o| o.peel_to_commit()).map_err(|e| err(&format!("{prefix} is not a commit"))(&e))?;
    Ok(commit.id.to_string())
}

/// Write the files of `commit` into `dest`, writable, with their
/// executable bits and symbolic links, as a build needs them (chapter
/// 12.11). Submodules are not fetched.
pub fn checkout(url: &str, commit: &str, cache: &Path, dest: &Path) -> Result<(), String> {
    let repo = cache_repo(url, cache)?;
    let tree = commit_tree(&repo, commit)?;
    write_tree(&repo, tree, dest)
}

fn write_tree(repo: &gix::Repository, tree: gix::Tree<'_>, at: &Path) -> Result<(), String> {
    std::fs::create_dir_all(at).map_err(|e| err(&format!("cannot create {}", at.display()))(&e))?;
    for entry in tree.iter() {
        let entry = entry.map_err(|e| err("cannot read the tree")(&e))?;
        let path = at.join(entry.filename().to_string());
        let mode = entry.mode();
        if mode.is_commit() {
            continue;
        }
        let obj = repo.find_object(entry.oid()).map_err(|e| err("cannot read an object")(&e))?;
        let write_err = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
        if mode.is_tree() {
            write_tree(repo, obj.into_tree(), &path)?;
        } else if mode.is_link() {
            let target = String::from_utf8_lossy(&obj.data).to_string();
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, &path).map_err(write_err)?;
            #[cfg(not(unix))]
            {
                let from = path.parent().unwrap_or(at).join(&target);
                if std::fs::copy(&from, &path).is_err() {
                    std::fs::write(&path, target.as_bytes()).map_err(write_err)?;
                }
            }
        } else {
            std::fs::write(&path, &obj.data).map_err(write_err)?;
            #[cfg(unix)]
            if mode.is_executable() {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).map_err(write_err)?;
            }
        }
    }
    Ok(())
}

/// The local repository holding `dir`: its working directory, and the URL
/// of its `origin` remote, if it has one.
pub fn local_repo(dir: &Path) -> Option<(PathBuf, Option<String>)> {
    let repo = gix::discover(dir).ok()?;
    let work = repo.workdir()?.to_path_buf();
    let origin =
        repo.find_remote("origin").ok().and_then(|r| r.url(Direction::Fetch).map(|u| u.to_bstring().to_string()));
    Some((work, origin))
}

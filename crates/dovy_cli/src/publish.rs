// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Releasing and publishing (chapter 12.4, *Commands* and *The
//! registry*): `dovy release` tags a version, `dovy publish` writes its
//! entry for the registry's index, and `dovy search` finds packages. The
//! registry is a Git repository: nothing here talks to a server.

use std::path::{Path, PathBuf};
use std::process::Command;

use dovy_pkg::manifest::normalize_url;
use dovy_pkg::registry::{self, Entry, Index};
use dovy_pkg::version::Version;

use crate::project;

fn cache() -> PathBuf {
    dovy_pkg::resolve::dovy_home().join("cache")
}

/// The `[registries]` of the project around the current directory, if any.
fn declared() -> Vec<(String, String)> {
    let Ok(root) = project::find_root(Path::new(".")) else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(root.join("dovy.toml")) else { return Vec::new() };
    dovy_pkg::manifest::parse(&text, &root).map(|m| m.registries).unwrap_or_default()
}

/// A registry's index: fresh unless offline.
pub fn open_index(registry: Option<&str>, offline: bool) -> Result<Index, String> {
    let url = registry::index_url(registry, &declared(), &dovy_pkg::resolve::dovy_home())?;
    Index::open(&url, &cache(), offline, !offline)
}

/// `dovy search <words>`.
pub fn search(query: &[String], registry: Option<&str>, offline: bool) -> Result<(), String> {
    let index = open_index(registry, offline)?;
    let packages = index.packages()?;
    let hits = registry::search(&packages, &query.join(" "));
    if hits.is_empty() {
        eprintln!("No package matches `{}` in {}", query.join(" "), index.url);
        return Ok(());
    }
    let width = hits.iter().map(|e| e.name.len()).max().unwrap_or(0).max(4);
    for e in &hits {
        let mut line = format!("{:<width$}  {:<10}  {}", e.name, e.version.to_string(), e.description);
        if line.len() > 110 {
            line.truncate(line.char_indices().nth(107).map_or(line.len(), |(i, _)| i));
            line.push_str("...");
        }
        println!("{line}");
    }
    eprintln!("\nAdd one with `dovy add <name>`.");
    Ok(())
}

#[derive(clap::Args, Debug, Clone)]
pub struct PublishArgs {
    /// The registry to publish to; the default one when not given.
    #[arg(long)]
    pub registry: Option<String>,
    /// A local clone of the registry's index: the entry is written into it,
    /// ready to commit and send as a pull request.
    #[arg(long)]
    pub index: Option<PathBuf>,
    /// Deploy a Java library's jar, pom, sources and Javadoc to a Maven
    /// repository instead (chapter 15.5).
    #[arg(long)]
    pub maven: bool,
    /// With --maven: the repository, a URL or a directory; `[lib.java]
    /// repository`, else the local repository `~/.m2/repository`.
    #[arg(long, requires = "maven")]
    pub repository: Option<String>,
    /// With --maven: sign each file with gpg, as Maven Central requires.
    #[arg(long, requires = "maven")]
    pub sign: bool,
    /// With --maven: publish the release jar as built, without building it.
    #[arg(long, requires = "maven")]
    pub no_build: bool,
}

/// `[package] repository`, or the `origin` remote of the Git repository
/// holding the project; and the package's directory in the repository.
fn repository(root: &Path, declared: Option<&str>) -> Result<(String, String), String> {
    let local = dovy_pkg::git::local_repo(root);
    let dir = local.as_ref().map(|(work, _)| package_dir(root, work)).unwrap_or_default();
    let repo = match declared {
        Some(r) => r.to_string(),
        None => local.and_then(|(_, o)| o).ok_or(
            "the package's repository is unknown: set `repository = \"github.com/owner/repo\"` under [package] in dovy.toml, or add an `origin` remote",
        )?,
    };
    // As others will fetch it: an SSH address becomes its HTTPS form.
    let (url, id) = normalize_url(&repo)?;
    let shown = if url.starts_with("file://") { url } else { id };
    Ok((shown, dir))
}

/// The directory of the project at `root` in the repository at `work`.
fn package_dir(root: &Path, work: &Path) -> String {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let work = std::fs::canonicalize(work).unwrap_or_else(|_| work.to_path_buf());
    root.strip_prefix(&work).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default()
}

/// The tag of `version`, for a package at `dir` in its repository.
fn tag_of(version: &Version, dir: &str) -> String {
    if dir.is_empty() { format!("v{version}") } else { format!("{dir}/v{version}") }
}

/// `dovy publish`: the registry entry of the version in `dovy.toml`, made
/// from its tag as others will fetch it.
pub fn publish(args: &PublishArgs, offline: bool) -> Result<(), String> {
    if args.maven {
        if offline && args.repository.as_deref().is_some_and(|r| r.starts_with("http")) {
            return Err("publishing to an HTTP repository needs the network".into());
        }
        return crate::maven::publish(&crate::maven::MavenArgs {
            repository: args.repository.clone(),
            sign: args.sign,
            build: !args.no_build,
        });
    }
    if offline {
        return Err("publishing reads the package's repository and the registry; it needs the network".into());
    }
    let root = project::find_root(Path::new("."))?;
    let text = std::fs::read_to_string(root.join("dovy.toml")).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let m = dovy_pkg::manifest::parse(&text, &root)?;
    let version = m.version.clone().ok_or("dovy.toml has no [package] version to publish")?;
    let name = m.name.clone();
    if !name.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(format!(
            "`{name}` cannot be published: a registry name is the name the code imports, a lowercase identifier like `my_lib`"
        ));
    }
    let (repo, dir) = repository(&root, m.repository.as_deref())?;
    let (url, _) = normalize_url(&repo)?;
    let cache = cache();

    // The tag, as anyone will fetch it.
    let refs = dovy_pkg::git::list_refs(&url, &cache)?;
    let wanted = tag_of(&version, &dir);
    let bare = if dir.is_empty() { version.to_string() } else { wanted.clone() };
    let tag = [wanted.clone(), bare]
        .into_iter()
        .find(|t| refs.iter().any(|r| r.name == format!("refs/tags/{t}")))
        .ok_or_else(|| {
            format!(
                "{url} has no tag {wanted}: run `dovy release {version}` to make it, push it (`git push origin {wanted}`), then publish"
            )
        })?;
    let commit = dovy_pkg::git::fetch(&url, &format!("refs/tags/{tag}"), &cache)?;
    let files = dovy_pkg::git::files(&url, &commit, &dir, &cache)?;
    let tagged = files
        .iter()
        .find(|(p, _)| p == Path::new("dovy.toml"))
        .map(|(_, b)| String::from_utf8_lossy(b).to_string())
        .ok_or_else(|| {
            format!(
                "the tag {tag} of {url} has no dovy.toml{}",
                if dir.is_empty() { String::new() } else { format!(" in {dir}") }
            )
        })?;
    let tm = dovy_pkg::manifest::parse(&tagged, &root).map_err(|e| format!("the tag {tag}: {e}"))?;
    if tm.version.as_ref() != Some(&version) || tm.name != name {
        return Err(format!(
            "the tag {tag} holds {} {}, not {name} {version}; was it pushed before the version was set?",
            tm.name,
            tm.version.map_or("without a version".to_string(), |v| v.to_string())
        ));
    }
    if tm.dependencies.iter().any(|d| matches!(d.source, dovy_pkg::manifest::Source::Path(_))) {
        return Err(
            "a package with a `path` dependency cannot be published: it only builds on its author's machine".into()
        );
    }
    let entry = Entry {
        name: name.clone(),
        version: version.clone(),
        repository: repo.clone(),
        dir: dir.clone(),
        tag: tag.clone(),
        commit,
        checksum: dovy_pkg::resolve::checksum(&files),
        description: tm.description.unwrap_or_default(),
        keywords: tm.keywords,
        license: tm.license,
        yanked: false,
    };

    // What the registry has already.
    let index_url = registry::index_url(args.registry.as_deref(), &m.registries, &dovy_pkg::resolve::dovy_home())?;
    let index = Index::fetch(&index_url, &cache)?;
    let published = index.versions(&name)?;
    if let Some(first) = published.last() {
        let (_, mine) = entry.source()?;
        let (_, theirs) = first.source()?;
        if mine != theirs {
            return Err(format!(
                "the name `{name}` belongs to {} in the registry; pick another [package] name",
                first.repository
            ));
        }
    }
    if let Some(e) = published.iter().find(|e| e.version == version) {
        if e.commit == entry.commit && e.checksum == entry.checksum {
            eprintln!("{name} {version} is already published");
            return Ok(());
        }
        return Err(format!(
            "{name} {version} is already published, at commit {}; versions cannot be republished, so release a new one",
            e.commit
        ));
    }

    let path = registry::entry_path(&name, &version);
    let body = registry::write_entry(&entry);
    if let Some(local) = &args.index {
        let file = local.join(&path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        }
        std::fs::write(&file, &body).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        eprintln!("Wrote {}\nCommit it and open a pull request on {index_url}.", file.display());
        return Ok(());
    }
    println!("{path}:\n\n{body}");
    match github_new_file(&index_url, &path, &body) {
        Some(link) => {
            eprintln!(
                "Open this link to propose it to the registry (GitHub makes the fork and the pull request):\n\n{link}\n"
            );
        }
        None => eprintln!(
            "Add this file to {index_url} by pull request, or run `dovy publish --index <clone>` to write it into a clone."
        ),
    }
    Ok(())
}

/// GitHub's page that proposes a new file with its content filled in.
fn github_new_file(index: &str, path: &str, body: &str) -> Option<String> {
    let repo = index.strip_prefix("https://github.com/")?;
    let (dir, file) = path.rsplit_once('/')?;
    Some(format!(
        "https://github.com/{repo}/new/{}/{dir}?filename={}&value={}",
        registry::BRANCH,
        encode(file),
        encode(body)
    ))
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(clap::Args, Debug, Clone)]
pub struct ReleaseArgs {
    /// The new version, such as `1.5.0`.
    pub version: String,
    /// Push the commit and the tag to `origin`.
    #[arg(long)]
    pub push: bool,
    /// Release with uncommitted changes in the working tree.
    #[arg(long)]
    pub allow_dirty: bool,
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("`dovy release` runs git, which could not start: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The `.dovy` files under `src` (relative to the repository) in `tag`,
/// relative to `src`.
fn tagged_sources(work: &Path, tag: &str, src: &str) -> Result<Vec<(String, String)>, String> {
    let list = git(work, &["ls-tree", "-r", "--name-only", tag, "--", src])?;
    let mut out = Vec::new();
    for path in list.lines().filter(|p| p.ends_with(".dovy")) {
        let text = git(work, &["show", &format!("{tag}:{path}")])?;
        out.push((path[src.len() + 1..].to_string(), text));
    }
    Ok(out)
}

/// The `.dovy` files under `src`, relative to it.
fn local_sources(src: &Path) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (path, bytes) in dovy_pkg::resolve::read_tree(src).unwrap_or_default() {
        if path.extension().is_some_and(|x| x == "dovy") {
            out.push((path.to_string_lossy().replace('\\', "/"), String::from_utf8_lossy(&bytes).to_string()));
        }
    }
    Ok(out)
}

/// `dovy release <version>`: set the version in `dovy.toml`, commit it and
/// tag it, refusing a version that is not newer than the last one, or that
/// breaks the last one's public API without a new major version (a new
/// minor one before 1.0).
pub fn release(args: &ReleaseArgs) -> Result<(), String> {
    let root = project::find_root(Path::new("."))?;
    let version = Version::parse(args.version.trim_start_matches('v'))
        .ok_or_else(|| format!("`{}` is not a version like `1.5.0`", args.version))?;
    let (work, _) = dovy_pkg::git::local_repo(&root).ok_or("the project is not in a Git repository")?;
    let dir = package_dir(&root, &work);
    if !args.allow_dirty {
        let status = git(&work, &["status", "--porcelain"])?;
        if !status.is_empty() {
            return Err("the working tree has uncommitted changes; commit them first, or pass --allow-dirty".into());
        }
    }
    let newest = git(&work, &["tag", "--list"])?
        .lines()
        .filter_map(|t| Some((Version::from_tag(t, &dir)?, t.to_string())))
        .filter(|(v, _)| !v.is_pre())
        .max_by(|a, b| a.0.cmp(&b.0));
    if let Some((n, _)) = &newest
        && *n >= version
    {
        return Err(format!("{version} is not newer than the last release, {n}"));
    }
    // The public API against the last release's.
    if let Some((last, last_tag)) = &newest
        && !crate::api::may_break(last, &version)
    {
        let src = if dir.is_empty() { "src".to_string() } else { format!("{dir}/src") };
        let old = tagged_sources(&work, last_tag, &src)?;
        let new = local_sources(&root.join("src"))?;
        let broken = crate::api::breaking(&crate::api::surface(&old), &crate::api::surface(&new));
        if !broken.is_empty() {
            let next =
                if last.major == 0 { format!("0.{}.0", last.minor + 1) } else { format!("{}.0.0", last.major + 1) };
            return Err(format!(
                "{version} would break the public API of {last}, which needs version {next} or later:\n  {}",
                broken.join("\n  ")
            ));
        }
    }
    let tag = tag_of(&version, &dir);
    let manifest = root.join("dovy.toml");
    let text = std::fs::read_to_string(&manifest).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("dovy.toml is not valid TOML: {e}"))?;
    let name = doc["package"]["name"].as_str().unwrap_or("package").to_string();
    doc["package"]["version"] = toml_edit::value(version.to_string());
    let new = doc.to_string();
    if new != text {
        std::fs::write(&manifest, &new).map_err(|e| format!("cannot write dovy.toml: {e}"))?;
        let rel = manifest.strip_prefix(&work).unwrap_or(&manifest).to_string_lossy().to_string();
        git(&work, &["add", &rel])?;
        git(&work, &["commit", "-q", "-m", &format!("Release {name} {version}")])?;
    }
    git(&work, &["tag", "-a", &tag, "-m", &format!("{name} {version}")])?;
    eprintln!("Tagged {tag}");
    if args.push {
        git(&work, &["push", "origin", "HEAD", &format!("refs/tags/{tag}")])?;
        eprintln!("Pushed {tag}. Run `dovy publish` to list it in the registry.");
    } else {
        eprintln!("Push it with `git push origin HEAD {tag}`, then run `dovy publish` to list it in the registry.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_file_link_carries_the_entry() {
        let link = github_new_file("https://github.com/dovy-lang/index", "packages/ht/http/1.0.0.toml", "a = \"b\"\n")
            .unwrap();
        assert_eq!(
            link,
            "https://github.com/dovy-lang/index/new/main/packages/ht/http?filename=1.0.0.toml&value=a%20%3D%20%22b%22%0A"
        );
        assert!(github_new_file("https://gitlab.com/a/b", "p/x.toml", "").is_none());
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy toolchain` (chapter 18.5): the releases of Dovy, listed from
//! GitHub and from the dovy.cc mirror (`releases/index.json`, written by
//! tools/site/release_index.py), downloaded into
//! `~/.dovy/toolchains/<version>` and checked against their SHA-256, and the
//! one `dovy` on the PATH (`~/.dovy/bin/dovy`, where the install scripts put
//! it) switched to another version. The IntelliJ plugin and the VS Code
//! extension read and write the same folders, so a version downloaded by
//! one is there for the others.

use dovy_pkg::version::{Req, Version};
use serde_json::Value;
use std::path::{Path, PathBuf};

const REPO: &str = "nassimus26/dovy";

/// GitHub's list of releases; `DOVY_RELEASES_GITHUB` names another (tests).
fn github_api() -> String {
    std::env::var("DOVY_RELEASES_GITHUB")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}/releases?per_page=100"))
}

/// The mirror's index; `DOVY_RELEASES_MIRROR` names another.
fn mirror_index() -> String {
    std::env::var("DOVY_RELEASES_MIRROR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://dovy.cc/releases/index.json".to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Prerelease,
    Nightly,
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    /// Tried in order: GitHub first, then the mirror.
    pub urls: Vec<String>,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Release {
    pub version: Version,
    pub date: String,
    pub channel: Channel,
    pub assets: Vec<Asset>,
    pub sources: Vec<&'static str>,
    pub sums_urls: Vec<String>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

/// `v1.2.3`, `1.2.3-rc.1`; leading zeros and build metadata refused, as by
/// `dovy_pkg::version::Version`.
fn version_of_tag(tag: &str) -> Option<Version> {
    Version::parse(tag.trim().strip_prefix('v').unwrap_or(tag.trim()))
}

fn channel_of(v: &Version, prerelease: bool, tag: &str) -> Channel {
    if tag.to_ascii_lowercase().contains("nightly") || v.pre.first().is_some_and(|p| p.starts_with("nightly")) {
        Channel::Nightly
    } else if prerelease || v.is_pre() {
        Channel::Prerelease
    } else {
        Channel::Stable
    }
}

fn str_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

/// The answer of `GET /repos/OWNER/REPO/releases`; drafts and tags that
/// are not versions are left out.
pub fn parse_github(json: &str) -> Result<Vec<Release>, String> {
    let list: Value =
        serde_json::from_str(json).map_err(|e| format!("GitHub's list of releases does not parse: {e}"))?;
    let mut out = Vec::new();
    for r in list.as_array().into_iter().flatten() {
        if r.get("draft").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let Some(tag) = str_of(r, "tag_name") else { continue };
        let Some(version) = version_of_tag(tag) else { continue };
        let mut assets = Vec::new();
        let mut sums = None;
        for a in r.get("assets").and_then(Value::as_array).into_iter().flatten() {
            let (Some(name), Some(url)) = (str_of(a, "name"), str_of(a, "browser_download_url")) else { continue };
            if name == "SHA256SUMS" {
                sums = Some(url.to_string());
                continue;
            }
            let sha256 = str_of(a, "digest").and_then(|d| d.strip_prefix("sha256:")).map(str::to_string);
            assets.push(Asset {
                name: name.into(),
                size: a.get("size").and_then(Value::as_u64).unwrap_or(0),
                urls: vec![url.into()],
                sha256,
            });
        }
        let date = str_of(r, "published_at").or_else(|| str_of(r, "created_at")).unwrap_or("");
        out.push(Release {
            channel: channel_of(&version, r.get("prerelease").and_then(Value::as_bool).unwrap_or(false), tag),
            version,
            date: date.chars().take(10).collect(),
            assets,
            sources: vec!["GitHub"],
            sums_urls: vec![
                sums.unwrap_or_else(|| format!("https://github.com/{REPO}/releases/download/{tag}/SHA256SUMS")),
            ],
        });
    }
    Ok(out)
}

/// The mirror's `releases/index.json`; relative URLs are read against `index_url`.
pub fn parse_mirror(json: &str, index_url: &str) -> Result<Vec<Release>, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("the mirror's index does not parse: {e}"))?;
    let base = &index_url[..index_url.rfind('/').map_or(0, |i| i + 1)];
    let abs = |u: &str| if u.contains("://") { u.to_string() } else { format!("{base}{}", u.trim_start_matches('/')) };
    let mut out = Vec::new();
    for r in root.get("releases").and_then(Value::as_array).into_iter().flatten() {
        let Some(text) = str_of(r, "version") else { continue };
        let Some(version) = version_of_tag(text) else { continue };
        let mut assets = Vec::new();
        for a in r.get("assets").and_then(Value::as_array).into_iter().flatten() {
            let Some(name) = str_of(a, "name") else { continue };
            let mut urls: Vec<String> = str_of(a, "url").map(abs).into_iter().collect();
            urls.extend(
                a.get("mirrors").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(abs),
            );
            if urls.is_empty() {
                continue;
            }
            assets.push(Asset {
                name: name.into(),
                size: a.get("size").and_then(Value::as_u64).unwrap_or(0),
                urls,
                sha256: str_of(a, "sha256").map(str::to_string),
            });
        }
        let channel = match str_of(r, "channel") {
            Some("nightly") => Channel::Nightly,
            Some("prerelease") => Channel::Prerelease,
            Some("stable") => Channel::Stable,
            _ => channel_of(&version, r.get("prerelease").and_then(Value::as_bool).unwrap_or(false), text),
        };
        out.push(Release {
            version,
            date: str_of(r, "date").unwrap_or("").chars().take(10).collect(),
            channel,
            assets,
            sources: vec!["dovy.cc"],
            sums_urls: str_of(r, "sums").map(abs).into_iter().collect(),
        });
    }
    Ok(out)
}

/// One list, newest first, one entry per version, the sources' URLs merged.
pub fn merge(lists: Vec<Vec<Release>>) -> Vec<Release> {
    let mut out: Vec<Release> = Vec::new();
    for r in lists.into_iter().flatten() {
        let Some(had) = out.iter_mut().find(|h| h.version == r.version) else {
            out.push(r);
            continue;
        };
        for b in r.assets {
            match had.assets.iter_mut().find(|a| a.name == b.name) {
                None => had.assets.push(b),
                Some(a) => {
                    for u in b.urls {
                        if !a.urls.contains(&u) {
                            a.urls.push(u);
                        }
                    }
                    if a.sha256.is_none() {
                        a.sha256 = b.sha256;
                    }
                    if a.size == 0 {
                        a.size = b.size;
                    }
                }
            }
        }
        if had.date.is_empty() {
            had.date = r.date;
        }
        for s in r.sources {
            if !had.sources.contains(&s) {
                had.sources.push(s);
            }
        }
        for u in r.sums_urls {
            if !had.sums_urls.contains(&u) {
                had.sums_urls.push(u);
            }
        }
    }
    out.sort_by(|a, b| b.version.cmp(&a.version));
    out
}

/// The checksum `SHA256SUMS` gives `asset`.
pub fn sha256_in(sums: &str, asset: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let (sum, name) = (parts.next()?, parts.next()?);
        (parts.next().is_none() && name.trim_start_matches('*') == asset).then(|| sum.to_ascii_lowercase())
    })
}

/// The release archive for this machine, as the install scripts name it.
pub fn asset_for(os: &str, arch: &str) -> Option<String> {
    let arch = match arch {
        "x86_64" | "x64" | "amd64" => "x64",
        "aarch64" | "arm64" => "arm64",
        _ => return None,
    };
    match os {
        "macos" => Some(format!("dovy-macos-{arch}.tar.gz")),
        "linux" => Some(format!("dovy-linux-{arch}.tar.gz")),
        "windows" => Some(format!("dovy-windows-{arch}.zip")),
        _ => None,
    }
}

/// The archive of MLIR's tools for this machine (chapter 21.8), which
/// releases have for Linux, macOS and Windows on x64
/// (tools/packaging/build-mlir.sh).
pub fn mlir_asset_for(os: &str, arch: &str) -> Option<String> {
    asset_for(os, arch).filter(|a| a != "dovy-windows-arm64.zip").map(|a| a.replacen("dovy-", "dovy-mlir-", 1))
}

/// The files of MLIR's tools.
pub const MLIR_OPT: &str = if cfg!(windows) { "mlir-opt.exe" } else { "mlir-opt" };
pub const MLIR_TRANSLATE: &str = if cfg!(windows) { "mlir-translate.exe" } else { "mlir-translate" };

/// Where the MLIR tools of this version are, once downloaded.
pub fn mlir_dir() -> PathBuf {
    home().join(format!("mlir-{}", env!("CARGO_PKG_VERSION")))
}

fn this_asset() -> Result<String, String> {
    asset_for(std::env::consts::OS, std::env::consts::ARCH)
        .ok_or_else(|| format!("no prebuilt dovy for {} on {}", std::env::consts::OS, std::env::consts::ARCH))
}

fn exe() -> &'static str {
    if cfg!(windows) { "dovy.exe" } else { "dovy" }
}

/// `~/.dovy/toolchains` (`$DOVY_HOME/toolchains`).
pub fn home() -> PathBuf {
    crate::toolchain::home()
}

/// The downloaded toolchains, newest first. The other folders of the store
/// (`llvm`, the targets' sysroots) are not versions and are left out.
pub fn downloaded(home: &Path) -> Vec<(Version, PathBuf)> {
    let mut out: Vec<(Version, PathBuf)> = std::fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let v = version_of_tag(&e.file_name().to_string_lossy())?;
            let bin = e.path().join(exe());
            bin.is_file().then_some((v, bin))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

/// GitHub and the mirror; one failing does not hide the other.
pub fn fetch(github: &str, mirror: &str) -> (Vec<Release>, Vec<String>) {
    let mut errors = Vec::new();
    let read = |url: &str| {
        dovy_pkg::archive::download(url).and_then(|b| String::from_utf8(b).map_err(|e| format!("{url}: {e}")))
    };
    let gh = read(github).and_then(|t| parse_github(&t)).unwrap_or_else(|e| {
        errors.push(format!("GitHub: {e}"));
        Vec::new()
    });
    let mi = read(mirror).and_then(|t| parse_mirror(&t, mirror)).unwrap_or_else(|e| {
        errors.push(format!("dovy.cc mirror: {e}"));
        Vec::new()
    });
    (merge(vec![gh, mi]), errors)
}

/// Downloads `release`'s archive `asset_name` into `home/<version>` and
/// returns the binary.
pub fn install(release: &Release, asset_name: &str, home: &Path) -> Result<PathBuf, String> {
    download_into(release, asset_name, home, &release.version.to_string(), exe())
}

/// Downloads `release`'s archive of MLIR's tools into
/// `home/mlir-<version>` and returns their directory.
pub fn install_mlir(release: &Release, asset_name: &str, home: &Path) -> Result<PathBuf, String> {
    let opt =
        download_into(release, asset_name, home, &format!("mlir-{}", release.version), &format!("bin/{MLIR_OPT}"))?;
    Ok(opt.with_file_name(""))
}

/// Downloads `release`'s archive `asset_name` (each URL in turn), checks
/// its SHA-256, unpacks it into `home/<folder>` and returns the path of
/// `file` there, which it must have.
fn download_into(
    release: &Release,
    asset_name: &str,
    home: &Path,
    folder: &str,
    file: &str,
) -> Result<PathBuf, String> {
    let version = release.version.to_string();
    let asset = release.asset(asset_name).ok_or_else(|| format!("dovy {version} has no {asset_name}"))?;
    let expected = match &asset.sha256 {
        Some(s) => s.to_ascii_lowercase(),
        None => release
            .sums_urls
            .iter()
            .find_map(|u| {
                dovy_pkg::archive::download(u).ok().and_then(|b| sha256_in(&String::from_utf8_lossy(&b), asset_name))
            })
            .ok_or_else(|| {
                format!(
                    "no checksum for {asset_name} of dovy {version}: SHA256SUMS could not be read or does not list it"
                )
            })?,
    };
    let mut errors = Vec::new();
    let mut bytes = None;
    for url in &asset.urls {
        eprintln!("Downloading {url}");
        match dovy_pkg::archive::download(url) {
            Ok(b) => {
                bytes = Some(b);
                break;
            }
            Err(e) => errors.push(e),
        }
    }
    let bytes = bytes.ok_or_else(|| format!("could not download {asset_name}: {}", errors.join("; ")))?;
    let actual = dovy_pkg::hex_digest(&bytes);
    if actual != expected {
        return Err(format!("checksum mismatch for {asset_name} of dovy {version}: expected {expected}, got {actual}"));
    }
    std::fs::create_dir_all(home).map_err(|e| format!("cannot create {}: {e}", home.display()))?;
    let staging = home.join(format!(".{folder}.partial"));
    let _ = std::fs::remove_dir_all(&staging);
    let unpacked = if asset_name.ends_with(".zip") {
        unzip(&bytes, asset_name, &staging)
    } else {
        dovy_pkg::archive::unpack(asset_name, &bytes, &staging)
    };
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    if !staging.join(file).is_file() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("the archive of dovy {version} does not contain {file}"));
    }
    let dest = home.join(folder);
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&staging, &dest).map_err(|e| format!("cannot move dovy {version} in place: {e}"))?;
    Ok(dest.join(file))
}

/// A zip (the Windows archives) through the system's `tar`, which reads
/// zips on Windows 10 and later; its single top folder is left out.
fn unzip(bytes: &[u8], name: &str, dest: &Path) -> Result<(), String> {
    let tmp = dest.with_extension("zipped");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    let archive = tmp.join(name);
    std::fs::write(&archive, bytes).map_err(|e| format!("cannot write {}: {e}", archive.display()))?;
    let out = tmp.join("out");
    std::fs::create_dir_all(&out).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    let status = std::process::Command::new("tar").arg("-xf").arg(&archive).arg("-C").arg(&out).status();
    if !matches!(status, Ok(s) if s.success()) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("cannot unpack {name} with tar"));
    }
    let entries: Vec<_> = std::fs::read_dir(&out).into_iter().flatten().flatten().collect();
    let source = match entries.as_slice() {
        [one] if one.path().is_dir() => one.path(),
        _ => out.clone(),
    };
    let moved = std::fs::rename(&source, dest).map_err(|e| format!("cannot move {}: {e}", source.display()));
    let _ = std::fs::remove_dir_all(&tmp);
    moved
}

/// Makes `binary` the `dovy` of `bin_dir` (`~/.dovy/bin`, where the install
/// scripts put it): a link on Unix, a copy on Windows, where the old one is
/// set aside first since a running program cannot be replaced.
pub fn link_into(binary: &Path, bin_dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(bin_dir).map_err(|e| format!("cannot create {}: {e}", bin_dir.display()))?;
    let target = bin_dir.join(exe());
    #[cfg(unix)]
    {
        let tmp = bin_dir.join(format!(".dovy.{}", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        std::os::unix::fs::symlink(binary, &tmp).map_err(|e| format!("cannot link {}: {e}", target.display()))?;
        std::fs::rename(&tmp, &target).map_err(|e| format!("cannot replace {}: {e}", target.display()))?;
    }
    #[cfg(not(unix))]
    {
        let old = bin_dir.join("dovy.exe.old");
        let _ = std::fs::remove_file(&old);
        if target.exists() {
            std::fs::rename(&target, &old).map_err(|e| format!("cannot set aside {}: {e}", target.display()))?;
        }
        std::fs::copy(binary, &target).map_err(|e| format!("cannot copy to {}: {e}", target.display()))?;
    }
    Ok(target)
}

/// `[package] dovy` of the project around the current directory.
fn project_req() -> Option<Req> {
    let dir = std::env::current_dir().ok()?;
    let root = dir.ancestors().find(|d| d.join("dovy.toml").is_file())?;
    let text = std::fs::read_to_string(root.join("dovy.toml")).ok()?;
    dovy_pkg::manifest::parse(&text, root).ok()?.dovy
}

fn size_label(bytes: u64) -> String {
    match bytes {
        0 => String::new(),
        b if b < 1 << 20 => format!("{} KB", b / 1024),
        b => format!("{:.1} MB", b as f64 / (1 << 20) as f64),
    }
}

/// The table `dovy toolchain list` prints.
pub fn table(
    releases: &[Release],
    installed: &[(Version, PathBuf)],
    req: Option<&Req>,
    asset: Option<&str>,
    all: bool,
    current: Option<&Version>,
) -> String {
    let mut lines: Vec<(Version, Vec<String>)> = Vec::new();
    for r in releases {
        let have = installed.iter().find(|(v, _)| *v == r.version);
        if !all && r.channel != Channel::Stable && have.is_none() {
            continue;
        }
        let a = asset.and_then(|n| r.asset(n));
        let status = match (have, a, &r.channel) {
            (Some(_), _, _) => "downloaded",
            (None, None, _) => "no build for this machine",
            (None, _, Channel::Nightly) => "nightly",
            (None, _, Channel::Prerelease) => "pre-release",
            _ => "",
        };
        lines.push((
            r.version.clone(),
            vec![
                r.version.to_string(),
                r.date.clone(),
                size_label(a.map_or(0, |a| a.size)),
                r.sources.join(" + "),
                status.into(),
            ],
        ));
    }
    for (v, _) in installed {
        if !lines.iter().any(|(l, _)| l == v) {
            lines.push((
                v.clone(),
                vec![v.to_string(), String::new(), String::new(), "this machine".into(), "downloaded".into()],
            ));
        }
    }
    lines.sort_by(|a, b| b.0.cmp(&a.0));
    let mut rows =
        vec![vec!["".to_string(), "VERSION".into(), "DATE".into(), "SIZE".into(), "SOURCE".into(), "STATUS".into()]];
    if let Some(req) = req {
        rows[0].push(format!("DOVY.TOML ({req})"));
    }
    for (v, mut cells) in lines {
        cells.insert(0, if Some(&v) == current { "*".into() } else { String::new() });
        if let Some(req) = req {
            cells.push(if req.matches(&v) { "fits".into() } else { String::new() });
        }
        rows.push(cells);
    }
    let widths: Vec<usize> =
        (0..rows[0].len()).map(|i| rows.iter().map(|r| r.get(i).map_or(0, |c| c.len())).max().unwrap_or(0)).collect();
    let mut out = String::new();
    for r in rows {
        let line: Vec<String> = r.iter().enumerate().map(|(i, c)| format!("{c:<w$}", w = widths[i])).collect();
        out.push_str(line.join("  ").trim_end());
        out.push('\n');
    }
    out
}

/// The version `dovy toolchain install` and `use` name: `latest`, a
/// version, or a requirement (`0.3`); none means the newest stable release
/// that fits dovy.toml.
fn choose<'a>(releases: &'a [Release], wanted: Option<&str>, req: Option<&Req>) -> Result<&'a Release, String> {
    let stable = |r: &&Release| r.channel == Channel::Stable;
    match wanted.map(str::trim) {
        None | Some("") => {
            releases.iter().filter(stable).find(|r| req.is_none_or(|q| q.matches(&r.version))).ok_or_else(
                || match req {
                    Some(q) => format!("no release of dovy fits dovy {q} (dovy.toml)"),
                    None => "no release of dovy is listed".to_string(),
                },
            )
        }
        Some("latest") => releases.iter().find(stable).ok_or_else(|| "no release of dovy is listed".to_string()),
        Some(w) => {
            if let Some(v) = version_of_tag(w) {
                return releases.iter().find(|r| r.version == v).ok_or_else(|| format!("dovy {v} is not a release"));
            }
            let q = Req::parse(w).map_err(|e| format!("`{w}` is neither a version nor a requirement: {e}"))?;
            releases
                .iter()
                .filter(stable)
                .find(|r| q.matches(&r.version))
                .ok_or_else(|| format!("no release of dovy fits {q}"))
        }
    }
}

#[derive(clap::Subcommand, Debug)]
pub enum Action {
    /// List the releases of Dovy (GitHub and the dovy.cc mirror) and the
    /// downloaded ones; `*` marks this dovy.
    List {
        /// Show pre-releases and nightly builds too.
        #[arg(long)]
        all: bool,
        /// Only the downloaded toolchains, without asking the network
        /// (also with the global `--offline`).
        #[arg(long)]
        local: bool,
    },
    /// Download a release into ~/.dovy/toolchains/<version>, checked
    /// against its SHA-256: a version, `latest`, or a requirement such as
    /// `0.3`; none means the newest that fits dovy.toml.
    Install { version: Option<String> },
    /// Make a version the `dovy` in ~/.dovy/bin (where the install scripts
    /// put it), downloading it first when needed.
    Use { version: Option<String> },
    /// Download MLIR's tools for this version of dovy, checked against
    /// their SHA-256: builds then compile `@Fused` functions through them
    /// (chapter 27.6).
    Mlir,
    /// Delete a downloaded toolchain.
    Remove { version: String },
    /// Print the path of a downloaded toolchain's binary.
    Which { version: String },
}

pub fn run(action: &Action, offline: bool) -> Result<(), String> {
    let home = home();
    let current = Version::parse(env!("CARGO_PKG_VERSION"));
    let req = project_req();
    let asset = this_asset().ok();
    let fetch_listed = || {
        let (releases, errors) = fetch(&github_api(), &mirror_index());
        // The mirror only matters when GitHub could not be read.
        if releases.is_empty() || errors.iter().any(|e| e.starts_with("GitHub")) {
            for e in &errors {
                eprintln!("warning: {e}");
            }
        }
        releases
    };
    let installed_or_fetch = |wanted: Option<&str>| -> Result<PathBuf, String> {
        // A version downloaded already needs no network.
        if let Some(v) = wanted.and_then(version_of_tag)
            && let Some((_, bin)) = downloaded(&home).into_iter().find(|(d, _)| *d == v)
        {
            return Ok(bin);
        }
        if offline {
            return Err(format!("--offline: dovy {} is not downloaded", wanted.unwrap_or("(newest)")));
        }
        let releases = fetch_listed();
        let release = choose(&releases, wanted, req.as_ref())?;
        if let Some((_, bin)) = downloaded(&home).into_iter().find(|(d, _)| *d == release.version) {
            return Ok(bin);
        }
        let bin = install(release, &this_asset()?, &home)?;
        eprintln!("Installed dovy {} in {}", release.version, bin.display());
        Ok(bin)
    };
    match action {
        Action::List { all, local } => {
            let offline = *local || offline;
            let releases = if offline { Vec::new() } else { fetch_listed() };
            let installed = downloaded(&home);
            if releases.is_empty() && installed.is_empty() {
                eprintln!(
                    "No toolchain downloaded in {}{}",
                    home.display(),
                    if offline { "" } else { ", and no release could be listed" }
                );
                return Ok(());
            }
            print!("{}", table(&releases, &installed, req.as_ref(), asset.as_deref(), *all, current.as_ref()));
            Ok(())
        }
        Action::Install { version } => installed_or_fetch(version.as_deref()).map(|bin| println!("{}", bin.display())),
        Action::Use { version } => {
            let bin = installed_or_fetch(version.as_deref())?;
            let link = link_into(&bin, &dovy_pkg::resolve::dovy_home().join("bin"))?;
            eprintln!("{} is now {}", link.display(), bin.display());
            if let Some(q) = &req {
                let v = bin.parent().and_then(|d| d.file_name()).and_then(|n| version_of_tag(&n.to_string_lossy()));
                if v.is_some_and(|v| !q.matches(&v)) {
                    eprintln!("warning: this project's dovy.toml asks for dovy {q}");
                }
            }
            Ok(())
        }
        Action::Mlir => {
            let dir = mlir_dir();
            if !dir.join("bin").join(MLIR_OPT).is_file() {
                let asset = mlir_asset_for(std::env::consts::OS, std::env::consts::ARCH).ok_or(
                    "releases have no MLIR tools for this machine: install LLVM with MLIR, and name its `bin` directory in DOVY_MLIR",
                )?;
                if offline {
                    return Err("--offline: MLIR's tools are not downloaded".into());
                }
                let releases = fetch_listed();
                let release = choose(&releases, Some(env!("CARGO_PKG_VERSION")), None)?;
                install_mlir(release, &asset, &home)?;
                eprintln!("Installed MLIR's tools in {}", dir.display());
            }
            println!("{}", dir.join("bin").display());
            Ok(())
        }
        Action::Remove { version } => {
            let v = version_of_tag(version).ok_or_else(|| format!("`{version}` is not a version"))?;
            let dir = home.join(v.to_string());
            if !dir.join(exe()).is_file() {
                return Err(format!("dovy {v} is not downloaded ({})", dir.display()));
            }
            std::fs::remove_dir_all(&dir).map_err(|e| format!("cannot delete {}: {e}", dir.display()))?;
            eprintln!("Deleted dovy {v}");
            Ok(())
        }
        Action::Which { version } => {
            let v = version_of_tag(version).ok_or_else(|| format!("`{version}` is not a version"))?;
            let (_, bin) = downloaded(&home)
                .into_iter()
                .find(|(d, _)| *d == v)
                .ok_or_else(|| format!("dovy {v} is not downloaded"))?;
            println!("{}", bin.display());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GITHUB: &str = include_str!("../../../../editors/test/fixtures/github-releases.json");
    const MIRROR: &str = include_str!("../../../../editors/test/fixtures/mirror-index.json");

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn the_sources_are_read_and_merged_as_the_plugins_read_them() {
        let gh = parse_github(GITHUB).unwrap();
        let names: Vec<String> = gh.iter().map(|r| r.version.to_string()).collect();
        assert_eq!(names, ["0.4.0-rc.1", "0.3.0", "0.2.0", "0.1.1", "0.1.0"]);
        assert_eq!(gh[0].channel, Channel::Prerelease);
        let linux = gh[1].asset("dovy-linux-x64.tar.gz").unwrap();
        assert_eq!(linux.sha256.as_ref().map(String::len), Some(64));
        assert!(gh[1].asset("SHA256SUMS").is_none());
        let mi = parse_mirror(MIRROR, "https://dovy.cc/releases/index.json").unwrap();
        assert_eq!(mi[1].channel, Channel::Nightly);
        assert_eq!(mi[0].sums_urls, ["https://dovy.cc/releases/v0.3.0/SHA256SUMS"]);
        let all = merge(vec![gh, mi]);
        assert_eq!(all[0].version.to_string(), "0.5.0-nightly.20261222");
        let both = all.iter().find(|r| r.version == v("0.3.0")).unwrap();
        assert_eq!(both.sources, ["GitHub", "dovy.cc"]);
        let urls = &both.asset("dovy-linux-x64.tar.gz").unwrap().urls;
        assert!(urls[0].starts_with("https://github.com/") && urls[1].starts_with("https://dovy.cc/"));
    }

    #[test]
    fn the_table_and_the_choice_follow_dovy_toml() {
        let all = merge(vec![
            parse_github(GITHUB).unwrap(),
            parse_mirror(MIRROR, "https://dovy.cc/releases/index.json").unwrap(),
        ]);
        let req = Req::parse("0.2").unwrap();
        assert_eq!(choose(&all, None, Some(&req)).unwrap().version, v("0.2.0"));
        assert_eq!(choose(&all, None, None).unwrap().version, v("0.3.0"));
        assert_eq!(choose(&all, Some("latest"), Some(&req)).unwrap().version, v("0.3.0"));
        assert_eq!(choose(&all, Some("v0.1.1"), None).unwrap().version, v("0.1.1"));
        assert_eq!(choose(&all, Some("0.4.0-rc.1"), None).unwrap().version, v("0.4.0-rc.1"));
        assert_eq!(choose(&all, Some("0.1"), None).unwrap().version, v("0.1.1"));
        assert!(choose(&all, Some("9.9.9"), None).unwrap_err().contains("not a release"));
        assert!(choose(&all, None, Some(&Req::parse("5").unwrap())).unwrap_err().contains("fits dovy 5"));

        let installed =
            vec![(v("0.2.0"), PathBuf::from("/t/0.2.0/dovy")), (v("0.0.9"), PathBuf::from("/t/0.0.9/dovy"))];
        let t = table(&all, &installed, Some(&req), Some("dovy-linux-x64.tar.gz"), false, Some(&v("0.2.0")));
        let lines: Vec<&str> = t.lines().collect();
        assert!(lines[0].contains("VERSION") && lines[0].contains("DOVY.TOML (0.2)"), "{t}");
        assert!(lines[1].contains("0.3.0") && lines[1].contains("GitHub + dovy.cc"), "{t}");
        assert!(lines[2].starts_with('*') && lines[2].contains("downloaded") && lines[2].ends_with("fits"), "{t}");
        assert!(lines.last().unwrap().contains("0.0.9") && lines.last().unwrap().contains("this machine"), "{t}");
        assert!(!t.contains("rc.1"), "{t}");
        assert!(table(&all, &[], None, None, true, None).contains("0.5.0-nightly.20261222"));
    }

    #[test]
    fn a_release_installs_from_the_mirror_when_github_fails() {
        let dir = std::env::temp_dir().join(format!("dovy-toolchains-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // An archive as the release builds it: one top folder holding dovy.
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        // The program under the name this system gives it.
        let program = format!("dovy-linux-x64/{}", exe());
        for (name, data, mode) in [
            (program.as_str(), &b"#!/bin/sh\necho dovy 0.9.1\n"[..], 0o755),
            ("dovy-linux-x64/LICENSE", &b"MIT"[..], 0o644),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(mode);
            h.set_cksum();
            tar.append_data(&mut h, name, data).unwrap();
        }
        let bytes = tar.into_inner().unwrap().finish().unwrap();
        let archive = dir.join("dovy-linux-x64.tar.gz");
        std::fs::write(&archive, &bytes).unwrap();
        let sum = dovy_pkg::hex_digest(&bytes);
        std::fs::write(dir.join("SHA256SUMS"), format!("{sum}  dovy-linux-x64.tar.gz\n")).unwrap();
        let index = r#"{"releases":[{"version":"0.9.1","channel":"stable","sums":"SHA256SUMS","assets":[{"name":"dovy-linux-x64.tar.gz","url":"dovy-linux-x64.tar.gz"}]}]}"#.to_string();
        std::fs::write(dir.join("index.json"), index).unwrap();
        // A URL has forward slashes, on Windows too.
        let url = |name: &str| format!("file://{}", dir.join(name).display().to_string().replace('\\', "/"));
        let (releases, errors) = fetch(&url("missing.json"), &url("index.json"));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("GitHub: "));
        assert_eq!(releases.len(), 1);

        let home = dir.join("toolchains");
        std::fs::create_dir_all(home.join("llvm/bin")).unwrap();
        let bin = install(&releases[0], "dovy-linux-x64.tar.gz", &home).unwrap();
        assert_eq!(bin, home.join("0.9.1").join(exe()));
        assert!(home.join("0.9.1/LICENSE").is_file());
        let listed: Vec<String> = downloaded(&home).iter().map(|(v, _)| v.to_string()).collect();
        assert_eq!(listed, ["0.9.1"], "llvm/ is not a toolchain version");

        // MLIR's tools are beside the versions, and are not one.
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut h = tar::Header::new_gnu();
        h.set_size(0);
        h.set_mode(0o755);
        h.set_cksum();
        tar.append_data(&mut h, format!("dovy-mlir-linux-x64/bin/{MLIR_OPT}"), &b""[..]).unwrap();
        let bytes = tar.into_inner().unwrap().finish().unwrap();
        std::fs::write(dir.join("dovy-mlir-linux-x64.tar.gz"), &bytes).unwrap();
        let mut with = releases[0].clone();
        with.assets.push(Asset {
            name: "dovy-mlir-linux-x64.tar.gz".into(),
            size: 0,
            urls: vec![url("dovy-mlir-linux-x64.tar.gz")],
            sha256: Some(dovy_pkg::hex_digest(&bytes)),
        });
        let tools = install_mlir(&with, "dovy-mlir-linux-x64.tar.gz", &home).unwrap();
        assert_eq!(tools, home.join("mlir-0.9.1/bin/"));
        assert!(tools.join(MLIR_OPT).is_file());
        assert_eq!(downloaded(&home).len(), 1);

        // A wrong checksum leaves nothing behind.
        let mut bad = releases[0].clone();
        bad.version = v("0.9.2");
        bad.assets[0].sha256 = Some("00".repeat(32));
        assert!(install(&bad, "dovy-linux-x64.tar.gz", &home).unwrap_err().contains("checksum mismatch"));
        assert!(!home.join("0.9.2").exists());
        assert!(install(&releases[0], "dovy-plan9-x64.tar.gz", &home).unwrap_err().contains("has no"));

        #[cfg(unix)]
        {
            let link = link_into(&bin, &dir.join("bin")).unwrap();
            assert_eq!(std::fs::read_link(&link).unwrap(), bin);
            // Switching again replaces the link.
            let other = home.join("0.9.0");
            std::fs::create_dir_all(&other).unwrap();
            std::fs::write(other.join("dovy"), "").unwrap();
            link_into(&other.join("dovy"), &dir.join("bin")).unwrap();
            assert_eq!(std::fs::read_link(&link).unwrap(), other.join("dovy"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn checksums_and_archive_names() {
        assert_eq!(
            sha256_in(&format!("{}  *dovy-windows-x64.zip\n", "AB".repeat(32)), "dovy-windows-x64.zip"),
            Some("ab".repeat(32))
        );
        assert_eq!(sha256_in("x  y\n", "z"), None);
        assert_eq!(asset_for("macos", "aarch64").as_deref(), Some("dovy-macos-arm64.tar.gz"));
        assert_eq!(asset_for("windows", "x86_64").as_deref(), Some("dovy-windows-x64.zip"));
        assert_eq!(asset_for("linux", "riscv64"), None);
        assert_eq!(mlir_asset_for("linux", "aarch64").as_deref(), Some("dovy-mlir-linux-arm64.tar.gz"));
        assert_eq!(mlir_asset_for("macos", "aarch64").as_deref(), Some("dovy-mlir-macos-arm64.tar.gz"));
        assert_eq!(mlir_asset_for("windows", "x86_64").as_deref(), Some("dovy-mlir-windows-x64.zip"));
        assert_eq!(mlir_asset_for("windows", "aarch64"), None);
    }
}

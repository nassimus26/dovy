// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Source archives (chapter 12.11): downloaded over HTTPS, checked
//! against their SHA-256 and unpacked, `.tar.gz`, `.tgz` and `.tar`.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// The bytes at `url`, kept in `cache` by URL and reused, with their
/// SHA-256 as `sha256:<hex>`.
pub fn fetch(url: &str, cache: &Path, offline: bool) -> Result<(Vec<u8>, String), String> {
    if !url.starts_with("https://") && !url.starts_with("file://") {
        return Err(format!("`{url}` is not fetched: archives come over `https://`"));
    }
    let dir = cache.join("archives");
    let path = dir.join(&crate::hex_digest(url.as_bytes())[..32]);
    let bytes = if let Ok(b) = std::fs::read(&path) {
        b
    } else if offline {
        return Err(format!("{url} is not in the cache and --offline forbids downloading it"));
    } else if let Some(local) = url.strip_prefix("file://") {
        std::fs::read(local).map_err(|e| format!("cannot read {local}: {e}"))?
    } else {
        let response = reqwest::blocking::get(url).map_err(|e| format!("cannot download {url}: {e}"))?;
        if !response.status().is_success() {
            return Err(format!("cannot download {url}: the server answered {}", response.status()));
        }
        let mut b = Vec::new();
        response.take(4 << 30).read_to_end(&mut b).map_err(|e| format!("cannot download {url}: {e}"))?;
        b
    };
    let sum = format!("sha256:{}", crate::hex_digest(&bytes));
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot write the cache: {e}"))?;
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, &bytes)
        .and_then(|_| std::fs::rename(&tmp, &path))
        .map_err(|e| format!("cannot write the cache: {e}"))?;
    Ok((bytes, sum))
}

/// The bytes at `url` (`https://`, `http://` or `file://`), not cached:
/// release lists and toolchain archives (`dovy toolchain`). GitHub's API
/// refuses requests without a User-Agent, so one is sent.
pub fn download(url: &str) -> Result<Vec<u8>, String> {
    if let Some(local) = url.strip_prefix("file://") {
        return std::fs::read(local).map_err(|e| format!("cannot read {local}: {e}"));
    }
    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("dovy/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("cannot download {url}: {e}"))?;
    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json, application/json, */*")
        .send()
        .map_err(|e| format!("cannot download {url}: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("cannot download {url}: the server answered {}", response.status()));
    }
    let mut b = Vec::new();
    response.take(4 << 30).read_to_end(&mut b).map_err(|e| format!("cannot download {url}: {e}"))?;
    Ok(b)
}

/// Drop the cached bytes of `url`, as when they do not have the checksum
/// required, so the next fetch downloads them again.
pub fn forget(url: &str, cache: &Path) {
    let _ = std::fs::remove_file(cache.join("archives").join(&crate::hex_digest(url.as_bytes())[..32]));
}

/// Path, contents, mode, kind and link target.
type Entry = (PathBuf, Vec<u8>, u32, tar::EntryType, Option<PathBuf>);

/// Unpack a tar archive, compressed as `url` says, or a zip into `dest`. A
/// single directory at the top, as most releases have, is left out.
pub fn unpack(url: &str, bytes: &[u8], dest: &Path) -> Result<(), String> {
    let name = url.rsplit('/').next().unwrap_or(url).split('?').next().unwrap_or("");
    let mut entries = if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        tar_entries(name, &mut flate2::read::GzDecoder::new(bytes))?
    } else if name.ends_with(".tar.xz") || name.ends_with(".txz") {
        tar_entries(name, &mut lzma_rust2::XzReader::new(bytes, true))?
    } else if name.ends_with(".tar") {
        tar_entries(name, &mut &*bytes)?
    } else if name.ends_with(".zip") {
        zip_entries(bytes).map_err(|e| format!("cannot read {name}: {e}"))?
    } else {
        return Err(format!(
            "`{name}` is not an archive `dovy` unpacks: `.tar.gz`, `.tgz`, `.tar.xz`, `.txz`, `.tar` or `.zip`"
        ));
    };
    if let Some(e) = entries.iter().find(|e| {
        e.0.components().any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    }) {
        return Err(format!("{name} holds a path outside its directory: {}", e.0.display()));
    }
    // macOS's tar adds AppleDouble files (`._name`, holding extended
    // attributes) and zip-made archives a `__MACOSX` folder: neither is
    // part of the source.
    entries.retain(|e| {
        !e.0.file_name().is_some_and(|f| f.to_string_lossy().starts_with("._"))
            && !e.0.components().next().is_some_and(|c| c.as_os_str() == "__MACOSX")
    });
    let tops: std::collections::BTreeSet<_> = entries
        .iter()
        .filter(|e| !matches!(e.3, tar::EntryType::XGlobalHeader | tar::EntryType::XHeader))
        .filter_map(|e| e.0.components().next().map(|c| c.as_os_str().to_owned()))
        .collect();
    let strip = tops.len() == 1 && entries.iter().any(|e| e.0.components().count() > 1);
    for (path, data, mode, kind, link) in entries {
        let rel: PathBuf = if strip { path.components().skip(1).collect() } else { path };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out = dest.join(&rel);
        let err = |e: std::io::Error| format!("cannot write {}: {e}", out.display());
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(err)?;
        }
        if kind.is_dir() {
            std::fs::create_dir_all(&out).map_err(err)?;
        } else if kind.is_file() {
            std::fs::write(&out, &data).map_err(err)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&out, std::fs::Permissions::from_mode((mode & 0o777) | 0o600)).map_err(err)?;
            }
            let _ = mode;
        } else if kind.is_symlink() {
            #[cfg(unix)]
            if let Some(l) = link {
                std::os::unix::fs::symlink(l, &out).map_err(err)?;
            }
            #[cfg(not(unix))]
            let _ = link;
        }
    }
    Ok(())
}

fn tar_entries(name: &str, reader: &mut dyn Read) -> Result<Vec<Entry>, String> {
    let ctx = |e: std::io::Error| format!("cannot read {name}: {e}");
    let mut entries = Vec::new();
    let mut archive = tar::Archive::new(reader);
    for entry in archive.entries().map_err(ctx)? {
        let mut entry = entry.map_err(ctx)?;
        let path = entry.path().map_err(ctx)?.into_owned();
        let kind = entry.header().entry_type();
        let mode = entry.header().mode().unwrap_or(0o644);
        let link = entry.link_name().ok().flatten().map(|l| l.into_owned());
        let mut data = Vec::new();
        if kind.is_file() {
            entry.read_to_end(&mut data).map_err(ctx)?;
        }
        entries.push((path, data, mode, kind, link));
    }
    Ok(entries)
}

/// The files of a zip, from the directory at its end.
fn zip_entries(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let part = |at: usize, n: usize| bytes.get(at..at.saturating_add(n)).ok_or("it is cut short".to_string());
    let half = |at: usize| part(at, 2).map(|b| u16::from_le_bytes(b.try_into().unwrap()) as usize);
    let word = |at: usize| part(at, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let end = (0..=bytes.len().saturating_sub(22))
        .rev()
        .take(1 << 16)
        .find(|&i| bytes[i..].starts_with(b"PK\x05\x06"))
        .ok_or("it is not a zip")?;
    let mut entries = Vec::new();
    let mut at = word(end + 16)?;
    for _ in 0..half(end + 10)? {
        if word(at)? != 0x0201_4b50 {
            return Err("its directory is damaged".into());
        }
        let (method, crc, packed, size) = (half(at + 10)?, word(at + 16)?, word(at + 20)?, word(at + 24)?);
        let (name, extra, comment) = (half(at + 28)?, half(at + 30)?, half(at + 32)?);
        let (mode, local) = (word(at + 38)? >> 16, word(at + 42)?);
        let path = String::from_utf8_lossy(part(at + 46, name)?).replace('\\', "/");
        at += 46 + name + extra + comment;
        if path.ends_with('/') {
            entries.push((path.into(), Vec::new(), 0o755, tar::EntryType::Directory, None));
            continue;
        }
        let from = local + 30 + half(local + 26)? + half(local + 28)?;
        let raw = part(from, packed)?;
        let mut data = Vec::new();
        match method {
            0 => data.extend_from_slice(raw),
            8 => {
                flate2::read::DeflateDecoder::new(raw)
                    .take(size as u64 + 1)
                    .read_to_end(&mut data)
                    .map_err(|e| format!("{path}: {e}"))?;
            }
            m => return Err(format!("{path} is compressed in a way not known here ({m})")),
        }
        let mut sum = flate2::Crc::new();
        sum.update(&data);
        if data.len() != size || sum.sum() as usize != crc {
            return Err(format!("{path} is damaged"));
        }
        let mode = if mode & 0o777 == 0 { 0o644 } else { mode as u32 };
        entries.push((path.into(), data, mode, tar::EntryType::Regular, None));
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_unpack_without_their_top_directory() {
        let mut b = tar::Builder::new(Vec::new());
        // `._lib-1.0` is what macOS's tar adds for the folder's attributes.
        for (p, text) in [("._lib-1.0", "attrs"), ("lib-1.0/CMakeLists.txt", "x"), ("lib-1.0/src/a.c", "int a;")] {
            let mut h = tar::Header::new_gnu();
            h.set_size(text.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, p, text.as_bytes()).unwrap();
        }
        let raw = b.into_inner().unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &raw).unwrap();
        let bytes = gz.finish().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        unpack("https://example.com/lib-1.0.tar.gz", &bytes, tmp.path()).unwrap();
        assert_eq!(std::fs::read_to_string(tmp.path().join("src/a.c")).unwrap(), "int a;");
        assert!(unpack("https://example.com/lib.7z", &bytes, tmp.path()).unwrap_err().contains("`.tar.gz`"));
        assert_eq!(
            unpack("https://example.com/lib.zip", &bytes, tmp.path()).unwrap_err(),
            "cannot read lib.zip: it is not a zip"
        );
    }
}

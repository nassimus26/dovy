// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy publish --maven` (chapter 15.5): the release jar of a Java
//! library, its pom, a jar of its Java sources and one of their Javadoc,
//! each with its `.md5` and `.sha1` (and `.asc` when signed), deployed in
//! Maven's layout, `<group as a path>/<artifact>/<version>/`, to a
//! directory (the local repository, `~/.m2/repository`, by default) or to
//! an HTTP repository with PUT, and the artifact's `maven-metadata.xml`
//! listing its versions. For Maven Central, which takes no PUT, the signed
//! files go in one zip (`--bundle` writes it, `--repository central` sends
//! it to be looked at and released on central.sonatype.com). `compiler/src/driver/maven.dovy` does the same.

use std::path::{Path, PathBuf};
use std::process::Command;

/// What `--maven` publishes, and where.
pub struct MavenArgs {
    pub repository: Option<String>,
    pub sign: bool,
    pub build: bool,
    /// Write Maven Central's zip and send nothing.
    pub bundle: bool,
}

/// `--repository central`: Maven Central.
pub const CENTRAL: &str = "central";

/// What the pom says of a library beyond its coordinates.
#[derive(Debug, Clone, Default)]
pub struct About {
    pub description: Option<String>,
    /// `<url>`, `<licenses>`, `<developers>` and `<scm>`, those known.
    pub elements: String,
}

/// The [`About`] of a project: `[package] description`, `repository` and
/// `license`, and `[lib.java] developers`.
pub fn about(m: &dovy_pkg::manifest::Manifest) -> About {
    let mut out = String::new();
    let at = m
        .repository
        .as_deref()
        .and_then(|r| dovy_pkg::manifest::normalize_url(r).ok())
        .filter(|(url, _)| !url.starts_with("file://"))
        .map(|(_, id)| escaped(&id));
    if let Some(at) = &at {
        out.push_str(&format!("  <url>https://{at}</url>\n"));
    }
    if let Some(l) = &m.license {
        out.push_str("  <licenses>\n");
        // `MIT OR Apache-2.0` is a choice: each is one of the pom's licenses.
        for one in l.split(" OR ").map(str::trim) {
            let name = escaped(one);
            out.push_str(&format!("    <license>\n      <name>{name}</name>\n"));
            if !one.contains([' ', '(', '+']) {
                out.push_str(&format!("      <url>https://spdx.org/licenses/{name}.html</url>\n"));
            }
            out.push_str("    </license>\n");
        }
        out.push_str("  </licenses>\n");
    }
    let developers = m.lib_java.as_ref().map(|j| j.developers.as_slice()).unwrap_or_default();
    if !developers.is_empty() {
        out.push_str("  <developers>\n");
        for (name, address) in developers.iter().filter_map(|d| dovy_pkg::manifest::developer(d)) {
            out.push_str(&format!("    <developer>\n      <name>{}</name>\n", escaped(name)));
            if let Some(a) = address {
                out.push_str(&format!("      <email>{}</email>\n", escaped(a)));
            }
            out.push_str("    </developer>\n");
        }
        out.push_str("  </developers>\n");
    }
    if let Some(at) = &at {
        out.push_str(&format!(
            "  <scm>\n    <connection>scm:git:https://{at}.git</connection>\n    <url>https://{at}</url>\n  </scm>\n"
        ));
    }
    About { description: m.description.as_deref().map(escaped), elements: out }
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// What Maven Central asks of a pom and `m` does not give, as an error.
fn ready_for_central(m: &dovy_pkg::manifest::Manifest) -> Result<(), String> {
    let about = about(m);
    let mut missing = Vec::new();
    if about.description.is_none() {
        missing.push("`description` under [package]");
    }
    if !about.elements.contains("<scm>") {
        missing.push("`repository = \"github.com/owner/repo\"` under [package]");
    }
    if m.license.is_none() {
        missing.push("`license = \"MIT\"` under [package]");
    }
    if !about.elements.contains("<developers>") {
        missing.push("`developers = [\"Your Name <you@example.com>\"]` under [lib.java]");
    }
    if m.lib_java.as_ref().is_none_or(|j| j.group.is_none()) {
        missing.push("`group = \"com.example\"`, a namespace of yours, under [lib.java]");
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!("Maven Central refuses a library without these; add to dovy.toml:\n  {}", missing.join("\n  ")))
}

/// `dovy publish --maven`: what was deployed, and where, on stdout.
pub fn publish(args: &MavenArgs) -> Result<(), String> {
    let root = crate::project::find_root(Path::new("."))?;
    let text = std::fs::read_to_string(root.join("dovy.toml")).map_err(|e| format!("cannot read dovy.toml: {e}"))?;
    let m = dovy_pkg::manifest::parse(&text, &root)?;
    let config = m
        .lib_java
        .clone()
        .ok_or("`dovy publish --maven` publishes a Java library: [lib] type = \"java\" in dovy.toml (chapter 15.5)")?;
    let version = m.version.as_ref().map(|v| v.to_string()).unwrap_or_else(|| "0.1.0".into());
    if version.ends_with("-SNAPSHOT") {
        return Err(format!("{version}: snapshot versions are not deployed by dovy; publish a release version"));
    }
    let central =
        args.bundle || args.repository.as_deref().or(config.repository.as_deref()).is_some_and(|r| r == CENTRAL);
    if central {
        ready_for_central(&m)?;
    }
    let (group, artifact) = crate::java::coordinates(&m.name, &config);
    let java = root.join("target/release/java");
    let jar = java.join(format!("{artifact}-{version}.jar"));
    if args.build {
        let exe = std::env::current_exe().map_err(|e| format!("cannot find dovy itself: {e}"))?;
        let done = Command::new(exe)
            .args(["build", "--release"])
            .current_dir(&root)
            .status()
            .map_err(|e| format!("cannot build the jar: {e}"))?;
        if !done.success() {
            return Err("building the release jar failed".into());
        }
    }
    if !jar.is_file() {
        return Err(format!("{} is not built: run `dovy build --release`", jar.display()));
    }
    let files = artifacts(&java, &artifact, &version, config.release)?;
    let mut all = Vec::new();
    for f in &files {
        all.push(f.clone());
        if (args.sign || central) && f.extension().is_none_or(|x| x != "md5" && x != "sha1") {
            all.push(sign(f)?);
        }
    }
    if central {
        let zip = bundle(&java, &group, &artifact, &version, &all, config.release)?;
        if args.bundle {
            println!(
                "Wrote {}\nUpload it at https://central.sonatype.com/publishing, or let `dovy publish --maven --repository central` do it",
                zip.display()
            );
            return Ok(());
        }
        let id = send_to_central(&zip, &format!("{group}:{artifact}:{version}"))?;
        println!(
            "Sent {group}:{artifact}:{version} to Maven Central as deployment {id}\nIt is not public yet: once it is validated, release it at https://central.sonatype.com/publishing/deployments"
        );
        return Ok(());
    }
    let repo = args
        .repository
        .clone()
        .or(config.repository.clone())
        .unwrap_or_else(|| local_repository().display().to_string());
    let base = format!("{}/{artifact}", group.replace('.', "/"));
    let dest = Destination::of(&repo);
    for f in &all {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(f).map_err(|e| format!("cannot read {}: {e}", f.display()))?;
        dest.write(&format!("{base}/{version}/{name}"), &bytes, true)?;
    }
    // The versions of the artifact.
    let at = format!("{base}/maven-metadata.xml");
    let old = dest.read(&at)?.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let metadata = metadata(&group, &artifact, &version, &old);
    dest.write(&at, metadata.as_bytes(), true)?;
    println!("Published {group}:{artifact}:{version} to {repo}");
    for f in &all {
        println!("  {base}/{version}/{}", f.file_name().unwrap().to_string_lossy());
    }
    Ok(())
}

/// Maven Central's zip of `files`, in Maven's layout.
fn bundle(
    java: &Path,
    group: &str,
    artifact: &str,
    version: &str,
    files: &[PathBuf],
    release: u32,
) -> Result<PathBuf, String> {
    let dir = java.join("bundle");
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("cannot clear {}: {e}", dir.display()))?;
    }
    let top = group.split('.').next().unwrap_or(group);
    let base = format!("{}/{artifact}/{version}", group.replace('.', "/"));
    std::fs::create_dir_all(dir.join(&base)).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    for f in files {
        let to = dir.join(&base).join(f.file_name().unwrap());
        std::fs::copy(f, &to).map_err(|e| format!("cannot write {}: {e}", to.display()))?;
    }
    let zip = java.join(format!("{artifact}-{version}-bundle.zip"));
    let _ = std::fs::remove_file(&zip);
    run(
        Command::new(crate::java::tool(&crate::java::jdk_bin(release)?, "jar"))
            .args(["--create", "--no-manifest", "--file"])
            .arg(&zip)
            .arg("-C")
            .arg(&dir)
            .arg(top),
        "writing the bundle",
    )?;
    Ok(zip)
}

/// Sends the zip to Maven Central, to be released by hand once it is
/// validated (`USER_MANAGED`); the deployment's number.
fn send_to_central(zip: &Path, name: &str) -> Result<String, String> {
    let auth = match (
        std::env::var("DOVY_MAVEN_TOKEN"),
        std::env::var("DOVY_MAVEN_USERNAME"),
        std::env::var("DOVY_MAVEN_PASSWORD"),
    ) {
        (Ok(t), _, _) => format!("Bearer {t}"),
        (_, Ok(u), Ok(p)) => format!("Bearer {}", base64(format!("{u}:{p}").as_bytes())),
        _ => {
            return Err("Maven Central needs a user token: make one at https://central.sonatype.com/usertoken and set DOVY_MAVEN_USERNAME and DOVY_MAVEN_PASSWORD to its two parts".into());
        }
    };
    let bytes = std::fs::read(zip).map_err(|e| format!("cannot read {}: {e}", zip.display()))?;
    let base = std::env::var("DOVY_MAVEN_CENTRAL").unwrap_or_else(|_| "https://central.sonatype.com".into());
    let url = format!(
        "{}/api/v1/publisher/upload?name={}&publishingType=USER_MANAGED",
        base.trim_end_matches('/'),
        name.replace('+', "%2B")
    );
    let file = zip.file_name().unwrap().to_string_lossy();
    // No file holds its own checksum.
    let boundary = format!("dovy-{}", hex(&sha1_of(&bytes)));
    dovy_pkg::http::post_file(&url, "bundle", &file, &bytes, &boundary, &Some(auth)).map(|t| t.trim().to_string())
}

/// The local Maven repository: `~/.m2/repository`.
fn local_repository() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    PathBuf::from(home).join(".m2").join("repository")
}

/// The jar, the pom, and the sources and Javadoc jars made beside them.
fn artifacts(java: &Path, artifact: &str, version: &str, release: u32) -> Result<Vec<PathBuf>, String> {
    let bin = crate::java::jdk_bin(release)?;
    let jar = java.join(format!("{artifact}-{version}.jar"));
    let pom = java.join(format!("{artifact}-{version}.pom"));
    let src = java.join("src");
    let sources = java.join(format!("{artifact}-{version}-sources.jar"));
    let _ = std::fs::remove_file(&sources);
    run(
        Command::new(crate::java::tool(&bin, "jar"))
            .arg("--create")
            .arg("--file")
            .arg(&sources)
            .arg("-C")
            .arg(&src)
            .arg("."),
        "writing the sources jar",
    )?;
    let docs = java.join("javadoc");
    if docs.exists() {
        std::fs::remove_dir_all(&docs).map_err(|e| format!("cannot clear {}: {e}", docs.display()))?;
    }
    let mut files = Vec::new();
    collect_java(&src, &mut files);
    files.sort();
    run(
        Command::new(crate::java::tool(&bin, "javadoc"))
            .args(["-quiet", "-Xdoclint:none", "-encoding", "UTF-8", "--release", &release.to_string(), "-d"])
            .arg(&docs)
            .args(&files),
        "writing the Javadoc",
    )?;
    let javadoc = java.join(format!("{artifact}-{version}-javadoc.jar"));
    let _ = std::fs::remove_file(&javadoc);
    run(
        Command::new(crate::java::tool(&bin, "jar"))
            .arg("--create")
            .arg("--file")
            .arg(&javadoc)
            .arg("-C")
            .arg(&docs)
            .arg("."),
        "writing the Javadoc jar",
    )?;
    let mut out = Vec::new();
    for f in [jar, pom, sources, javadoc] {
        let bytes = std::fs::read(&f).map_err(|e| format!("cannot read {}: {e}", f.display()))?;
        let md5 = PathBuf::from(format!("{}.md5", f.display()));
        let sha1 = PathBuf::from(format!("{}.sha1", f.display()));
        std::fs::write(&md5, hex(&md5_of(&bytes))).map_err(|e| format!("cannot write {}: {e}", md5.display()))?;
        std::fs::write(&sha1, hex(&sha1_of(&bytes))).map_err(|e| format!("cannot write {}: {e}", sha1.display()))?;
        out.extend([f, md5, sha1]);
    }
    Ok(out)
}

fn collect_java(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_java(&p, out);
        } else if p.extension().is_some_and(|x| x == "java") {
            out.push(p);
        }
    }
}

fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    let done = cmd.output().map_err(|e| format!("{what}: cannot run {:?}: {e}", cmd.get_program()))?;
    if !done.status.success() {
        return Err(format!(
            "{what} failed\n{}{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        ));
    }
    Ok(())
}

/// `f.asc`, its detached ASCII signature by `gpg` (the key
/// `DOVY_MAVEN_GPG_KEY` names, else gpg's default), as Maven Central
/// requires.
fn sign(f: &Path) -> Result<PathBuf, String> {
    let asc = PathBuf::from(format!("{}.asc", f.display()));
    let mut cmd = Command::new(std::env::var_os("DOVY_GPG").unwrap_or_else(|| "gpg".into()));
    cmd.args(["--batch", "--yes", "--armor", "--detach-sign"]);
    if let Some(k) = std::env::var_os("DOVY_MAVEN_GPG_KEY") {
        cmd.arg("--local-user").arg(k);
    }
    cmd.arg("--output").arg(&asc).arg(f);
    run(&mut cmd, "signing with gpg (install GnuPG, or publish without --sign)")?;
    Ok(asc)
}

/// The `maven-metadata.xml` of the artifact: the versions of `old` and
/// `version`, the newest `latest` and `release`.
pub fn metadata(group: &str, artifact: &str, version: &str, old: &str) -> String {
    let mut versions: Vec<String> = Vec::new();
    let mut rest = old;
    while let Some(i) = rest.find("<version>") {
        let after = &rest[i + 9..];
        let Some(j) = after.find("</version>") else { break };
        let v = after[..j].trim().to_string();
        if !versions.contains(&v) {
            versions.push(v);
        }
        rest = &after[j..];
    }
    if !versions.iter().any(|v| v == version) {
        versions.push(version.to_string());
    }
    let latest = versions
        .iter()
        .filter_map(|v| dovy_pkg::version::Version::parse(v).map(|p| (p, v)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| version.to_string());
    let list: String = versions.iter().map(|v| format!("      <version>{v}</version>\n")).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<metadata>\n  <groupId>{group}</groupId>\n  <artifactId>{artifact}</artifactId>\n  <versioning>\n    <latest>{latest}</latest>\n    <release>{latest}</release>\n    <versions>\n{list}    </versions>\n    <lastUpdated>{}</lastUpdated>\n  </versioning>\n</metadata>\n",
        last_updated()
    )
}

/// `yyyyMMddHHmmss` in UTC: `SOURCE_DATE_EPOCH`, else now.
fn last_updated() -> String {
    let secs =
        std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|s| s.trim().parse::<i64>().ok()).unwrap_or_else(|| {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
        });
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}{mo:02}{d:02}{:02}{:02}{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Where the files go: a directory, or an HTTP repository.
enum Destination {
    Dir(PathBuf),
    Http(String, dovy_pkg::http::Auth),
}

impl Destination {
    fn of(repo: &str) -> Destination {
        if repo.starts_with("http://") || repo.starts_with("https://") {
            let auth = if let Ok(t) = std::env::var("DOVY_MAVEN_TOKEN") {
                Some(format!("Bearer {t}"))
            } else if let (Ok(u), Ok(p)) = (std::env::var("DOVY_MAVEN_USERNAME"), std::env::var("DOVY_MAVEN_PASSWORD"))
            {
                Some(format!("Basic {}", base64(format!("{u}:{p}").as_bytes())))
            } else {
                None
            };
            Destination::Http(repo.trim_end_matches('/').to_string(), auth)
        } else {
            Destination::Dir(PathBuf::from(repo.strip_prefix("file://").unwrap_or(repo)))
        }
    }

    fn read(&self, at: &str) -> Result<Option<Vec<u8>>, String> {
        match self {
            Destination::Dir(d) => Ok(std::fs::read(d.join(at)).ok()),
            Destination::Http(base, auth) => dovy_pkg::http::get_if_there(&format!("{base}/{at}"), auth),
        }
    }

    /// Writes `bytes` at `at`, and its checksums beside it when `sums`
    /// and `at` is not one itself.
    fn write(&self, at: &str, bytes: &[u8], sums: bool) -> Result<(), String> {
        match self {
            Destination::Dir(d) => {
                let p = d.join(at);
                std::fs::create_dir_all(p.parent().unwrap())
                    .map_err(|e| format!("cannot create {}: {e}", p.display()))?;
                std::fs::write(&p, bytes).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
            }
            Destination::Http(base, auth) => dovy_pkg::http::put(&format!("{base}/{at}"), bytes.to_vec(), auth)?,
        }
        if sums && at.ends_with("maven-metadata.xml") {
            self.write(&format!("{at}.md5"), hex(&md5_of(bytes)).as_bytes(), false)?;
            self.write(&format!("{at}.sha1"), hex(&sha1_of(bytes)).as_bytes(), false)?;
        }
        Ok(())
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn sha1_of(b: &[u8]) -> Vec<u8> {
    aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, b).as_ref().to_vec()
}

fn md5_of(b: &[u8]) -> Vec<u8> {
    let mut out = [0u8; 16];
    // SAFETY: AWS-LC's one-shot MD5 reads `b` and writes 16 bytes to `out`.
    unsafe {
        aws_lc_sys::MD5(b.as_ptr(), b.len(), out.as_mut_ptr());
    }
    out.to_vec()
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n =
            (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digests_and_metadata() {
        assert_eq!(hex(&md5_of(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hex(&sha1_of(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(base64(b"user:pa"), "dXNlcjpwYQ==");
        let m = metadata(
            "com.acme",
            "kit",
            "1.10.0",
            "<versions><version>1.2.0</version><version>1.9.0</version></versions>",
        );
        assert!(
            m.contains("<latest>1.10.0</latest>")
                && m.contains(
                    "<version>1.2.0</version>\n      <version>1.9.0</version>\n      <version>1.10.0</version>"
                ),
            "{m}"
        );
        let again = metadata("com.acme", "kit", "1.2.0", &m);
        assert!(
            again.contains("<latest>1.10.0</latest>") && again.matches("<version>1.2.0</version>").count() == 1,
            "{again}"
        );
    }
}

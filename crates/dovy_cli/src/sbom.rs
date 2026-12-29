// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The bill of materials and the provenance of a build (chapter 18.12).
//!
//! The compiler knows every input of a build, so it writes them down:
//! the compiler, the runtime and the parts of it that were linked, every
//! package with its source, commit and checksum, every C library,
//! Python package, Rust crate and Go module, the target and the build options.
//! Only what is in the output is listed: a dependency none of whose
//! functions is in the program is left out.
//!
//! The files hold no clock and no machine name unless `SOURCE_DATE_EPOCH`
//! gives a date, so the same build writes the same bytes.

use std::path::Path;

use serde_json::{Value, json};

use crate::project::Unit;

/// Where Cargo says a crate of crates.io comes from.
const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// A package of the build, as the bill of materials lists it.
#[derive(Clone, Debug)]
pub struct Package {
    /// The name in its manifest.
    pub name: String,
    pub version: Option<String>,
    /// `git+<url>` or `path+<path>`; none for the project itself.
    pub source: Option<String>,
    pub commit: Option<String>,
    pub checksum: Option<String>,
    /// `[package] license`, an SPDX expression.
    pub license: Option<String>,
}

/// The format of `--sbom`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    CycloneDx,
    Spdx,
    None,
}

impl Format {
    pub fn parse(text: &str) -> Result<Format, String> {
        match text {
            "cyclonedx" => Ok(Format::CycloneDx),
            "spdx" => Ok(Format::Spdx),
            "none" => Ok(Format::None),
            _ => Err(format!("--sbom {text}: write `cyclonedx`, `spdx` or `none`")),
        }
    }
}

/// What the build was asked to do, as the bill of materials records it.
pub struct Options<'a> {
    pub release: bool,
    pub target: &'a str,
    pub cpu: Option<&'a str>,
    pub pgo: Option<&'a str>,
}

const LICENSE: &str = "MIT OR Apache-2.0";

/// `SOURCE_DATE_EPOCH` as an RFC 3339 date, when it is set.
fn source_date() -> Option<String> {
    let secs: i64 = std::env::var("SOURCE_DATE_EPOCH").ok()?.trim().parse().ok()?;
    Some(rfc3339(secs))
}

/// Seconds since 1970 as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn rfc3339(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// A UUID made from a hash, so that the same bill gets the same serial
/// number.
fn uuid_of(hex: &str) -> String {
    let h = hex.as_bytes();
    let s = |a: usize, b: usize| std::str::from_utf8(&h[a..b]).unwrap_or("0");
    // Version 8 (custom), RFC 9562 variant.
    format!("{}-{}-8{}-a{}-{}", s(0, 8), s(8, 12), s(13, 16), s(17, 20), s(20, 32))
}

/// A package URL for a Git source on a forge `purl` knows.
fn purl(source: &str, version: Option<&str>) -> Option<String> {
    let url = source.strip_prefix("git+")?;
    let rest = url.strip_prefix("https://").unwrap_or(url);
    let (kind, path) = if let Some(p) = rest.strip_prefix("github.com/") {
        ("github", p)
    } else if let Some(p) = rest.strip_prefix("gitlab.com/") {
        ("gitlab", p)
    } else {
        let p = rest.strip_prefix("bitbucket.org/")?;
        ("bitbucket", p)
    };
    let path = path.trim_end_matches('/').trim_end_matches(".git");

    Some(match version {
        Some(v) => format!("pkg:{kind}/{path}@{v}"),
        None => format!("pkg:{kind}/{path}"),
    })
}

/// One entry of the bill, before it is written in either format.
struct Entry {
    kind: &'static str,
    name: String,
    version: Option<String>,
    source: Option<String>,
    commit: Option<String>,
    sha256: Option<String>,
    license: Option<String>,
    purl: Option<String>,
    properties: Vec<(String, String)>,
}

/// Everything the bill lists, in a fixed order.
struct Bill {
    root: Entry,
    entries: Vec<Entry>,
    properties: Vec<(String, String)>,
    /// The algorithms and protocols the program reaches (CycloneDX
    /// cryptographic assets, chapter 18.12).
    crypto: Vec<Value>,
}

fn collect(unit: &Unit, program: &dovy_mir::Program, exe: &Path, opts: &Options) -> Result<Bill, String> {
    let bytes = std::fs::read(exe).map_err(|e| format!("cannot read {}: {e}", exe.display()))?;
    let version = env!("CARGO_PKG_VERSION").to_string();
    let root_pkg = unit.packages.first();
    let root = Entry {
        kind: "application",
        name: unit.name.clone(),
        version: root_pkg.and_then(|p| p.version.clone()),
        source: None,
        commit: None,
        sha256: Some(dovy_pkg::hex_digest(&bytes)),
        license: root_pkg.and_then(|p| p.license.clone()),
        purl: None,
        properties: Vec::new(),
    };
    let mut entries = Vec::new();
    // The packages with a function the program reaches.
    let mut used = vec![false; unit.packages.len()];
    for f in dovy_mir::reach::reach(program).parent.keys() {
        let f = &program.functions[f.0 as usize];
        if let Some(&scope) = unit.file_scope.get(f.loc.file as usize)
            && let Some(u) = used.get_mut(scope)
        {
            *u = true;
        }
    }
    for (i, p) in unit.packages.iter().enumerate().skip(1) {
        if !used[i] {
            continue;
        }
        let source = p.source.clone();
        entries.push(Entry {
            kind: "library",
            name: p.name.clone(),
            version: p.version.clone(),
            purl: source.as_deref().and_then(|s| purl(s, p.version.as_deref())),
            source,
            commit: p.commit.clone(),
            sha256: p.checksum.clone(),
            license: p.license.clone(),
            properties: vec![("dovy:kind".into(), "dovy".into())],
        });
    }
    entries.push(Entry {
        kind: "library",
        name: "dovy-std".into(),
        version: Some(version.clone()),
        source: None,
        commit: None,
        sha256: None,
        license: Some(LICENSE.into()),
        purl: None,
        properties: vec![("dovy:kind".into(), "standard library".into())],
    });
    let parts = crate::size::runtime_components(exe)?;
    entries.push(Entry {
        kind: "library",
        name: "dovy-runtime".into(),
        version: Some(version.clone()),
        source: None,
        commit: None,
        sha256: None,
        license: Some(LICENSE.into()),
        purl: None,
        properties: parts.into_iter().map(|c| ("dovy:runtime-component".to_string(), c.to_string())).collect(),
    });
    // C libraries, Python packages and Rust crates, from the lock file.
    let mut lock_sum = None;
    if let Some(root_dir) = &unit.root
        && let Some(text) = crate::lockfile::read(root_dir)
    {
        lock_sum = Some(dovy_pkg::hex_digest(text.as_bytes()));
        let python = crate::python::used(unit);
        let crates = crate::rustbridge::crates(unit);
        for f in dovy_pkg::lock::parse_foreign(&text)? {
            let linked = crates.iter().find(|c| f.kind == "rust" && c.0 == f.name && Some(&c.1) == f.version.as_ref());
            let shipped = match f.kind.as_str() {
                "c" => true,
                "python" => python,
                "rust" => linked.is_some(),
                _ => false,
            };
            if !shipped {
                continue;
            }
            let purl = match (f.kind.as_str(), &f.version) {
                ("python", Some(v)) if f.commit.is_none() => Some(format!("pkg:pypi/{}@{v}", f.name)),
                ("python", None) if f.commit.is_none() => Some(format!("pkg:pypi/{}", f.name)),
                ("rust", Some(v)) if f.source == CRATES_IO => Some(format!("pkg:cargo/{}@{v}", f.name)),
                _ => None,
            };
            entries.push(Entry {
                kind: "library",
                name: f.name.clone(),
                version: f.version.clone().or_else(|| f.tag.clone()),
                source: Some(f.source.clone()),
                commit: f.commit.clone(),
                sha256: f.sha256.clone(),
                license: linked.map(|c| c.2.clone()).filter(|l| !l.is_empty()),
                purl,
                properties: vec![("dovy:kind".into(), f.kind.clone())],
            });
        }
    }
    // Go modules. Go's own checksums (`h1:`) hash a list of files, not a
    // file, and stay in the lock file.
    for (name, version, source) in crate::gobridge::modules(unit) {
        entries.push(Entry {
            kind: "library",
            purl: (source == "go").then(|| format!("pkg:golang/{name}@{version}")),
            name,
            version: Some(version),
            source: Some(source),
            commit: None,
            sha256: None,
            license: None,
            properties: vec![("dovy:kind".into(), "go".into())],
        });
    }
    // Packages of npm with a module the page loads.
    for (name, version, license) in &unit.js.packages {
        entries.push(Entry {
            kind: "library",
            name: name.clone(),
            version: Some(version.clone()),
            source: None,
            commit: None,
            sha256: None,
            license: (!license.is_empty()).then(|| license.clone()),
            purl: Some(format!("pkg:npm/{}@{version}", name.replace('@', "%40"))),
            properties: vec![("dovy:kind".into(), "npm".into())],
        });
    }
    // Packages of Maven's behind `import java`.
    for (name, version, sha256, license) in &unit.java.packages {
        entries.push(Entry {
            kind: "library",
            name: name.clone(),
            version: Some(version.clone()),
            source: None,
            commit: None,
            sha256: Some(sha256.clone()),
            license: (!license.is_empty()).then(|| license.clone()),
            purl: Some(format!("pkg:maven/{}@{version}", name.replace(':', "/"))),
            properties: vec![("dovy:kind".into(), "maven".into())],
        });
    }
    // C libraries found on the system, which the lock file does not pin.
    let linked = unit.c_libs.link.iter().filter_map(|f| f.strip_prefix("-l")).map(str::to_string);
    for lib in linked {
        if entries.iter().any(|e| e.name == lib) {
            continue;
        }
        entries.push(Entry {
            kind: "library",
            name: lib,
            version: None,
            source: Some("system".into()),
            commit: None,
            sha256: None,
            license: None,
            purl: None,
            properties: vec![("dovy:kind".into(), "c".into())],
        });
    }
    let mut properties = vec![
        ("dovy:target".to_string(), opts.target.to_string()),
        ("dovy:mode".to_string(), if opts.release { "release" } else { "dev" }.to_string()),
    ];
    if let Some(cpu) = opts.cpu {
        properties.push(("dovy:cpu".into(), cpu.into()));
    }
    if let Some(pgo) = opts.pgo {
        properties.push(("dovy:pgo".into(), if pgo == "record" { "record" } else { "profile" }.into()));
    }
    if let Some(sum) = lock_sum {
        properties.push(("dovy:lock-sha256".into(), sum));
    }
    let packages: Vec<String> = unit.files.iter().map(|f| f.package.clone()).collect();
    let crypto = crate::cbom::assets(program, &packages);
    Ok(Bill { root, entries, properties, crypto })
}

fn hashes(e: &Entry) -> Value {
    match &e.sha256 {
        Some(h) => json!([{ "alg": "SHA-256", "content": h }]),
        None => json!([]),
    }
}

fn cyclonedx_component(e: &Entry, bom_ref: &str) -> Value {
    let mut c = serde_json::Map::new();
    c.insert("type".into(), json!(e.kind));
    c.insert("bom-ref".into(), json!(bom_ref));
    c.insert("name".into(), json!(e.name));
    if let Some(v) = &e.version {
        c.insert("version".into(), json!(v));
    }
    if e.sha256.is_some() {
        c.insert("hashes".into(), hashes(e));
    }
    if let Some(l) = &e.license {
        c.insert("licenses".into(), json!([{ "expression": l }]));
    }
    if let Some(p) = &e.purl {
        c.insert("purl".into(), json!(p));
    }
    if let Some(s) = &e.source {
        let url = s.strip_prefix("git+").unwrap_or(s);
        if url.contains("://") {
            let kind = if s.starts_with("git+") { "vcs" } else { "distribution" };
            c.insert("externalReferences".into(), json!([{ "type": kind, "url": url }]));
        }
    }
    let mut props: Vec<Value> = e.properties.iter().map(|(k, v)| json!({ "name": k, "value": v })).collect();
    if let Some(commit) = &e.commit {
        props.push(json!({ "name": "dovy:commit", "value": commit }));
    }
    if let Some(s) = &e.source {
        props.push(json!({ "name": "dovy:source", "value": s }));
    }
    if !props.is_empty() {
        c.insert("properties".into(), Value::Array(props));
    }
    Value::Object(c)
}

fn cyclonedx(bill: &Bill) -> Value {
    let mut refs: Vec<String> = bill.entries.iter().enumerate().map(|(i, e)| format!("{}-{i}", e.name)).collect();
    let mut components: Vec<Value> = bill.entries.iter().zip(&refs).map(|(e, r)| cyclonedx_component(e, r)).collect();
    for c in &bill.crypto {
        if let Some(r) = c.get("bom-ref").and_then(Value::as_str) {
            refs.push(r.to_string());
        }
        components.push(c.clone());
    }
    let mut metadata = serde_json::Map::new();
    if let Some(date) = source_date() {
        metadata.insert("timestamp".into(), json!(date));
    }
    metadata.insert(
        "tools".into(),
        json!({ "components": [{ "type": "application", "name": "dovy", "version": env!("CARGO_PKG_VERSION") }] }),
    );
    metadata.insert("component".into(), cyclonedx_component(&bill.root, "root"));
    metadata.insert(
        "properties".into(),
        Value::Array(bill.properties.iter().map(|(k, v)| json!({ "name": k, "value": v })).collect()),
    );
    let mut bom = serde_json::Map::new();
    bom.insert("bomFormat".into(), json!("CycloneDX"));
    bom.insert("specVersion".into(), json!("1.6"));
    bom.insert("version".into(), json!(1));
    bom.insert("metadata".into(), Value::Object(metadata));
    bom.insert("components".into(), Value::Array(components));
    bom.insert("dependencies".into(), json!([{ "ref": "root", "dependsOn": refs }]));
    // The serial number is the hash of everything else.
    let body = serde_json::to_string(&bom).unwrap_or_default();
    let serial = format!("urn:uuid:{}", uuid_of(&dovy_pkg::hex_digest(body.as_bytes())));
    let mut out = serde_json::Map::new();
    out.insert("bomFormat".into(), json!("CycloneDX"));
    out.insert("specVersion".into(), json!("1.6"));
    out.insert("serialNumber".into(), json!(serial));
    for (k, v) in bom {
        out.entry(k).or_insert(v);
    }
    Value::Object(out)
}

fn spdx_id(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '-' }).collect()
}

fn spdx_package(e: &Entry, id: &str) -> Value {
    let mut p = serde_json::Map::new();
    p.insert("name".into(), json!(e.name));
    p.insert("SPDXID".into(), json!(id));
    if let Some(v) = &e.version {
        p.insert("versionInfo".into(), json!(v));
    }
    let download = e
        .source
        .as_deref()
        .map(|s| s.strip_prefix("git+").map(|u| format!("git+{u}")).unwrap_or_else(|| s.to_string()))
        .filter(|s| s.contains("://"))
        .unwrap_or_else(|| "NOASSERTION".into());
    p.insert("downloadLocation".into(), json!(download));
    p.insert("filesAnalyzed".into(), json!(false));
    p.insert("licenseConcluded".into(), json!("NOASSERTION"));
    p.insert("licenseDeclared".into(), json!(e.license.as_deref().unwrap_or("NOASSERTION")));
    p.insert("copyrightText".into(), json!("NOASSERTION"));
    if let Some(h) = &e.sha256 {
        p.insert("checksums".into(), json!([{ "algorithm": "SHA256", "checksumValue": h }]));
    }
    let mut refs = Vec::new();
    if let Some(purl) = &e.purl {
        refs.push(json!({ "referenceCategory": "PACKAGE-MANAGER", "referenceType": "purl", "referenceLocator": purl }));
    }
    if !refs.is_empty() {
        p.insert("externalRefs".into(), Value::Array(refs));
    }
    let mut notes: Vec<String> = e.properties.iter().map(|(k, v)| format!("{k}={v}")).collect();
    if let Some(c) = &e.commit {
        notes.push(format!("dovy:commit={c}"));
    }
    if !notes.is_empty() {
        p.insert("comment".into(), json!(notes.join("; ")));
    }
    Value::Object(p)
}

fn spdx(bill: &Bill) -> Value {
    let ids: Vec<String> =
        bill.entries.iter().enumerate().map(|(i, e)| format!("SPDXRef-Package-{}-{i}", spdx_id(&e.name))).collect();
    let mut packages = vec![spdx_package(&bill.root, "SPDXRef-Package-root")];
    packages.extend(bill.entries.iter().zip(&ids).map(|(e, id)| spdx_package(e, id)));
    let mut relationships = vec![json!({
        "spdxElementId": "SPDXRef-DOCUMENT",
        "relationshipType": "DESCRIBES",
        "relatedSpdxElement": "SPDXRef-Package-root",
    })];
    relationships.extend(ids.iter().map(|id| {
        json!({ "spdxElementId": "SPDXRef-Package-root", "relationshipType": "CONTAINS", "relatedSpdxElement": id })
    }));
    let comment = bill.properties.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
    let body = json!({ "packages": packages, "relationships": relationships, "comment": comment });
    let hash = dovy_pkg::hex_digest(body.to_string().as_bytes());
    json!({
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": bill.root.name,
        "documentNamespace": format!("https://spdx.org/spdxdocs/{}-{}", spdx_id(&bill.root.name), uuid_of(&hash)),
        // SPDX requires a date: without SOURCE_DATE_EPOCH, the start of 1970.
        "creationInfo": {
            "created": source_date().unwrap_or_else(|| rfc3339(0)),
            "creators": [format!("Tool: dovy-{}", env!("CARGO_PKG_VERSION"))],
            "comment": comment,
        },
        "packages": packages,
        "relationships": relationships,
    })
}

/// The path of a file written beside the output: `<output>.<suffix>`.
pub fn beside(exe: &Path, suffix: &str) -> std::path::PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".");
    name.push(suffix);
    name.into()
}

/// Write `<exe>.sbom.json` in `format`.
pub fn write(
    unit: &Unit,
    program: &dovy_mir::Program,
    exe: &Path,
    format: Format,
    opts: &Options,
) -> Result<(), String> {
    if format == Format::None {
        return Ok(());
    }
    let bill = collect(unit, program, exe, opts)?;
    let doc = match format {
        Format::CycloneDx => cyclonedx(&bill),
        Format::Spdx => spdx(&bill),
        Format::None => return Ok(()),
    };
    let path = beside(exe, "sbom.json");
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Write `<exe>.provenance.json`: an in-toto statement whose predicate is
/// SLSA provenance 1.0, with the hash of the output, of every source file
/// and of the manifest and lock file, the compiler, and the command.
pub fn provenance(unit: &Unit, exe: &Path, opts: &Options, command: &[String]) -> Result<(), String> {
    let bytes = std::fs::read(exe).map_err(|e| format!("cannot read {}: {e}", exe.display()))?;
    let name = exe.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut deps = Vec::new();
    let root = unit.root.clone();
    let relative = |p: &Path| -> String {
        let shown = root.as_deref().and_then(|r| p.strip_prefix(r).ok()).unwrap_or(p);
        shown.to_string_lossy().replace('\\', "/")
    };
    let mut add = |path: &Path, shown: &str| -> Result<(), String> {
        let data = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        // Inside a project, a path from its root; a single file, as it
        // was named.
        let uri = if root.is_some() { relative(path) } else { shown.replace('\\', "/") };
        deps.push(json!({ "uri": uri, "digest": { "sha256": dovy_pkg::hex_digest(&data) } }));
        Ok(())
    };
    if let Some(r) = &unit.root {
        for (path, f) in [(r.join("dovy.toml"), "dovy.toml"), (crate::lockfile::path(r), "dovy.lock")] {
            if path.is_file() {
                add(&path, f)?;
            }
        }
    }
    let mut files: Vec<&crate::project::File> =
        unit.files.iter().filter(|f| !f.generated && f.path.is_file()).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    for f in files {
        add(&f.path, &f.display)?;
    }
    deps.push(json!({
        "uri": format!("pkg:generic/dovy@{}", env!("CARGO_PKG_VERSION")),
        "annotations": { "role": "compiler" },
    }));
    let mut metadata = serde_json::Map::new();
    if let Some(date) = source_date() {
        metadata.insert("startedOn".into(), json!(date));
        metadata.insert("finishedOn".into(), json!(date));
    }
    let statement = json!({
        "_type": "https://in-toto.io/Statement/v1",
        "subject": [{ "name": name, "digest": { "sha256": dovy_pkg::hex_digest(&bytes) } }],
        "predicateType": "https://slsa.dev/provenance/v1",
        "predicate": {
            "buildDefinition": {
                "buildType": "https://dovy-lang.org/build/v1",
                "externalParameters": {
                    "command": command,
                    "target": opts.target,
                    "release": opts.release,
                },
                "resolvedDependencies": deps,
            },
            "runDetails": {
                "builder": { "id": format!("https://dovy-lang.org/dovy@{}", env!("CARGO_PKG_VERSION")) },
                "metadata": Value::Object(metadata),
            },
        },
    });
    let path = beside(exe, "provenance.json");
    let text = serde_json::to_string_pretty(&statement).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The section that holds the bill inside a program: in its own segment
/// on macOS, and on Linux a section no segment loads.
const SECTION_MACHO: &str = "__sbom";
const SECTION_ELF: &str = ".dovy_sbom";

/// `[build] embed-sbom`: the CycloneDX bill of the program as linked,
/// gzipped. It lists everything the file beside it lists but the hash of
/// the program, which a file cannot hold of itself.
pub fn embedded(unit: &Unit, program: &dovy_mir::Program, exe: &Path, opts: &Options) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let mut bill = collect(unit, program, exe, opts)?;
    bill.root.sha256 = None;
    let text = serde_json::to_vec(&cyclonedx(&bill)).map_err(|e| e.to_string())?;
    // No name and no time in the header, so the bytes are reproducible.
    let mut gz = flate2::GzBuilder::new().mtime(0).write(Vec::new(), flate2::Compression::best());
    gz.write_all(&text).map_err(|e| e.to_string())?;
    gz.finish().map_err(|e| e.to_string())
}

/// An object file whose one section holds `bill`, written beside `object`
/// and assembled with the C compiler driver.
pub fn section_object(bill: &[u8], object: &Path) -> Result<std::path::PathBuf, String> {
    let triple = crate::targets::current();
    if crate::targets::cross() || triple.contains("windows") {
        return Err(format!(
            "[build] embed-sbom is not supported for {triple} yet; the bill beside the program lists the same"
        ));
    }
    let data = object.with_extension("sbom.gz");
    let asm = object.with_extension("sbom.s");
    let out = object.with_extension("sbom.o");
    std::fs::write(&data, bill).map_err(|e| format!("cannot write {}: {e}", data.display()))?;
    let section = if triple.contains("apple") {
        format!(".section __DOVY,{SECTION_MACHO},regular,no_dead_strip")
    } else {
        // Not allocated, so the section is in the file and in no segment;
        // `R` (retain) keeps `--gc-sections` from dropping it, and the
        // empty GNU-stack note keeps the stack non-executable.
        format!(".section .note.GNU-stack,\"\",@progbits\n.section {SECTION_ELF},\"R\",@progbits")
    };
    let path = data.to_string_lossy().replace('\\', "/").replace('"', "\\\"");
    std::fs::write(&asm, format!("{section}\n.incbin \"{path}\"\n"))
        .map_err(|e| format!("cannot write {}: {e}", asm.display()))?;
    let cc = std::env::var("DOVY_LINKER").unwrap_or_else(|_| "cc".to_string());
    let result = std::process::Command::new(&cc)
        .arg("-c")
        .arg(&asm)
        .arg("-o")
        .arg(&out)
        .output()
        .map_err(|e| format!("cannot run {cc}: {e}"))?;
    if !result.status.success() {
        return Err(format!("assembling the bill of materials failed:\n{}", String::from_utf8_lossy(&result.stderr)));
    }
    Ok(out)
}

/// The bill stored inside `bytes`, a program, if it has one.
pub fn read_embedded(bytes: &[u8]) -> Result<Option<String>, String> {
    use object::{Object, ObjectSection};
    use std::io::Read;
    let Ok(file) = object::File::parse(bytes) else { return Ok(None) };
    let Some(section) = file.sections().find(|s| matches!(s.name(), Ok(n) if n == SECTION_MACHO || n == SECTION_ELF))
    else {
        return Ok(None);
    };
    let data = section.data().map_err(|e| e.to_string())?;
    let mut text = String::new();
    flate2::read::GzDecoder::new(data)
        .read_to_string(&mut text)
        .map_err(|e| format!("the bill of materials inside the program is damaged: {e}"))?;
    let doc: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(Some(serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())? + "\n"))
}

/// `dovy sbom <binary>`: the bill of materials of a built program, from
/// inside it (`embed-sbom`), or else from the file beside it.
pub fn show(binary: &Path) -> Result<String, String> {
    let bytes = std::fs::read(binary).map_err(|e| format!("cannot read {}: {e}", binary.display()))?;
    if let Some(text) = read_embedded(&bytes)? {
        return Ok(text);
    }
    let path = beside(binary, "sbom.json");
    std::fs::read_to_string(&path).map_err(|_| {
        format!(
            "{} has no bill of materials inside it or beside it ({}); `dovy build --release` writes one, and `[build] embed-sbom = true` stores one inside",
            binary.display(),
            path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_765_324_800), "2025-12-10T00:00:00Z");
        assert_eq!(rfc3339(951_782_400 + 3661), "2000-02-29T01:01:01Z");
    }

    #[test]
    fn package_urls() {
        assert_eq!(
            purl("git+https://github.com/acme/orm", Some("0.9.1")).as_deref(),
            Some("pkg:github/acme/orm@0.9.1")
        );
        assert_eq!(purl("path+../x", None), None);
    }
}

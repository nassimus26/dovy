// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy db ... --url` (chapter 24.6): the program that runs the `migrate`
//! package against a database. It is written under `target/db/runner`,
//! depends on `migrate` and on the driver the URL names, holds the
//! project's code migrations (`migrations/*.dovy`), and is built once and
//! run from the project's directory with the URL in `DOVY_DB_URL`, so no
//! password shows in the process list. `dovyc db` writes the same program
//! (src/compiler/src/dbcmd.dovy).

use std::path::{Path, PathBuf};
use std::process::Command;

/// The driver package for a URL, the URL as that driver reads it, and the
/// dialect directory of its overrides.
pub fn driver_of(url: &str) -> Result<(&'static str, String, &'static str), String> {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("postgres://") || lower.starts_with("postgresql://") {
        return Ok(("postgres", url.to_string(), "postgres"));
    }
    if let Some(rest) = url.strip_prefix("dovydb://") {
        return Ok(("postgres", format!("postgresql://{rest}"), "dovydb"));
    }
    if lower.starts_with("mysql://") {
        return Ok(("mysql", url.to_string(), "mysql"));
    }
    if let Some(rest) = url.strip_prefix("mariadb://") {
        return Ok(("mysql", format!("mysql://{rest}"), "mysql"));
    }
    if let Some(rest) = url.strip_prefix("sqlite://").or_else(|| url.strip_prefix("sqlite:")) {
        return Ok(("sqlite", rest.to_string(), "sqlite"));
    }
    if lower.ends_with(".db") || lower.ends_with(".sqlite") || lower.ends_with(".sqlite3") {
        return Ok(("sqlite", url.to_string(), "sqlite"));
    }
    Err(format!(
        "`{url}` names no database this command knows: postgresql://, mysql://, mariadb://, sqlite:PATH or dovydb://"
    ))
}

/// Where the packages of `db-drivers` are: `DOVY_DRIVERS_DIR`, beside an
/// installed `dovy` (`share/dovy/db-drivers`), or in the checkout `dovy`
/// was built from.
pub fn drivers_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("DOVY_DRIVERS_DIR") {
        return Some(PathBuf::from(d));
    }
    if let Ok(exe) = std::env::current_exe() {
        for up in [
            &["..", "share", "dovy", "db-drivers"][..],
            &["..", "..", "src", "packages", "drivers"][..],
            &["..", "..", "..", "src", "packages", "drivers"][..],
        ] {
            let mut p = exe.parent().map(Path::to_path_buf).unwrap_or_default();
            for part in up {
                p.push(part);
            }
            if p.join("migrate").join("dovy.toml").exists() {
                return p.canonicalize().ok();
            }
        }
    }
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/drivers");
    built.join("migrate").join("dovy.toml").exists().then(|| built.canonicalize().ok()).flatten()
}

/// The dependency line of `package`: the project's own when its manifest
/// names it (a path made absolute), else the checkout's, else the registry's.
fn dependency(root: &Path, package: &str, drivers: Option<&Path>) -> String {
    if let Ok(text) = std::fs::read_to_string(root.join("dovy.toml"))
        && let Ok(doc) = text.parse::<toml::Table>()
        && let Some(dep) = doc.get("dependencies").and_then(|d| d.get(package))
    {
        if let Some(path) = dep.get("path").and_then(|p| p.as_str()) {
            let abs = root.join(path);
            let abs = abs.canonicalize().unwrap_or(abs);
            return format!("{package} = {{ path = \"{}\" }}\n", abs.display().to_string().replace('\\', "/"));
        }
        return format!("{package} = {dep}\n");
    }
    match drivers {
        Some(d) => {
            format!("{package} = {{ path = \"{}\" }}\n", d.join(package).display().to_string().replace('\\', "/"))
        }
        None => format!("{package} = \"0.1\"\n"),
    }
}

/// `0007_backfill.dovy` -> `m_0007_backfill`.
fn ident(name: &str) -> String {
    let stem = name.trim_end_matches(".dovy");
    let clean: String =
        stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    format!("m_{clean}")
}

/// The code migrations for `dialect`: `migrations/*.dovy`, each replaced by
/// the file of the same name in `migrations/<dialect>/`, with that
/// directory's other ones; by name.
pub fn code_migrations(root: &Path, dialect: &str) -> Vec<(String, String)> {
    let mut found: std::collections::BTreeMap<String, PathBuf> = Default::default();
    for dir in [root.join("migrations"), root.join("migrations").join(dialect)] {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for p in entries.flatten().map(|e| e.path()) {
            if p.extension().is_some_and(|e| e == "dovy") {
                found.insert(p.file_name().unwrap().to_string_lossy().to_string(), p);
            }
        }
    }
    found.into_iter().filter_map(|(n, p)| std::fs::read_to_string(p).ok().map(|t| (n, t))).collect()
}

/// The runner's files: its manifest, `src/main.dovy`, and one file per code
/// migration, by path under the runner's directory.
pub fn runner_files(
    driver: &str,
    migrate_dep: &str,
    driver_dep: &str,
    code: &[(String, String)],
) -> Vec<(String, String)> {
    let open = match driver {
        "postgres" => "postgres.connect(postgres.Config.url(url)?)",
        "mysql" => "mysql.connect(mysql.Config.url(url)?)",
        _ => "sqlite.open(url)",
    };
    let mut files = Vec::new();
    files.push((
        "dovy.toml".to_string(),
        format!(
            "# Written by `dovy db` (24.6) to run the `migrate` package: do not edit.\n[package]\nname = \"dovy_db_runner\"\nversion = \"0.1.0\"\n\n[dependencies]\n{migrate_dep}{driver_dep}"
        ),
    ));
    let mut ups = Vec::new();
    let mut downs = Vec::new();
    for (name, text) in code {
        let id = ident(name);
        let mut body = String::new();
        let has_import = text.lines().any(|l| {
            let l = dovy_hir::plain_import(l.trim());
            l.starts_with("import sql.{") && l.contains("Database")
        });
        if !has_import {
            body.push_str("import sql.{Database}\n");
        }
        body.push_str(text);
        if !body.ends_with('\n') {
            body.push('\n');
        }
        body.push_str(&format!(
            "\n// Written by `dovy db`: what the runner calls.\ninternal fun up_{id}(db: Database): Result<Unit> = up(db)\n"
        ));
        ups.push(format!("\"{name}\": up_{id}"));
        if text.contains("fun down(") {
            body.push_str(&format!("\ninternal fun down_{id}(db: Database): Result<Unit> = down(db)\n"));
            downs.push(format!("\"{name}\": down_{id}"));
        }
        files.push((format!("src/{id}.dovy"), body));
    }
    let map = |items: &[String]| if items.is_empty() { "[:]".to_string() } else { format!("[{}]", items.join(", ")) };
    files.push((
        "src/main.dovy".to_string(),
        format!(
            "// Written by `dovy db` (24.6) to run the `migrate` package against\n// the database of `DOVY_DB_URL`: do not edit.\n\nimport os\nimport sql\nimport sql.{{Database, DbError, DbErrorKind}}\nimport migrate\nimport {driver}\n\nfun open(url: String): Result<Database, DbError> = {open}\n\nfun main(args: List<String>): Result<Unit> {{\n    let url = os.env(\"DOVY_DB_URL\") ?? return Err(DbError(DbErrorKind.Driver, \"DOVY_DB_URL is not set\"))\n    let db = open(url)?\n    migrate.command(db, args, code = {}, undoCode = {})?\n    return Ok(())\n}}\n",
            map(&ups),
            map(&downs)
        ),
    ));
    files
}

/// Write the runner, build it when it changed, and run `args` with it from
/// the project's directory.
pub fn run(root: &Path, url: &str, args: &[String]) -> Result<(), String> {
    let (driver, url, dialect) = driver_of(url)?;
    let drivers = drivers_dir();
    let files = runner_files(
        driver,
        &dependency(root, "migrate", drivers.as_deref()),
        &dependency(root, driver, drivers.as_deref()),
        &code_migrations(root, dialect),
    );
    let dir = root.join("target").join("db").join("runner");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    // Programs started together (several instances deploying at once)
    // share the runner: one writes and builds it holding the lock, the
    // others wait and find it built. It is built beside and renamed into
    // place, so a runner already running is never written over.
    let lock_path = root.join("target").join("db").join("runner.lock");
    // Opened to write, not to append: Windows locks no file that was opened
    // only to append.
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| format!("cannot open {}: {e}", lock_path.display()))?;
    lock.lock().map_err(|e| format!("cannot lock {}: {e}", lock_path.display()))?;
    let mut stamp = String::new();
    for (path, text) in &files {
        stamp.push_str(path);
        stamp.push_str(text);
    }
    let exe = dir.join(if cfg!(windows) { "runner.exe" } else { "runner" });
    let key = format!("{:x}", fnv(&stamp));
    let key_file = dir.join("built");
    let fresh = exe.exists() && std::fs::read_to_string(&key_file).is_ok_and(|k| k == key);
    if !fresh {
        let src = dir.join("src");
        let _ = std::fs::remove_dir_all(&src);
        std::fs::create_dir_all(&src).map_err(|e| format!("cannot create {}: {e}", src.display()))?;
        for (path, text) in &files {
            std::fs::write(dir.join(path), text).map_err(|e| format!("cannot write {path}: {e}"))?;
        }
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let built = dir.join(if cfg!(windows) { "runner.new.exe" } else { "runner.new" });
        let out = Command::new(me)
            .args(["build", "-o"])
            .arg(&built)
            .current_dir(&dir)
            .output()
            .map_err(|e| format!("cannot build the migrations' runner: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "the migrations' runner did not build (target/db/runner):\n{}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        std::fs::rename(&built, &exe).map_err(|e| format!("cannot replace {}: {e}", exe.display()))?;
        let _ = std::fs::write(&key_file, &key);
    }
    let _ = lock.unlock();
    let status = Command::new(&exe)
        .args(args)
        .env("DOVY_DB_URL", &url)
        .current_dir(root)
        .status()
        .map_err(|e| format!("cannot run the migrations' runner: {e}"))?;
    if status.success() { Ok(()) } else { Err(String::new()) }
}

fn fnv(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

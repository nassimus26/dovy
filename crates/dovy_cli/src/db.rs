// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy db` (chapter 24.6): the migrations of `migrations/` and the SQL
//! of the project's repositories, from the command line.
//!
//! With `--url` (or a `[datasource] url` in the project's `config/`),
//! `migrate`, `status`, `validate`, `baseline`, `repair` and `undo` run
//! against that database through the `migrate` package of `db-drivers`:
//! they write a small program under `target/db/runner` that opens the
//! database with its driver, hands it the project's code migrations and
//! calls `migrate.command`, so the command line runs the same code as a
//! program at startup. Without a URL they keep the project's development
//! ledger, `target/db/applied`: each migration applied, with a hash of its
//! text (the part before `-- down`), so that `status` shows what is
//! pending and a migration changed after it was applied.

use std::path::{Path, PathBuf};

#[derive(clap::Subcommand)]
pub enum DbAction {
    /// Create the next migration file, `migrations/NNNN_<name>.sql`.
    New { name: String },
    /// Check the migrations and apply the pending ones: to the database of
    /// `--url` (or the `config/` datasource), else to the development ledger.
    Migrate {
        #[command(flatten)]
        target: Target,
        /// Apply a migration older than the latest applied one.
        #[arg(long)]
        out_of_order: bool,
        /// The active contexts (`-- context:` in a migration), comma-separated.
        #[arg(long)]
        context: Option<String>,
    },
    /// Show each migration, applied or pending, and the schema they build.
    Status {
        #[command(flatten)]
        target: Target,
    },
    /// Check the database against the migrations, changing nothing.
    Validate {
        #[command(flatten)]
        target: Target,
    },
    /// Take an existing database as migrated up to VERSION.
    Baseline {
        version: String,
        #[command(flatten)]
        target: Target,
    },
    /// Forget failed runs, take the checksums of edited migrations once
    /// reviewed, and forget migrations whose file is gone.
    Repair {
        #[command(flatten)]
        target: Target,
    },
    /// Undo the last COUNT applied migrations with their `-- down` sections.
    Undo {
        #[arg(default_value_t = 1)]
        count: usize,
        #[command(flatten)]
        target: Target,
    },
    /// List every repository method with the SQL it runs.
    Queries,
    /// Write the next migration, for what the mapped types have that the
    /// migrations do not.
    Diff {
        /// The migration's name.
        #[arg(default_value = "update schema")]
        name: String,
        /// The SQL to write: postgres, mysql, sqlite or dovydb; `[sql]
        /// dialect` of `dovy.toml` by default, else portable SQL.
        #[arg(long)]
        dialect: Option<String>,
    },
    /// The publications another database offers this program (24.6).
    Contracts {
        #[command(subcommand)]
        action: ContractsAction,
    },
}

/// The database a command works on.
#[derive(clap::Args, Clone, Default)]
pub struct Target {
    /// The database: `postgresql://user:password@host/db`, `mysql://...`,
    /// `sqlite:path/app.db`, `dovydb://...` (Dovy-DB's server). Without it,
    /// `[datasource] url` of `config/app.toml` and the profile's file, else
    /// the development ledger.
    #[arg(long)]
    pub url: Option<String>,
    /// The profile whose configuration names the database (`dev` by default).
    #[arg(long)]
    pub profile: Option<String>,
}

#[derive(clap::Subcommand)]
pub enum ContractsAction {
    /// Write `contracts/<name>`, a package with one `@Published` type per
    /// publication version the source offers this program's role.
    Pull {
        /// The source's name, as `from` of `@Replicated` gives it.
        name: String,
        /// `postgresql://role@host:port/database`.
        #[arg(long)]
        url: String,
        /// The environment variable holding the role's password.
        #[arg(long)]
        password_env: Option<String>,
    },
    /// Tell whether the source still offers every version `contracts/<name>`
    /// holds, with the same columns.
    Check {
        name: String,
        #[arg(long)]
        url: String,
        #[arg(long)]
        password_env: Option<String>,
    },
}

fn root() -> Result<PathBuf, String> {
    crate::project::find_root(Path::new("."))
}

fn ledger(root: &Path) -> PathBuf {
    root.join("target").join("db").join("applied")
}

/// FNV-1a over the part of the text that applies the migration (before a
/// line `-- down`), as the `migrate` package's checksum: enough to see that
/// a file changed.
fn hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in dovy_hir::schema::up_section(text).bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

fn applied(root: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(ledger(root))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once(' ').map(|(n, h)| (n.to_string(), h.to_string())))
        .collect()
}

pub fn run(action: &DbAction) -> Result<(), String> {
    let root = root()?;
    match action {
        DbAction::New { name } => new(&root, name),
        DbAction::Migrate { target, out_of_order, context } => {
            let mut args = vec!["migrate".to_string()];
            if *out_of_order {
                args.push("--out-of-order".into());
            }
            if let Some(c) = context {
                args.push("--context".into());
                args.push(c.clone());
            }
            match database_url(&root, target)? {
                Some(url) => crate::dbrunner::run(&root, &url, &args),
                None => migrate(&root),
            }
        }
        DbAction::Status { target } => match database_url(&root, target)? {
            Some(url) => crate::dbrunner::run(&root, &url, &["status".to_string()]),
            None => status(&root),
        },
        DbAction::Validate { target } => match database_url(&root, target)? {
            Some(url) => crate::dbrunner::run(&root, &url, &["validate".to_string()]),
            None => validate(&root),
        },
        DbAction::Baseline { version, target } => match database_url(&root, target)? {
            Some(url) => crate::dbrunner::run(&root, &url, &["baseline".to_string(), version.clone()]),
            None => baseline(&root, version),
        },
        DbAction::Repair { target } => match database_url(&root, target)? {
            Some(url) => crate::dbrunner::run(&root, &url, &["repair".to_string()]),
            None => repair(&root),
        },
        DbAction::Undo { count, target } => match database_url(&root, target)? {
            Some(url) => crate::dbrunner::run(&root, &url, &["undo".to_string(), count.to_string()]),
            None => undo(&root, *count),
        },
        DbAction::Queries => queries(&root),
        DbAction::Diff { name, dialect } => diff(&root, name, dialect.as_deref()),
        DbAction::Contracts { action: ContractsAction::Pull { name, url, password_env } } => {
            let text = contracts(name, url, password_env.as_deref())?;
            let dir = root.join("contracts").join(name);
            std::fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
            let package = contracts_package(name);
            std::fs::write(dir.join("dovy.toml"), format!(
                "# The publications `{name}` offers this program, written by\n# `dovy db contracts pull {name}`: pull again to update.\n[package]\nname = \"{package}\"\nversion = \"0.1.0\"\n"
            )).map_err(|e| e.to_string())?;
            std::fs::write(dir.join("src").join("lib.dovy"), &text.0).map_err(|e| e.to_string())?;
            println!(
                "wrote contracts/{name}: {} publication version(s); depend on it with `{package} = {{ path = \"contracts/{name}\" }}`",
                text.1
            );
            Ok(())
        }
        DbAction::Contracts { action: ContractsAction::Check { name, url, password_env } } => {
            let (now, _) = contracts(name, url, password_env.as_deref())?;
            let path = root.join("contracts").join(name).join("src").join("lib.dovy");
            let held = std::fs::read_to_string(&path)
                .map_err(|_| format!("there is no contracts/{name}: run `dovy db contracts pull {name}` first"))?;
            let offered: Vec<&str> = now.split("\n\n").filter(|b| b.contains("@Published")).collect();
            let mut gone = Vec::new();
            for block in held.split("\n\n").filter(|b| b.contains("@Published")) {
                if !offered.contains(&block) {
                    gone.push(block.lines().find(|l| l.starts_with("@Published")).unwrap_or(block).to_string());
                }
            }
            if gone.is_empty() {
                println!("`{name}` still offers every publication version contracts/{name} holds");
                Ok(())
            } else {
                Err(format!("`{name}` no longer offers, or changed: {}", gone.join(", ")))
            }
        }
    }
}

/// `accounts` -> `accounts_contracts`.
fn contracts_package(name: &str) -> String {
    let clean: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    format!("{clean}_contracts")
}

fn camel(word: &str) -> String {
    let mut out = String::new();
    let mut up = true;
    for c in word.chars() {
        if c == '_' || c == '-' || c == ' ' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The text of the contracts package of the source at `url`, and how many
/// publication versions it holds: the versions granted to the URL's role
/// (or to `public`).
fn contracts(name: &str, url: &str, password_env: Option<&str>) -> Result<(String, usize), String> {
    let u = crate::pgclient::parse_url(url)?;
    let password = match password_env {
        Some(var) => Some(std::env::var(var).map_err(|_| format!("the environment variable {var} is not set"))?),
        None => None,
    };
    let mut c = crate::pgclient::Client::connect(&u, password.as_deref())?;
    let (_, rows) =
        c.query("select name, version, key, columns, grants from dovy_publications order by name, version")?;
    let mut out = format!(
        "// Copyright and licence: those of `{name}`'s owner.\n//\n// The publications `{name}` offers this program's role, written by\n// `dovy db contracts pull {name}`. Do not edit: pull again to update.\n// Columns other than the key may be null.\n"
    );
    let mut count = 0;
    for r in rows {
        let get = |i: usize| r.get(i).cloned().flatten().unwrap_or_default();
        let (publication, version, key, columns, grants) = (get(0), get(1), get(2), get(3), get(4));
        let granted: Vec<&str> = grants.split(',').map(str::trim).filter(|g| !g.is_empty()).collect();
        if !granted.contains(&u.user.as_str()) && !granted.contains(&"public") {
            continue;
        }
        let keys: Vec<String> =
            key.trim_matches(|c| c == '{' || c == '}').split(',').map(|k| k.trim().to_lowercase()).collect();
        let mut fields = Vec::new();
        for col in columns.split(", ").filter(|c| !c.is_empty()) {
            let (cname, ty) = col.split_once(' ').unwrap_or((col, "text"));
            let dovy = match ty.trim() {
                "bigint" | "integer" | "int" | "smallint" => "Int",
                "double precision" | "real" | "float" | "numeric" => "f64",
                "boolean" => "Bool",
                _ => "String",
            };
            let is_key = keys.contains(&cname.to_lowercase());
            // The column's own name, so that the SQL written from a
            // `@Replicated` type names it as the source does.
            let field = cname.to_string();
            fields.push(format!(
                "    {}{field}: {dovy}{},",
                if is_key { "@Id " } else { "" },
                if is_key { "" } else { "?" }
            ));
        }
        let ty = format!("{}V{version}", camel(&publication));
        out.push_str(&format!(
            "\n@Published(\"{publication}\", version = {version})\npub value {ty}(\n{}\n)\n",
            fields.join("\n")
        ));
        count += 1;
    }
    Ok((out, count))
}

fn new(root: &Path, name: &str) -> Result<(), String> {
    created(root, name).map(|_| ())
}

/// Create the next migration file; its path.
fn created(root: &Path, name: &str) -> Result<PathBuf, String> {
    let clean: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    if clean.is_empty() {
        return Err(format!("`{name}` is not a migration name: use letters, digits and `_`"));
    }
    let dir = root.join("migrations");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let next = crate::project::migrations(root)?
        .iter()
        .filter_map(|(n, _)| n.trim_start_matches("migrations/").split('_').next()?.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        + 1;
    let file = dir.join(format!("{next:04}_{clean}.sql"));
    std::fs::write(&file, format!("-- {name}\n")).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    println!("created migrations/{}", file.file_name().unwrap().to_string_lossy());
    Ok(file)
}

/// The schema the migrations build, or the first error in them.
fn schema(migrations: &[(String, String)]) -> Result<dovy_hir::schema::Schema, String> {
    dovy_hir::schema::build(migrations).map_err(|e| format!("the migrations do not build a schema: {e}"))
}

fn migrate(root: &Path) -> Result<(), String> {
    let all = crate::project::migrations(root)?;
    schema(&all)?;
    let done = applied(root);
    if let Some(problem) = ledger_problems(&all, &done).into_iter().next() {
        return Err(problem);
    }
    let mut lines: String = done.iter().map(|(n, h)| format!("{n} {h}\n")).collect();
    let mut count = 0;
    for (name, text) in &all {
        if done.iter().any(|(n, _)| n == name) {
            continue;
        }
        lines.push_str(&format!("{name} {}\n", hash(text)));
        println!("applied {name}");
        count += 1;
    }
    let file = ledger(root);
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| format!("cannot create {}: {e}", file.display()))?;
    std::fs::write(&file, lines).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    if count == 0 {
        println!("nothing to apply: {} migration(s), all applied", all.len());
    }
    Ok(())
}

/// The database a command names: `--url`, else `[datasource] url` of the
/// profile's configuration files, else none (the development ledger).
fn database_url(root: &Path, target: &Target) -> Result<Option<String>, String> {
    if let Some(url) = &target.url {
        return Ok(Some(url.clone()));
    }
    let profile = target.profile.clone().or_else(|| std::env::var("DOVY_PROFILE").ok()).unwrap_or_else(|| "dev".into());
    let mut url = None;
    let mut files = vec![root.join("config").join("app.toml")];
    for p in profile.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        files.push(root.join("config").join(format!("app.{p}.toml")));
    }
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let doc: toml::Table = text.parse().map_err(|e| format!("{}: {e}", file.display()))?;
        if let Some(u) = doc.get("datasource").and_then(|d| d.get("url")).and_then(|u| u.as_str()) {
            url = Some(placeholders(u, &file)?);
        }
    }
    Ok(url)
}

/// `${env:NAME}` and `${env:NAME:default}` in a configured value.
fn placeholders(value: &str, file: &Path) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let end =
            rest[start..].find('}').ok_or_else(|| format!("{}: an unclosed `${{` in `{value}`", file.display()))?;
        let inner = &rest[start + 2..start + end];
        let (name, default) = match inner.strip_prefix("env:").unwrap_or(inner).split_once(':') {
            Some((n, d)) => (n, Some(d)),
            None => (inner.strip_prefix("env:").unwrap_or(inner), None),
        };
        match (std::env::var(name), default) {
            (Ok(v), _) => out.push_str(&v),
            (Err(_), Some(d)) => out.push_str(d),
            (Err(_), None) => {
                return Err(format!("{}: the datasource URL needs the environment variable {name}", file.display()));
            }
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The ledger's entries that no longer match: changed, or gone.
fn ledger_problems(all: &[(String, String)], done: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (name, h) in done {
        match all.iter().find(|(n, _)| n == name) {
            None => out.push(format!("{name} was applied and is gone from migrations/")),
            Some((_, text)) if hash(text) != *h => {
                out.push(format!("{name} changed after it was applied: write a new migration, or run `dovy db repair` once the edit is reviewed"))
            }
            _ => {}
        }
    }
    out
}

fn write_ledger(root: &Path, done: &[(String, String)]) -> Result<(), String> {
    let file = ledger(root);
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| format!("cannot create {}: {e}", file.display()))?;
    let lines: String = done.iter().map(|(n, h)| format!("{n} {h}\n")).collect();
    std::fs::write(&file, lines).map_err(|e| format!("cannot write {}: {e}", file.display()))
}

fn validate(root: &Path) -> Result<(), String> {
    let all = crate::project::migrations(root)?;
    schema(&all)?;
    let done = applied(root);
    let mut problems = ledger_problems(&all, &done);
    for (name, _) in &all {
        if !done.iter().any(|(n, _)| n == name) {
            problems.push(format!("{name} is not applied"));
        }
    }
    if problems.is_empty() {
        println!("the development ledger matches the migrations");
        Ok(())
    } else {
        Err(format!("the development ledger does not match the migrations:\n  {}", problems.join("\n  ")))
    }
}

/// The version of `migrations/0004_x.sql`: `0004`.
fn version_of(name: &str) -> &str {
    let file = name.rsplit('/').next().unwrap_or(name);
    file.split('_').next().unwrap_or(file).trim_start_matches('V')
}

fn version_le(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (x, y) = (parts(a), parts(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p < q;
        }
    }
    true
}

fn baseline(root: &Path, version: &str) -> Result<(), String> {
    if !applied(root).is_empty() {
        return Err("the development ledger already has migrations: baseline is for one that has none".into());
    }
    let all = crate::project::migrations(root)?;
    let below: Vec<(String, String)> = all
        .iter()
        .filter(|(n, _)| !n.contains("/R_") && version_le(version_of(n), version))
        .map(|(n, t)| (n.clone(), hash(t)))
        .collect();
    write_ledger(root, &below)?;
    println!("baselined at {version}: {} migration(s) taken as applied", below.len());
    Ok(())
}

fn repair(root: &Path) -> Result<(), String> {
    let all = crate::project::migrations(root)?;
    let done = applied(root);
    let mut kept = Vec::new();
    let mut changed = 0;
    for (name, h) in &done {
        match all.iter().find(|(n, _)| n == name) {
            None => {
                println!("removed {name}, gone from migrations/");
                changed += 1;
            }
            Some((_, text)) => {
                if hash(text) != *h {
                    println!("took the new checksum of {name}");
                    changed += 1;
                }
                kept.push((name.clone(), hash(text)));
            }
        }
    }
    write_ledger(root, &kept)?;
    if changed == 0 {
        println!("nothing to repair");
    }
    Ok(())
}

fn undo(root: &Path, count: usize) -> Result<(), String> {
    let mut done = applied(root);
    if done.is_empty() {
        println!("nothing to undo");
        return Ok(());
    }
    let all = crate::project::migrations(root)?;
    let keep = done.len().saturating_sub(count);
    for (name, _) in done[keep..].iter().rev() {
        let text = all.iter().find(|(n, _)| n == name).map(|(_, t)| t.as_str()).unwrap_or("");
        if dovy_hir::schema::up_section(text).len() == text.len() {
            return Err(format!("{name} has no `-- down` section, so it cannot be undone"));
        }
        println!("undid {name} (development ledger: run it with --url to change a database)");
    }
    done.truncate(keep);
    write_ledger(root, &done)
}

fn status(root: &Path) -> Result<(), String> {
    let all = crate::project::migrations(root)?;
    if all.is_empty() {
        println!("no migrations: create one with `dovy db new <name>`");
        return Ok(());
    }
    let done = applied(root);
    for (name, text) in &all {
        let state = match done.iter().find(|(n, _)| n == name) {
            Some((_, h)) if *h == hash(text) => "applied",
            Some(_) => "changed since applied",
            None => "pending",
        };
        println!("{state:>8}  {name}");
    }
    for (name, _) in done.iter().filter(|(n, _)| !all.iter().any(|(a, _)| a == n)) {
        println!(" missing  {name} (applied, and gone from migrations/)");
    }
    let s = schema(&all)?;
    println!();
    for t in &s.tables {
        println!("table {} ({})", t.name, t.columns.join(", "));
    }
    Ok(())
}

/// The dialect `dovy db diff` writes: `--dialect`, else `[sql] dialect` of
/// `dovy.toml`, else portable SQL ("").
fn diff_dialect(root: &Path, given: Option<&str>) -> Result<String, String> {
    let d = match given {
        Some(d) => d.to_string(),
        None => std::fs::read_to_string(root.join("dovy.toml"))
            .ok()
            .and_then(|t| t.parse::<toml::Table>().ok())
            .and_then(|t| t.get("sql")?.get("dialect")?.as_str().map(str::to_string))
            .unwrap_or_default(),
    };
    let d = d.to_ascii_lowercase();
    let d = match d.as_str() {
        "postgresql" => "postgres".to_string(),
        "mariadb" => "mysql".to_string(),
        _ => d,
    };
    if !["", "postgres", "mysql", "sqlite", "dovydb"].contains(&d.as_str()) {
        return Err(format!("`{d}` is not a dialect `dovy db diff` writes: postgres, mysql, sqlite or dovydb"));
    }
    Ok(d)
}

fn diff(root: &Path, name: &str, dialect: Option<&str>) -> Result<(), String> {
    let dialect = diff_dialect(root, dialect)?;
    let unit = crate::project::load(Some(root), crate::targets::current(), &std::env::temp_dir(), &Default::default())?;
    let parses: Vec<_> = unit.files.iter().map(|f| f.parse()).collect();
    let (up, down) = dovy_hir::schema_diff(&parses, &unit.migrations, &dialect)
        .map_err(|e| format!("the migrations do not build a schema: {e}"))?;
    if up.is_empty() {
        println!("the migrations match the mapped types");
        return Ok(());
    }
    let file = created(root, name)?;
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    for s in &up {
        text.push_str(s);
        text.push('\n');
    }
    if !down.is_empty() {
        text.push_str("-- down\n");
        for s in &down {
            text.push_str(s);
            text.push('\n');
        }
    }
    std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    for s in &up {
        println!("  {s}");
    }
    if !down.is_empty() {
        println!("  -- down");
        for s in &down {
            println!("  {s}");
        }
    }
    Ok(())
}

fn queries(root: &Path) -> Result<(), String> {
    let unit = crate::project::load(Some(root), crate::targets::current(), &std::env::temp_dir(), &Default::default())?;
    let parses: Vec<_> = unit.files.iter().filter(|f| !f.generated).map(|f| f.parse()).collect();
    dovy_hir::schema::set_migrations(unit.migrations.clone());
    let found = dovy_hir::repository_queries(&parses);
    if found.is_empty() {
        println!("no repositories");
    }
    for (repo, methods) in found {
        println!("{repo}");
        for (method, sql) in methods {
            println!("  {method}");
            for q in sql {
                println!("    {q}");
            }
        }
    }
    Ok(())
}

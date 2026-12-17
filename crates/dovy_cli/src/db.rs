// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy db` (chapter 24.6): the migrations of `migrations/` and the SQL
//! of the project's repositories, from the command line.
//!
//! Until a driver reaches a database outside the program, the database
//! these commands keep is the project's development ledger,
//! `target/db/applied`: each migration applied, with a hash of its text,
//! so that `status` shows what is pending and a migration changed after it
//! was applied. A program applies the same files with `db.migrate`.

use std::path::{Path, PathBuf};

#[derive(clap::Subcommand)]
pub enum DbAction {
    /// Create the next migration file, `migrations/NNNN_<name>.sql`.
    New { name: String },
    /// Check the migrations and apply the pending ones to the development ledger.
    Migrate,
    /// Show each migration, applied or pending, and the schema they build.
    Status,
    /// List every repository method with the SQL it runs.
    Queries,
    /// Write the next migration, for what the mapped types have that the
    /// migrations do not.
    Diff {
        /// The migration's name.
        #[arg(default_value = "update schema")]
        name: String,
    },
    /// The publications another database offers this program (24.6).
    Contracts {
        #[command(subcommand)]
        action: ContractsAction,
    },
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

/// FNV-1a over the text: enough to see that a file changed.
fn hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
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
        DbAction::Migrate => migrate(&root),
        DbAction::Status => status(&root),
        DbAction::Queries => queries(&root),
        DbAction::Diff { name } => diff(&root, name),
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
    Ok(())
}

/// The schema the migrations build, or the first error in them.
fn schema(migrations: &[(String, String)]) -> Result<dovy_hir::schema::Schema, String> {
    dovy_hir::schema::build(migrations).map_err(|e| format!("the migrations do not build a schema: {e}"))
}

fn migrate(root: &Path) -> Result<(), String> {
    let all = crate::project::migrations(root)?;
    schema(&all)?;
    let done = applied(root);
    for (name, h) in &done {
        match all.iter().find(|(n, _)| n == name) {
            None => return Err(format!("{name} was applied and is gone from migrations/")),
            Some((_, text)) if hash(text) != *h => {
                return Err(format!("{name} changed after it was applied: write a new migration instead"));
            }
            _ => {}
        }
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

fn diff(root: &Path, name: &str) -> Result<(), String> {
    let unit = crate::project::load(Some(root), crate::targets::current(), &std::env::temp_dir(), &Default::default())?;
    let parses: Vec<_> = unit.files.iter().map(|f| f.parse()).collect();
    let statements = dovy_hir::schema_diff(&parses, &unit.migrations)
        .map_err(|e| format!("the migrations do not build a schema: {e}"))?;
    if statements.is_empty() {
        println!("the migrations match the mapped types");
        return Ok(());
    }
    new(root, name)?;
    let latest = crate::project::migrations(root)?.pop().map(|(n, _)| n).unwrap_or_default();
    let file = root.join(&latest);
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    for s in &statements {
        text.push_str(s);
        text.push('\n');
    }
    std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    for s in &statements {
        println!("  {s}");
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

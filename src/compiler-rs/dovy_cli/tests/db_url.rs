// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy db ... --url` (chapter 24.6): the migrations of a project applied
//! to a real database through the `migrate` package of `db-drivers`.
//! SQLite always (a file, and the URL read from `config/`); PostgreSQL
//! when `DOVY_POSTGRES_URL` names a server, MySQL or MariaDB when
//! `DOVY_MYSQL_URL` does: two processes migrating at once, validate, undo
//! and baseline.

use std::path::Path;
use std::process::{Command, Output};

fn dovy(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env_remove("DOVY_PROFILE")
        .output()
        .expect("dovy runs")
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n")
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).replace("\r\n", "\n")
}

/// Lines without the time each migration took: `applied X (3 ms)`.
fn untimed(text: &str) -> String {
    text.lines().map(|l| l.split(" (").next().unwrap_or(l)).collect::<Vec<_>>().join("\n")
}

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A project with two SQL migrations, a code migration and a repeatable
/// one, tables named with `prefix`.
fn project(prefix: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(root, "dovy.toml", "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n");
    write(root, "src/main.dovy", "fun main() {}\n");
    write(
        root,
        "migrations/0001_shops.sql",
        &format!(
            "create table {prefix}shops (id integer primary key, name text not null);\n-- down\ndrop table {prefix}shops;\n"
        ),
    );
    write(
        root,
        "migrations/0002_city.sql",
        &format!(
            "alter table {prefix}shops add column city text;\n-- down\nalter table {prefix}shops drop column city;\n"
        ),
    );
    write(
        root,
        "migrations/0003_seed.dovy",
        &format!(
            "import sql.{{Database}}\n\nfun up(db: Database): Result<Unit> {{\n    db.execute(\"insert into {prefix}shops (id, name, city) values (1, 'Main', 'Lyon')\")?\n    return Ok(())\n}}\n\nfun down(db: Database): Result<Unit> {{\n    db.execute(\"delete from {prefix}shops where id = 1\")?\n    return Ok(())\n}}\n"
        ),
    );
    write(
        root,
        "migrations/R_views.sql",
        &format!(
            "drop view if exists {prefix}lyon;\ncreate view {prefix}lyon as select id, name from {prefix}shops where city = 'Lyon';\n-- down\ndrop view if exists {prefix}lyon;\n"
        ),
    );
    tmp
}

#[test]
fn migrations_reach_a_sqlite_database() {
    let tmp = project("");
    let root = tmp.path();
    // The URL from the configuration, with a placeholder and its default.
    write(root, "config/app.toml", "[datasource]\nurl = \"sqlite:${env:SHOP_DB:shop.db}\"\n");
    let m = dovy(root, &["db", "migrate"]);
    assert!(m.status.success(), "{}{}", out(&m), err(&m));
    assert_eq!(
        untimed(&out(&m)),
        "applied 0001_shops.sql\napplied 0002_city.sql\napplied 0003_seed.dovy\napplied R_views.sql"
    );
    assert!(root.join("shop.db").exists());
    assert_eq!(out(&dovy(root, &["db", "migrate"])), "nothing to apply: the database is up to date (sqlite)\n");
    let s = dovy(root, &["db", "status"]);
    assert_eq!(
        out(&s),
        "       applied  0001_shops.sql\n       applied  0002_city.sql\n       applied  0003_seed.dovy\n       applied  R_views.sql\n"
    );
    assert_eq!(out(&dovy(root, &["db", "validate"])), "the database matches the migrations\n");
    // Undo takes the view down first, then the code and SQL migrations.
    let u = dovy(root, &["db", "undo", "2"]);
    assert!(u.status.success(), "{}", err(&u));
    assert_eq!(out(&u), "undid 0003_seed.dovy\nundid 0002_city.sql\n");
    let v = dovy(root, &["db", "validate"]);
    assert!(!v.status.success());
    assert!(out(&v).is_empty() && err(&v).contains("0002_city.sql is not applied"), "{}", err(&v));
    // An applied migration edited: refused, then repaired once reviewed.
    write(
        root,
        "migrations/0001_shops.sql",
        "create table shops (id integer primary key, name text not null); -- reviewed\n-- down\ndrop table shops;\n",
    );
    let refused = dovy(root, &["db", "migrate"]);
    assert!(!refused.status.success());
    assert!(err(&refused).contains("0001_shops.sql changed after it was applied"), "{}", err(&refused));
    assert_eq!(out(&dovy(root, &["db", "repair"])), "took the new checksum of 0001_shops.sql\n");
    let again = dovy(root, &["db", "migrate"]);
    assert_eq!(untimed(&out(&again)), "applied 0002_city.sql\napplied 0003_seed.dovy\napplied R_views.sql");
    // Without a URL anywhere, the development ledger.
    std::fs::remove_file(root.join("config/app.toml")).unwrap();
    let ledger = dovy(root, &["db", "migrate"]);
    assert!(out(&ledger).starts_with("applied migrations/0001_shops.sql\n"), "{}", out(&ledger));
    assert_eq!(out(&dovy(root, &["db", "validate"])), "the development ledger matches the migrations\n");
}

/// Drop what a run leaves in the PostgreSQL database, through the
/// command itself: a project whose one migration is a repeatable one that
/// drops the tables, after `repair` forgets the shop's history.
fn clean(url: &str, shop: &Path) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(root, "dovy.toml", "[package]\nname = \"cleaner\"\nversion = \"0.1.0\"\n");
    write(root, "src/main.dovy", "fun main() {}\n");
    write(
        root,
        "migrations/R_clean.sql",
        &format!(
            "drop view if exists mig_lyon;\ndrop table if exists mig_slow;\ndrop table if exists mig_shops;\ndelete from dovy_migrations where kind = 'baseline';\n-- {}\n",
            std::process::id()
        ),
    );
    let r = dovy(root, &["db", "repair", "--url", url]);
    assert!(r.status.success(), "{}", err(&r));
    let m = dovy(root, &["db", "migrate", "--url", url]);
    assert!(m.status.success(), "{}", err(&m));
    let r = dovy(shop, &["db", "repair", "--url", url]);
    assert!(r.status.success(), "{}", err(&r));
}

#[test]
fn migrations_reach_postgresql() {
    let Ok(url) = std::env::var("DOVY_POSTGRES_URL") else {
        eprintln!("DOVY_POSTGRES_URL is not set: no PostgreSQL server to test against");
        return;
    };
    against_a_server(&url, "select pg_sleep(1.5);");
}

#[test]
fn migrations_reach_mysql() {
    let Ok(url) = std::env::var("DOVY_MYSQL_URL") else {
        eprintln!("DOVY_MYSQL_URL is not set: no MySQL or MariaDB server to test against");
        return;
    };
    against_a_server(&url, "select sleep(1.5);");
}

/// One server, PostgreSQL or MySQL: apply, two processes at once, undo,
/// baseline and validate. `sleep` holds the lock long enough.
fn against_a_server(url: &str, sleep: &str) {
    let url = url.to_string();
    let tmp = project("mig_");
    let root = tmp.path();
    clean(&url, root);
    let m = dovy(root, &["db", "migrate", "--url", &url]);
    assert!(m.status.success(), "{}{}", out(&m), err(&m));
    assert_eq!(
        untimed(&out(&m)),
        "applied 0001_shops.sql\napplied 0002_city.sql\napplied 0003_seed.dovy\napplied R_views.sql"
    );
    assert_eq!(out(&dovy(root, &["db", "validate", "--url", &url])), "the database matches the migrations\n");

    // Two processes at once: the lock lets one apply the slow migration,
    // and the other finds it applied.
    write(
        root,
        "migrations/0004_slow.sql",
        &format!(
            "{sleep}\ncreate table mig_slow (id integer);\ninsert into mig_slow values (1);\n-- down\ndrop table mig_slow;\n"
        ),
    );
    let spawn = || {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["db", "migrate", "--url", &url])
            .current_dir(root)
            .env("NO_COLOR", "1")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let (a, b) = (spawn(), spawn());
    let (a, b) = (a.wait_with_output().unwrap(), b.wait_with_output().unwrap());
    assert!(a.status.success() && b.status.success(), "{}{}{}{}", out(&a), err(&a), out(&b), err(&b));
    let both = format!("{}{}", out(&a), out(&b));
    assert_eq!(both.matches("applied 0004_slow.sql").count(), 1, "{both}");
    assert_eq!(both.matches("skipped 0004_slow.sql").count(), 1, "{both}");

    // Undo the two newest (the view goes first).
    let u = dovy(root, &["db", "undo", "2", "--url", &url]);
    assert!(u.status.success(), "{}", err(&u));
    assert_eq!(out(&u), "undid 0004_slow.sql\nundid 0003_seed.dovy\n");

    // Baseline: the tables of 0001 and 0002 are there and the history is
    // forgotten, as for a database that predates the migrations.
    let saved: Vec<(String, String)> = ["0001_shops.sql", "0002_city.sql"]
        .iter()
        .map(|n| (n.to_string(), std::fs::read_to_string(root.join("migrations").join(n)).unwrap()))
        .collect();
    for (n, _) in &saved {
        std::fs::remove_file(root.join("migrations").join(n)).unwrap();
    }
    let r = dovy(root, &["db", "repair", "--url", &url]);
    assert_eq!(
        out(&r),
        "removed 0001_shops.sql, gone from the migrations\nremoved 0002_city.sql, gone from the migrations\n"
    );
    for (n, t) in &saved {
        write(root, &format!("migrations/{n}"), t);
    }
    let b = dovy(root, &["db", "baseline", "0002", "--url", &url]);
    assert!(b.status.success(), "{}", err(&b));
    assert_eq!(
        out(&dovy(root, &["db", "status", "--url", &url])),
        "      baseline  << baseline 0002 >>\nbelow baseline  0001_shops.sql\nbelow baseline  0002_city.sql\n       pending  0003_seed.dovy\n       pending  0004_slow.sql\n       pending  R_views.sql\n"
    );
    let m = dovy(root, &["db", "migrate", "--url", &url]);
    assert_eq!(untimed(&out(&m)), "applied 0003_seed.dovy\napplied 0004_slow.sql\napplied R_views.sql");
    assert_eq!(out(&dovy(root, &["db", "validate", "--url", &url])), "the database matches the migrations\n");
    clean(&url, root);
}

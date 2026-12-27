// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The packages that keep their data in the program's own SQL database
//! (`kv`, `outbox`, `batch`: chapter 24) on real servers: PostgreSQL when
//! `DOVY_POSTGRES_URL` names one, MySQL or MariaDB when `DOVY_MYSQL_URL`
//! does (a local server with a certificate of its own making needs
//! `?ssl-mode=disabled&get-server-public-key=true`). Without them the
//! tests say so and pass. The tables of these packages are dropped first:
//! name a database kept for tests.

use std::process::Command;

const PROGRAM: &str = r#"import sql
import sql.{Database, SqlValue}
import DRIVER.{Config, Pool}
import kv
import outbox
import batch

value Stop() : Error {
    pub get message: String = "stop"
}

fun keys(db: Database, pool: Pool): Result<Unit> {
    kv.prepare(db)?
    kv.prepare(db)?
    let s = kv.KeyValues<String>(db, "s")
    s.put("a", "1")?
    s.put("a", "é'\\ \"2\"")?
    s.put("A", "upper")?
    s.put("a ", "space")?
    print("get ${s.get("a")?} ${s.get("A")?} ${s.get("a ")?} ${s.get("none")?}")
    print("absent ${s.putIfAbsent("a", "x")?} ${s.putIfAbsent("b", "y")?}")
    print("cas ${s.compareAndSet("b", "no", "z")?} ${s.compareAndSet("b", "Y", "z")?} ${s.compareAndSet("b", "y", "z")?} ${s.compareAndSet("b", "z", "z")?}")
    for k in ["user:2", "user:1", "user:10", "User:1", "users", "useré"] {
        s.put(k, k)?
    }
    print("scan ${(s.scan("user:")?).map({ it.key })} ${(s.scan("user", after = "user:2")?).map({ it.key })}")
    s.put("short", "x", ttl = 50ms)?
    sleep(80ms)
    print("expired ${s.get("short")?} ${s.putIfAbsent("short", "new")?} ${s.get("short")?}")
    s.put("gone", "x", ttl = 1ms)?
    sleep(20ms)
    print("purge ${kv.purge(db)?} delete ${s.delete("A")?} ${s.delete("A")?}")
    // Inside a transaction, a key that is taken does not break it.
    let undone: Result<Unit> = db.transaction {
        s.putIfAbsent("a", "x")?
        s.put("in", "side")?
        Err(Stop())
    }
    db.transaction {
        print("taken ${s.putIfAbsent("a", "x")?}")
        s.put("kept", "yes")?
        Ok(Unit)
    }?
    print("undone ${undone.isErr()} ${s.get("in")?} ${s.get("kept")?}")
    // Many at once: one of them gives the key.
    var tasks = List<Task<Result<Bool>>>()
    for i in 0..<20 {
        for n in 1..2 {
            tasks.add(async { kv.KeyValues<Int>(pool.database(), "race").putIfAbsent("k$i", n) })
        }
    }
    var won = 0
    for t in tasks {
        won += if (await t)? { 1 } else { 0 }
    }
    print("race $won")
    return Ok(Unit)
}

fun messages(db: Database, other: Database): Result<Unit> {
    outbox.prepare(db)?
    db.transaction {
        outbox.add(db, "t", "one", key = "k")?
        outbox.add(db, "t", "two", key = "k")?
        Ok(Unit)
    }?
    let undone: Result<Unit> = db.transaction {
        outbox.add(db, "t", "never")?
        Err(Stop())
    }
    var got = List<String>()
    let relay = outbox.Relay(db, send = { m ->
        got.add(m.payload)
        Ok(Unit)
    })
    let second = outbox.Relay(other, send = { _ -> Ok(Unit) })
    print("outbox ${undone.isErr()} waiting ${outbox.waiting(db)?} sent ${relay.step()?} $got second ${second.step()?}")
    return Ok(Unit)
}

fun refusing(n: Int, broken: Bool): Result<Int> = if n == 4 and broken { Err(Stop()) } else { Ok(n) }

fun work(db: Database): Result<Unit> {
    db.execute("create table dovy_test_out (n bigint not null)")?
    var broken = true
    fun job(): batch.Job = batch.Job("copy", db, params = "p").chunks(
        "all",
        read = batch.items([1, 2, 3, 4, 5]),
        process = { n: Int -> refusing(n, broken) },
        write = { ns: List<Int> ->
            for n in ns {
                db.execute("insert into dovy_test_out (n) values (?)", [SqlValue.Integer(n)])?
            }
            Ok(Unit)
        },
        size = 2,
    )
    let first = job().run()
    print("batch failed ${first.isErr()} rows ${sql.number(db, "select count(*) from dovy_test_out", [])?}")
    broken = false
    let r = job().run()?
    print("batch written ${r.steps[0].written} rows ${sql.number(db, "select count(*) from dovy_test_out", [])?} again ${job().run().isErr()}")
    return Ok(Unit)
}

fun main(): Result<Unit> {
    let config = Config.url("URL")?
    let pool = Pool(config, size = 4)
    let db = pool.database()
    let other = pool.database()
    for t in ["dovy_kv", "dovy_outbox", "dovy_outbox_relay", "dovy_batch_runs", "dovy_batch_steps", "dovy_batch_skips", "dovy_test_out"] {
        db.execute("drop table if exists $t")?
    }
    keys(db, pool)?
    messages(db, other)?
    work(db)?
    return Ok(Unit)
}
"#;

const EXPECTED: &str = r#"get é'\ "2" upper space null
absent false true
cas false false true true
scan [user:1, user:10, user:2] [users, useré]
expired null true new
purge 1 delete true false
taken false
undone true null yes
race 20
outbox true waiting 2 sent 2 ["one", "two"] second 0
batch failed true rows 2
batch written 5 rows 5 again true
"#;

fn on_a_server(driver: &str, variable: &str) {
    let Ok(url) = std::env::var(variable) else {
        eprintln!("{variable} is not set: no server to test against");
        return;
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let path = |p: &str| root.join(p).display().to_string().replace('\\', "/");
    let tmp = tempfile::tempdir().unwrap();
    let manifest = format!(
        "[package]\nname = \"check\"\nversion = \"0.1.0\"\n\n[dependencies]\n{driver} = {{ path = \"{}\" }}\nkv = {{ path = \"{}\" }}\noutbox = {{ path = \"{}\" }}\nbatch = {{ path = \"{}\" }}\n",
        path(&format!("db-drivers/{driver}")),
        path("packages/kv"),
        path("packages/outbox"),
        path("packages/batch"),
    );
    std::fs::write(tmp.path().join("dovy.toml"), manifest).unwrap();
    std::fs::create_dir(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join("src/main.dovy"), PROGRAM.replace("DRIVER", driver).replace("URL", &url)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("run")
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, EXPECTED);
}

#[test]
fn the_packages_keep_their_data_in_postgresql() {
    on_a_server("postgres", "DOVY_POSTGRES_URL");
}

#[test]
fn the_packages_keep_their_data_in_mysql() {
    on_a_server("mysql", "DOVY_MYSQL_URL");
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The PostgreSQL driver (chapter 24.6) against a real server, when
//! `DOVY_POSTGRES_URL` names one, as in
//! `postgres://dovy:secret@127.0.0.1:5432/dovy`: repositories, errors with
//! their SQLSTATE, transactions, the pool shared by fibers, and
//! `LISTEN`/`NOTIFY`, and an `Instant` written to `timestamptz` and
//! `timestamp` columns. `DOVY_POSTGRES_MD5_URL` names a server that asks
//! for MD5 passwords (`password_encryption = md5`, `md5` in `pg_hba.conf`),
//! over which the types read in the binary format are checked. Without
//! them the tests say so and pass; the
//! check `src/packages/drivers/postgres/checks/postgres_wire.dovy` speaks the protocol to a
//! server of its own.

use std::process::Command;

/// A project in a temporary directory that depends on the `postgres` driver of
/// `db-drivers` by path, with `program` as its `src/main.dovy`.
fn project(program: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let driver = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/drivers/postgres")
        .canonicalize()
        .unwrap();
    let path = driver.display().to_string().replace('\\', "/");
    std::fs::write(
        tmp.path().join("dovy.toml"),
        format!(
            "[package]\nname = \"check\"\nversion = \"0.1.0\"\n\n[dependencies]\npostgres = {{ path = \"{path}\" }}\n"
        ),
    )
    .unwrap();
    std::fs::create_dir(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join("src/main.dovy"), program).unwrap();
    tmp
}

const PROGRAM: &str = r#"import sql
import sql.{Crud, SqlValue}
import postgres
import postgres.{Config, Pool}

@Table("dovy_test_todos")
value Todo(@Id(generated = true) id: Int, title: String, done: Bool, score: f64? = null)

@Repository
trait TodoRepo : Crud<Todo, Int> {
    fun findByDoneFalseOrderByIdDesc(): Result<List<Todo>>

    fun findByIdIn(ids: List<Int>): Result<List<Todo>>
}

fun main(): Result<Unit> {
    let config = Config.url("URL")?
    let db = postgres.connect(config)?
    db.execute("drop table if exists dovy_test_todos", [])?
    db.execute("create table dovy_test_todos (id serial primary key, title text not null, done boolean not null, score double precision)", [])?
    let repo: any TodoRepo = TodoRepoImpl(db)
    let a = repo.insert(Todo(0, "milk", false, 1.5))?
    let b = repo.insert(Todo(0, "bread's crust", true))?
    repo.insert(Todo(0, "eggs", false))?
    print("${b.id - a.id} ${b.title}")
    print((repo.findByDoneFalseOrderByIdDesc()?).map { it.title })
    print((repo.findByIdIn([a.id, b.id])?).count)
    print((repo.findByIdIn([])?).count)
    repo.update(Todo(a.id, "oat milk", true, 2.25))?
    print((repo.get(a.id)?).score)
    match db.execute("insert into dovy_test_todos (id, title, done) values (?, ?, ?)", [SqlValue.Integer(a.id), SqlValue.Text("dup"), SqlValue.Boolean(false)]) {
        Ok(_) -> print("unexpected")
        Err(e) -> print(e.kind)
    }
    match db.query("select nonsense from dovy_test_todos", []) {
        Ok(_) -> print("unexpected")
        Err(e) -> print(e.kind)
    }
    let r: Result<Unit> = db.transaction {
        repo.insert(Todo(0, "rolled back", false))?
        let e: Result<Unit> = Err(sql.DbError(sql.DbErrorKind.Constraint, "no"))
        e
    }
    print(repo.count()?)

    let pool = Pool(config, size = 3)
    var tasks: List<Task<Result<Unit>>> = []
    for f in 0..<6 {
        tasks.add(async {
            let pdb = pool.database()
            for n in 0..<4 {
                pdb.execute("insert into dovy_test_todos (title, done) values (?, ?)", [SqlValue.Text("f$f n$n"), SqlValue.Boolean(false)])?
            }
            Ok(())
        })
    }
    for t in tasks {
        (await t)?
    }
    print("${repo.count()?} open ${pool.open}")
    pool.close()

    let listener = postgres.Connection.open(config)?
    listener.listen("dovy_jobs")?
    let sender = postgres.Connection.open(config)?
    sender.notify("dovy_jobs", "first")?
    sender.notify("dovy_jobs", "second")?
    let one = listener.nextNotification()?
    let two = listener.nextNotification()?
    print("${one.channel}: ${one.payload}, ${two.payload}")
    listener.close()
    sender.close()
    db.execute("drop table dovy_test_todos", [])?
    return Ok(())
}
"#;

const EXPECTED: &str = "1 bread's crust
[eggs, milk]
2
0
2.25
NotUnique
Schema
3
27 open 3
dovy_jobs: first, second
";

#[test]
fn the_driver_talks_to_a_real_server() {
    let Ok(url) = std::env::var("DOVY_POSTGRES_URL") else {
        eprintln!("DOVY_POSTGRES_URL is not set: no PostgreSQL server to test against");
        return;
    };
    let tmp = project(&PROGRAM.replace("URL", &url));
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run"])
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, EXPECTED);
}

const TYPES: &str = r#"import sql
import postgres

fun main(): Result<Unit> {
    let c = postgres.Connection.open(postgres.Config.url("URL")?)?
    let q = "select 1::int2, -2::int4, 9007199254740993::int8, 1.5::float4, -2.25::float8, true, 'text', 12.5::numeric, 'Infinity'::float8, 26::oid, null::int4"
    // Text the first time, binary after.
    for _ in 0..<2 {
        print((c.run(q, [])?).rows.rows)
    }
    c.close()
    return Ok(())
}
"#;

#[test]
fn md5_passwords_and_binary_formats() {
    let Ok(url) = std::env::var("DOVY_POSTGRES_MD5_URL") else {
        eprintln!("DOVY_POSTGRES_MD5_URL is not set: no PostgreSQL server with MD5 passwords to test against");
        return;
    };
    let tmp = project(&TYPES.replace("URL", &url));
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run"])
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, String::from_utf8_lossy(&out.stderr));
    let row = "[[1, -2, 9007199254740993, 1.5, -2.25, true, 'text', 12.5, inf, 26, null]]\n";
    assert_eq!(stdout, row.repeat(2));
}

/// Statements of many fibers over few connections (`Pool(pipelining = ...)`).
#[test]
fn statements_of_many_fibers_share_connections() {
    let Ok(url) = std::env::var("DOVY_POSTGRES_URL") else {
        eprintln!("DOVY_POSTGRES_URL is not set: no PostgreSQL server to test against");
        return;
    };
    let tmp = project(&include_str!("postgres_sharing.dovy").replace("URL", &url));
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run"])
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .env("DOVY_CHECK_LEAKS", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(out.status.success(), "{}{}", stdout, String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, include_str!("postgres_sharing.out"));
}

const STAMPS: &str = r#"import sql
import sql.{Crud, SqlValue, Statement}
import postgres
import postgres.{Config, Pool}
import time.{Instant}

@Table("dovy_test_stamps")
value Stamp(@Id(generated = true) id: Int, name: String, @CreatedAt createdAt: Instant = Instant(0), seen: Instant? = null)

@Repository
trait StampRepo : Crud<Stamp, Int> {
}

fun main(): Result<Unit> {
    let config = Config.url("URL")?
    let db = postgres.connect(config)?
    db.execute("drop table if exists dovy_test_stamps", [])?
    db.execute("create table dovy_test_stamps (id serial primary key, name text not null, createdAt timestamptz not null, seen timestamp)", [])?
    let repo: any StampRepo = StampRepoImpl(db)
    let nanos = 1798753615753194999
    // The first time the statement runs, and the second.
    let a = repo.insert(Stamp(0, "first", seen = Instant(nanos)))?
    let b = repo.insert(Stamp(0, "second"))?
    print("${(repo.get(a.id)?).seen} ${(repo.get(b.id)?).seen} ${(repo.get(a.id)?).createdAt == Instant(a.createdAt.nanos / 1000 * 1000)}")
    // In a transaction block, a statement that runs for the first time.
    let moved: Result<Unit> = db.transaction {
        db.execute("update dovy_test_stamps set seen = ? where id = ?", [SqlValue.Integer(-1), SqlValue.Integer(b.id)])?
        Ok(())
    }
    print("$moved ${(repo.get(b.id)?).seen}")
    // In a pipeline: the same new text twice, without a time and with one.
    let text = "insert into dovy_test_stamps (name, createdAt, seen) values (?, ?, ?)"
    let done = db.pipeline([
        Statement(text, [SqlValue.Text("third"), SqlValue.Integer(0), SqlValue.Null]),
        Statement(text, [SqlValue.Text("fourth"), SqlValue.Integer(946684800000000000), SqlValue.Integer(1000)]),
        Statement("select count(*) from dovy_test_stamps where createdAt < ?", [SqlValue.Integer(nanos)]),
    ])?
    print(done[2].rows.rows)
    // On a connection of a pool that statements share.
    let pool = Pool(config, size = 1, pipelining = 4)
    let shared: any StampRepo = StampRepoImpl(pool.database())
    let c = shared.insert(Stamp(0, "fifth", seen = Instant(nanos + 1000)))?
    print((shared.get(c.id)?).seen)
    pool.close()
    // What the server holds.
    print((db.query("select name, to_char(createdAt at time zone 'UTC', 'YYYY-MM-DD HH24:MI:SS.US'), seen::text from dovy_test_stamps where name in ('third', 'fourth') order by id", [])?).rows)
    print((db.query("select count(*) from dovy_test_stamps where createdAt between now() - interval '5 minutes' and now() + interval '5 minutes'", [])?).rows)
    print((db.query("select name, seen::text from dovy_test_stamps where seen is not null order by id", [])?).rows)
    db.execute("drop table dovy_test_stamps", [])?
    return Ok(())
}
"#;

const STAMPED: &str = "2026-12-31T21:46:55.753194Z null true
Ok(()) 1969-12-31T23:59:59.999999Z
[[2]]
2026-12-31T21:46:55.753195Z
[['third', '1970-01-01 00:00:00.000000', null], ['fourth', '2000-01-01 00:00:00.000000', '1970-01-01 00:00:00.000001']]
[[3]]
[['first', '2026-12-31 21:46:55.753194'], ['second', '1969-12-31 23:59:59.999999'], ['fourth', '1970-01-01 00:00:00.000001'], ['fifth', '2026-12-31 21:46:55.753195']]
";

/// An `Instant`, which the object mapping writes as its nanoseconds, lands
/// in a `timestamptz` and in a `timestamp` column as that time (24.6): the
/// first time a statement runs and after, in a transaction block, in a
/// pipeline and on a connection that statements share.
#[test]
fn an_instant_lands_in_a_time_column() {
    let Ok(url) = std::env::var("DOVY_POSTGRES_URL") else {
        eprintln!("DOVY_POSTGRES_URL is not set: no PostgreSQL server to test against");
        return;
    };
    let tmp = project(&STAMPS.replace("URL", &url));
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run"])
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, STAMPED);
}

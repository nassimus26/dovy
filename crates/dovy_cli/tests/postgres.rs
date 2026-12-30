// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The PostgreSQL driver (chapter 24.6) against a real server, when
//! `DOVY_POSTGRES_URL` names one, as in
//! `postgres://dovy:secret@127.0.0.1:5432/dovy`: repositories, errors with
//! their SQLSTATE, transactions, the pool shared by fibers, and
//! `LISTEN`/`NOTIFY`. `DOVY_POSTGRES_MD5_URL` names a server that asks
//! for MD5 passwords (`password_encryption = md5`, `md5` in `pg_hba.conf`),
//! over which the types read in the binary format are checked. Without
//! them the tests say so and pass; the
//! check `db-drivers/postgres/checks/postgres_wire.dovy` speaks the protocol to a
//! server of its own.

use std::process::Command;

/// A project in a temporary directory that depends on the `postgres` driver of
/// `db-drivers` by path, with `program` as its `src/main.dovy`.
fn project(program: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let driver =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../db-drivers/postgres").canonicalize().unwrap();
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

/// The names of Python's `psycopg` over the driver (15.10).
const PSYCOPG: &str = r#"import postgres
import postgres.compat as psycopg

value Named(id: Int, name: String)

fun main(): Result<Unit> {
    let there = postgres.Config.url("URL")?
    let info = "host=${there.host} port=${there.port} user=${there.user} password='${there.password}'"
    use conn = psycopg.connect(info, dbname = there.database, sslmode = "prefer")?
    conn.execute("create temporary table items (id int primary key, name text)", ())?
    print("in a transaction: ${conn.inTransaction}")
    let cur = conn.cursor()
    cur.executemany("insert into items values (%s, %s)", [(1, "100%"), (2, "ink")])?
    cur.execute("insert into items values (%(id)s, %(name)s)", Named(3, "it's ?"))?
    print("changed ${cur.rowcount}")
    conn.commit()?
    cur.execute("select id, name from items where name like '%%' and id::int > %s order by id", [1])?
    print("${cur.rowcount} ${cur.fetchall()}")
    cur.execute("insert into items values (%s, %s) returning id", (4, "pen"))?
    print(cur.fetchone()?.value<Int>(0))
    // As in Python, a failure leaves the transaction to roll back.
    print(cur.execute("insert into items values (1, 'again')", ()).err()?.kind)
    print(cur.execute("select 1", ()).isErr())
    conn.rollback()?
    print((conn.execute("select count(*) from items", ())?).fetchone())
    conn.autocommit = true
    conn.rollback()?
    conn.execute("delete from items where id = %s", [3])?
    print("in a transaction: ${conn.inTransaction}")
    print(psycopg.connect("host=localhost nothing").err()?.message)
    print(psycopg.connect("sslmode=maybe").err()?.message)
    return Ok(Unit)
}
"#;

const PSYCOPG_PRINTS: &str = "in a transaction: true
changed 1
2 [(2, 'ink'), (3, 'it's ?')]
Ok(4)
NotUnique
true
(3,)
in a transaction: false
a part of the connection string is not `name=value`
`maybe` is no `sslmode`
";

#[test]
fn the_names_of_psycopg_talk_to_a_real_server() {
    let Ok(url) = std::env::var("DOVY_POSTGRES_URL") else {
        eprintln!("DOVY_POSTGRES_URL is not set: no PostgreSQL server to test against");
        return;
    };
    let tmp = project(&PSYCOPG.replace("URL", &url));
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run"])
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, PSYCOPG_PRINTS);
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

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The PostgreSQL driver (chapter 24.6) against a real server, when
//! `DOVY_POSTGRES_URL` names one, as in
//! `postgres://dovy:secret@127.0.0.1:5432/dovy`: repositories, errors with
//! their SQLSTATE, transactions, the pool shared by fibers, and
//! `LISTEN`/`NOTIFY`. Without it the test says so and passes; the
//! conformance test `run/postgres_wire.dovy` speaks the protocol to a
//! server of its own.

use std::process::Command;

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
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("main.dovy"), PROGRAM.replace("URL", &url)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run", "main.dovy"])
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, EXPECTED);
}

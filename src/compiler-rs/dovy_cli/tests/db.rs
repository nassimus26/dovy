// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! End-to-end: repositories checked against the schema built from
//! `migrations/`, and the `dovy db` commands (chapter 24.6).

use std::path::Path;
use std::process::{Command, Output};

fn dovy(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).replace("\r\n", "\n")
}

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

const MAIN: &str = r#"import sql
import sql.{Crud}

@Table("todos")
value Todo(@Id(generated = true) id: Int, title: String, done: Bool)

@Repository
trait TodoRepo : Crud<Todo, Int> {
    fun findByDoneFalse(): Result<List<Todo>>

    @Query("select id, title, done from todos where title like ? order by id")
    fun titled(pattern: String): Result<List<Todo>>
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.migrate("migrations")?
    let repo: any TodoRepo = TodoRepoImpl(db)
    repo.insert(Todo(0, "milk", false))?
    repo.insert(Todo(0, "bread", true))?
    print((repo.findByDoneFalse()?).map { it.title })
    print((repo.titled("b%")?).map { it.title })
    return Ok(())
}
"#;

const PROJECT: &[(&str, &str)] = &[
    ("dovy.toml", "[package]\nname = \"todos\"\n"),
    ("migrations/0001_create_todos.sql", "create table todos (id integer primary key, title text not null);\n"),
    ("migrations/0002_add_done.sql", "alter table todos add column done boolean;\n"),
    ("src/main.dovy", MAIN),
];

#[test]
fn repositories_are_checked_against_the_migrations() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(root, PROJECT);
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "[milk]\n[bread]\n");

    // A column the migrations do not create, in a query and in the row type.
    write_tree(
        root,
        &[(
            "src/main.dovy",
            &MAIN.replace("where title like", "where titel like").replace("done: Bool)", "done: Bool, due: Int)"),
        )],
    );
    let check = dovy(root, &["check"]);
    assert!(!check.status.success());
    let err = stderr(&check);
    assert!(
        err.contains("`Todo` has a field `due`, which the table `todos` has not (its columns, from migrations/0001_create_todos.sql: id, title, done)"),
        "{err}"
    );

    write_tree(root, &[("src/main.dovy", &MAIN.replace("where title like", "where titel like"))]);
    let err = stderr(&dovy(root, &["check"]));
    assert!(err.contains("`titled`: the table `todos` has no column `titel`; did you mean `title`?"), "{err}");
    // The error is on the word, in the query: the line shown is the `@Query`.
    let shown = err.lines().find(|l| l.contains("where titel like")).unwrap_or_else(|| panic!("{err}"));
    let under = err.lines().skip_while(|l| *l != shown).nth(1).unwrap_or_default();
    assert_eq!(under.find("^^^^^").map(|k| &shown[k..k + 5]), Some("titel"), "{err}");

    write_tree(root, &[("src/main.dovy", &MAIN.replace("from todos where", "from todo where"))]);
    let err = stderr(&dovy(root, &["check"]));
    assert!(err.contains("`titled`: no migration creates the table `todo`; did you mean `todos`?"), "{err}");

    write_tree(root, &[("src/main.dovy", &MAIN.replace("@Table(\"todos\")", "@Table(\"tasks\")"))]);
    let err = stderr(&dovy(root, &["check"]));
    assert!(err.contains("`Todo` is mapped to the table `tasks`, which no migration creates"), "{err}");

    // The condition of a named filter is SQL on the row's table.
    write_tree(
        root,
        &[(
            "src/main.dovy",
            &MAIN.replace("@Table(\"todos\")", "@Filter(\"open\", \"doen = false\")\n@Table(\"todos\")"),
        )],
    );
    let err = stderr(&dovy(root, &["check"]));
    assert!(
        err.contains("the condition of `@Filter` on `Todo`, `doen = false`: the table `todos` has no column `doen`; did you mean `done`?"),
        "{err}"
    );
}

#[test]
fn db_commands_manage_migrations_and_show_queries() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(root, PROJECT);

    let status = dovy(root, &["db", "status"]);
    assert!(status.status.success(), "{}", stderr(&status));
    assert_eq!(
        stdout(&status),
        " pending  migrations/0001_create_todos.sql\n pending  migrations/0002_add_done.sql\n\ntable todos (id, title, done)\n"
    );

    let migrate = dovy(root, &["db", "migrate"]);
    assert!(migrate.status.success(), "{}", stderr(&migrate));
    assert_eq!(stdout(&migrate), "applied migrations/0001_create_todos.sql\napplied migrations/0002_add_done.sql\n");
    assert_eq!(stdout(&dovy(root, &["db", "migrate"])), "nothing to apply: 2 migration(s), all applied\n");

    let new = dovy(root, &["db", "new", "Add due date"]);
    assert!(new.status.success(), "{}", stderr(&new));
    assert_eq!(stdout(&new), "created migrations/0003_add_due_date.sql\n");
    std::fs::write(root.join("migrations/0003_add_due_date.sql"), "alter table todos add column due integer;\n")
        .unwrap();
    let status = stdout(&dovy(root, &["db", "status"]));
    assert!(
        status.contains(" applied  migrations/0002_add_done.sql\n pending  migrations/0003_add_due_date.sql\n"),
        "{status}"
    );
    assert!(status.ends_with("table todos (id, title, done, due)\n"), "{status}");

    // An applied migration that changed is refused.
    std::fs::write(root.join("migrations/0001_create_todos.sql"), "create table todos (id integer primary key);\n")
        .unwrap();
    let migrate = dovy(root, &["db", "migrate"]);
    assert!(!migrate.status.success());
    assert!(
        stderr(&migrate).contains("migrations/0001_create_todos.sql changed after it was applied"),
        "{}",
        stderr(&migrate)
    );
    std::fs::write(root.join("migrations/0001_create_todos.sql"), PROJECT[1].1).unwrap();

    let queries = dovy(root, &["db", "queries"]);
    assert!(queries.status.success(), "{}", stderr(&queries));
    let out = stdout(&queries);
    assert!(out.starts_with("TodoRepo\n  find\n    select id, title, done from todos where id = ?\n"), "{out}");
    assert!(out.contains("  findByDoneFalse\n    select id, title, done from todos where done = false\n"), "{out}");
    assert!(out.contains("  titled\n    select id, title, done from todos where title like ? order by id\n"), "{out}");
}

#[test]
fn db_diff_writes_the_next_migration() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(root, PROJECT);
    assert_eq!(stdout(&dovy(root, &["db", "diff"])), "the migrations match the mapped types\n");

    let model = MAIN
        .replace(
            "value Todo(@Id(generated = true) id: Int, title: String, done: Bool)",
            "value Todo(@Id(generated = true) id: Int, @Renamed(\"title\") label: String, done: Bool, due: Int?, @Embedded owner: Owner, @ManyToMany(through = \"todo_tags\") tags: Rel<List<Tag>> = Rel())\n\nvalue Owner(name: String, email: String?)\n\n@Table(\"tags\")\nvalue Tag(@Id id: Int, label: String)",
        )
        .replace("import sql.{Crud}", "import sql.{Crud, Rel}");
    write_tree(root, &[("src/main.dovy", &model)]);
    let diff = dovy(root, &["db", "diff", "tags and owners"]);
    assert!(diff.status.success(), "{}", stderr(&diff));
    let written = std::fs::read_to_string(root.join("migrations/0003_tags_and_owners.sql")).unwrap();
    assert_eq!(
        written,
        "-- tags and owners\n\
         alter table todos rename column title to label;\n\
         alter table todos add column due integer;\n\
         alter table todos add column ownerName text;\n\
         alter table todos add column ownerEmail text;\n\
         create table todo_tags (todoId integer not null, tagId integer not null);\n\
         create index ix_todo_tags_todoid on todo_tags (todoId);\n\
         create index ix_todo_tags_tagid on todo_tags (tagId);\n\
         create table tags (id integer primary key, label text not null);\n\
         -- down\n\
         drop table tags;\n\
         drop index ix_todo_tags_tagid;\n\
         drop index ix_todo_tags_todoid;\n\
         drop table todo_tags;\n\
         alter table todos drop column ownerEmail;\n\
         alter table todos drop column ownerName;\n\
         alter table todos drop column due;\n\
         alter table todos rename column label to title;\n"
    );
    assert_eq!(stdout(&dovy(root, &["db", "diff"])), "the migrations match the mapped types\n");

    // In a dialect's own types: `--dialect`, or `[sql] dialect` in dovy.toml.
    std::fs::remove_file(root.join("migrations/0003_tags_and_owners.sql")).unwrap();
    let mysql = dovy(root, &["db", "diff", "for mysql", "--dialect", "mysql"]);
    assert!(mysql.status.success(), "{}", stderr(&mysql));
    let written = std::fs::read_to_string(root.join("migrations/0003_for_mysql.sql")).unwrap();
    assert!(written.contains("alter table todos add column due bigint;\n"), "{written}");
    assert!(written.contains("create table todo_tags (todoId bigint not null, tagId bigint not null);\n"), "{written}");
    assert!(written.contains("create table tags (id bigint primary key, label varchar(255) not null);\n"), "{written}");
    assert!(written.contains("drop index ix_todo_tags_tagid on todo_tags;\n"), "{written}");
    std::fs::remove_file(root.join("migrations/0003_for_mysql.sql")).unwrap();
    let bad = dovy(root, &["db", "diff", "--dialect", "oracle"]);
    assert!(!bad.status.success());
    assert!(stderr(&bad).contains("`oracle` is not a dialect"), "{}", stderr(&bad));
}

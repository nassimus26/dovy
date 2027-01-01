# Database schema versioning

Database schema versioning keeps the changes to your tables in numbered files, beside the code that needs them. Every database, from your laptop to production, gets the same changes in the same order, and you can see which ones it has. If you know Flyway or Liquibase, this is the same idea. In Dovy it is the `dovy db` commands, and the `migrate` package to run them on your database.

## Your first migration

A migration is one change to the schema. Describe a table as a type in `src/main.dovy`:

```kotlin dovy
// file: shop/src/main.dovy
import dovy.sql
import dovy.sql.{Crud}

@Table("todos")
value Todo(@Id(generated = true) pub id: Int, pub title: String, pub done: Bool = false)

@Repository
trait Todos : Crud<Todo, Int> {}

fun main() {
    print("ready")
}
```

`dovy db diff` compares your types with the migrations you have, and writes the next one for you to read and edit:

```text
shop$ dovy db diff create_todos
created migrations/0001_create_todos.sql
  create table todos (id integer primary key, title text not null, done boolean not null);
  -- down
  drop table todos;
```

The part after `-- down` undoes the change. Name your database to get its own column types, for example `--dialect postgres`. To write the SQL yourself, start an empty file with `dovy db new create_todos`.

Now check it and apply it. With no database given, Dovy only keeps a list of what is applied, so you can try the commands safely:

```text
shop$ dovy db migrate
applied migrations/0001_create_todos.sql
```

```text
shop$ dovy db status
 applied  migrations/0001_create_todos.sql

table todos (id, title, done)
```

## Changing a table

Never edit a migration that has been applied: add a new one. Add a field to the type, here `due`, and run `dovy db diff` again:

```kotlin dovy
// file: shop/src/main.dovy
import dovy.sql
import dovy.sql.{Crud}

@Table("todos")
value Todo(@Id(generated = true) pub id: Int, pub title: String, pub done: Bool = false, pub due: String? = null)

@Repository
trait Todos : Crud<Todo, Int> {}

fun main() {
    print("ready")
}
```

```text
shop$ dovy db diff add_due_dates
created migrations/0002_add_due_dates.sql
  alter table todos add column due text;
  -- down
  alter table todos drop column due;
```

## On your database

Add the `migrate` package and the driver of your database:

```bash
dovy add migrate
dovy add postgres    # or mysql, or sqlite
```

Then give the address of the database to the same commands:

```bash
dovy db migrate --url postgresql://ada@localhost/shop
dovy db status --url postgresql://ada@localhost/shop
```

The address starts with `postgresql://`, `mysql://`, `sqlite:` or `dovydb://`. You can leave it out when `config/app.toml` has it under `[datasource]`, as `url`. The database remembers its migrations in a table named `dovy_migrations`.

## The commands

| Command | What it does |
|---|---|
| `dovy db new NAME` | Creates the next numbered file |
| `dovy db diff NAME` | Writes the next migration from your `@Table` types |
| `dovy db migrate` | Applies the migrations that are not applied yet |
| `dovy db status` | Shows which migrations are applied and which are pending |
| `dovy db validate` | Fails if an applied migration was edited or removed |
| `dovy db undo` | Undoes the last migration with its `-- down` part |
| `dovy db baseline VERSION` | Takes a database you already have as being at that version |
| `dovy db repair` | Forgets failed runs, and accepts an edit you have reviewed |

## When your program starts

Your program can apply the migrations itself. If several copies start together, one applies them and the others wait:

```kotlin dovy no-run
import dovy.sqlite
import dovy.migrate.{Mode, schema}

fun main(): Result<Unit> {
    let db = sqlite.open("shop.db")?
    use session = db.schema(Mode.Migrate)?
    print("the schema is up to date")
    return Ok(())
}
```

In production you may prefer `Mode.Validate`: it changes nothing, and stops the program if the schema is not the one it expects.

## Going further

[Migrations](12-data-and-repositories.md#migrations) in the data guide has the rest: migrations written in Dovy, views applied again when they change, one file per database, conditions, and the documents of Dovy-DB.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.

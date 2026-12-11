# Data: repositories, SQL and Dovy-DB

Dovy talks to databases through the `sql` package and repositories that the compiler writes from your types. The same code runs on PostgreSQL, MySQL, SQLite, the in-memory database used by tests, and Dovy-DB, the database written in Dovy. Every complete program on this page is part of the compiler's test suite.

## Connecting

```kotlin dovy preview
import sql
import postgres

let db = postgres.connect(postgres.Config(host = "localhost", database = "shop", user = "app", password = secret))?
let local = sqlite.open("shop.db")?          // with `import sqlite`
let test = sql.memory()                 // in memory, for tests
```

The drivers live in `db-drivers/` (`postgres`, `mysql`, `sqlite`, `mongo`) and are added as dependencies, so a program carries only the ones it uses. A `Database` holds a pool of connections and is safe to use from many fibers.

## Repositories

A `@Repository` trait that extends `Crud<T, K>` gets a generated class with `insert`, `find`, `get`, `all`, `update`, `save`, `delete` and `count`. `@Query` methods run the SQL they carry, with `?` or `:name` parameters checked against the method's parameters. Other methods are derived from their names, as in `findTop2ByPriorityOrderByIdDesc`, `countByDone` or `existsByTitleStartingWith`, and the compiler rejects a name that does not match the type's fields.

```kotlin dovy
import sql
import sql.{Crud, Migration}

enum Priority {
    Low
    High
}

@Table("todos")
value Todo(@Id(generated = true) pub id: Int, pub title: String, pub done: Bool = false, pub priority: Priority = Priority.Low, pub due: String? = null)

value TodoTitle(pub id: Int, pub title: String)

@Repository
trait TodoRepo : Crud<Todo, Int> {
    @Query("select * from todos where done = ? order by id desc limit ?")
    fun byStatus(done: Bool, limit: Int): Result<List<Todo>>

    @Query("update todos set done = true where id = :id")
    fun complete(id: Int): Result<Unit>

    fun findByTitle(title: String): Result<Todo?>
    fun getByTitle(title: String): Result<Todo>
    fun findByDoneFalseOrderByTitleDesc(): Result<List<Todo>>
    fun findByTitleContainingIgnoreCase(part: String): Result<List<TodoTitle>>
    fun findTop2ByPriorityOrderByIdDesc(priority: Priority): Result<List<Todo>>
    fun findFirstByDoneTrueOrderById(): Result<Todo?>
    fun findByIdBetweenAndDueIsNull(lo: Int, hi: Int): Result<List<Todo>>
    fun findByIdIn(ids: List<Int>): Result<List<Todo>>
    fun countByDone(done: Bool): Result<Int>
    fun existsByTitleStartingWith(prefix: String): Result<Bool>
    fun deleteByDoneTrue(): Result<Int>
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table todos (id integer primary key, title text not null, done boolean not null default false, priority text not null, due text)")])?
    let repo: any TodoRepo = TodoRepoImpl(db)
    let a = repo.insert(Todo(0, "Buy milk"))?
    print(a)
    repo.insertAll([Todo(0, "Write 100% of the spec", priority = Priority.High), Todo(0, "walk", due = "today"), Todo(0, "Call mum", true)])?
    print(repo.count()?)
    print(repo.find(2)?)
    print(repo.find(9)?)
    print(repo.get(9))
    print((repo.all()?).map { it.title })
    repo.update(Todo(3, "Walk the dog", due = "today"))?
    print(repo.update(Todo(30, "nobody")))
    print(repo.save(Todo(0, "saved new"))?)
    repo.complete(1)?
    print((repo.byStatus(true, 5)?).map { it.id })
    print(repo.findByTitle("walk")?)
    print((repo.findByTitle("Walk the dog")?)?.id)
    print(repo.getByTitle("nope"))
    print((repo.findByDoneFalseOrderByTitleDesc()?).map { it.title })
    print(repo.findByTitleContainingIgnoreCase("100%")?)
    print((repo.findByTitleContainingIgnoreCase("L")?).map { it.id })
    print((repo.findTop2ByPriorityOrderByIdDesc(Priority.Low)?).map { it.id })
    print((repo.findFirstByDoneTrueOrderById()?)?.title)
    print((repo.findByIdBetweenAndDueIsNull(2, 4)?).map { it.id })
    print((repo.findByIdIn([1, 3, 7])?).map { it.id })
    print(repo.countByDone(true)?)
    print(repo.existsByTitleStartingWith("Wal")?)
    print(repo.existsByTitleStartingWith("wal_")?)
    print(repo.deleteByDoneTrue()?)
    print(repo.delete(2)?)
    print(repo.delete(2)?)
    print(repo.exists(3)?)
    print(repo.deleteAll([3, 5])?)
    print(repo.count()?)
    return Ok(())
}
```

```text
Todo(id=1, title=Buy milk, done=false, priority=Low, due=null)
4
Todo(id=2, title=Write 100% of the spec, done=false, priority=High, due=null)
null
Err(no row)
[Buy milk, Write 100% of the spec, walk, Call mum]
Err(no row of `todos` has the key 30)
Todo(id=5, title=saved new, done=false, priority=Low, due=null)
[4, 1]
null
3
Err(no row)
[saved new, Write 100% of the spec, Walk the dog]
[TodoTitle(id=2, title=Write 100% of the spec)]
[1, 3, 4]
[5, 4]
Buy milk
[2, 4]
[1, 3]
2
true
false
2
true
false
true
2
0
```

`dovy db queries` lists every repository method with the SQL it runs.

## Typed queries

`query()` builds a query from lambdas that are never run: the compiler reads each one and writes its SQL, fields becoming columns and outside values becoming parameters. A typo in a field is a compile error, not a run-time SQL error.

```kotlin dovy preview
let city = "London"
let limit = 100
let q = customers.query()
    .filter { it.address.city == city and it.credit > limit - 10 * 2 }
    .orderBy { it.name }
print(q.text())
// select id, name, addressStreet, addressCity, vip, credit, nickname from customers
//   where (((customers.addressCity = ?) and (customers.credit > ?))) order by customers.name
print((q.list()?).map { it.name })
```

Relations are declared on fields: `@HasMany(by = "customerId") orders: Rel<List<Order>>`, `@HasOne`, `@BelongsTo`, `@ManyToMany` and `@Embedded`. Which relations a query loads is tracked by the type checker, so reading a relation that was not loaded is a compile error.

## Transactions

`@Transactional` on a method commits when it returns `Ok` and rolls back on `Err`. A transactional method called inside another joins it; `Propagation.Nested` makes a savepoint, `readOnly = true` refuses writes, and `Propagation.Mandatory` requires a transaction around it.

```kotlin dovy
import sql
import sql.{Migration, DbError, DbErrorKind}

class Bank(db: sql.Database) {
    @Transactional
    pub fun transfer(from: Int, to: Int, amount: Int): Result<Unit> {
        db.execute("update accounts set balance = balance - ? where id = ?", [sql.toValue(amount), sql.toValue(from)])?
        let left = sql.number(db, "select balance from accounts where id = ?", [sql.toValue(from)])?
        if left < 0 {
            return Err(DbError(DbErrorKind.Constraint, "not enough money"))
        }
        db.execute("update accounts set balance = balance + ? where id = ?", [sql.toValue(amount), sql.toValue(to)])?
        return Ok(())
    }

    @Transactional
    pub fun both(a: Int, b: Int): Result<Unit> {
        transfer(1, 2, a)?
        let r = bonus(b)
        print("bonus: $r")
        return Ok(())
    }

    @Transactional(propagation = Propagation.Nested)
    pub fun bonus(n: Int): Result<Unit> {
        db.execute("update accounts set balance = balance + ? where id = 2", [sql.toValue(n)])?
        if n > 100 {
            return Err(DbError(DbErrorKind.Constraint, "bonus too big"))
        }
        return Ok(())
    }

    @Transactional(readOnly = true)
    pub fun sneaky(): Result<Unit> {
        db.execute("update accounts set balance = 0", [])?
        return Ok(())
    }

    @Transactional(propagation = Propagation.Mandatory)
    pub fun inside(): Result<Int> = Ok(1)

    pub fun balances(): Result<List<Int>> {
        var out: List<Int> = []
        for i in [1, 2] {
            out.add(sql.number(db, "select balance from accounts where id = ?", [sql.toValue(i)])?)
        }
        return Ok(out)
    }
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table accounts (id integer primary key, balance integer); insert into accounts (id, balance) values (1, 100), (2, 0)")])?
    let bank = Bank(db)
    print(bank.transfer(1, 2, 30))
    print(bank.balances()?)
    print(bank.transfer(1, 2, 500))
    print(bank.balances()?)
    print(bank.both(10, 500))
    print(bank.balances()?)
    print(bank.both(10, 5))
    print(bank.balances()?)
    print(bank.sneaky())
    print(bank.inside())
    print(db.inTransaction)
    return Ok(())
}
```

```text
Ok(())
[70, 30]
Err(not enough money)
[70, 30]
bonus: Err(bonus too big)
Ok(())
[60, 40]
bonus: Ok(())
Ok(())
[50, 55]
Err(a write in a read-only transaction: update accounts set balance = 0)
Err(a `Mandatory` transactional method was called outside a transaction)
false
```

## Migrations

Schema changes are SQL files under `migrations/`, applied in order and recorded in a ledger.

| Command | What it does |
|---|---|
| `dovy db new add_orders` | Creates the next file, `migrations/NNNN_add_orders.sql` |
| `dovy db migrate` | Checks the migrations and applies the pending ones |
| `dovy db status` | Shows each migration, applied or pending, and the schema they build |
| `dovy db diff` | Writes the next migration, for what the mapped types have that the migrations do not |
| `dovy db queries` | Lists every repository method with the SQL it runs |

In a program, `db.apply(migrations)` applies them at startup.

## Dovy-DB

Dovy-DB is a database written in Dovy. One core holds the data models as modules compiled in only when used: relational tables (row and columnar), documents and key-value, vectors, geospatial, graphs and time series, all under one transaction model with serializable isolation. It runs embedded in a program or as a server that speaks the PostgreSQL protocol, so `psql` and every PostgreSQL driver can use it. It has hot and incremental backups with point-in-time recovery, encryption per database, table or field, and Raft-replicated ranges across a cluster.

Its own documentation is in [db/docs](../db/docs/README.md): getting started, data models, transactions, storage format, replication, clusters and operations.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.

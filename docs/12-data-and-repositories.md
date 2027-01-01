# Data: repositories, SQL and Dovy-DB

Dovy talks to databases through the `sql` package and repositories that the compiler writes from your types. The same code runs on PostgreSQL, MySQL, SQLite, the in-memory database used by tests, and Dovy-DB, the database written in Dovy. Every complete program on this page is part of the compiler's test suite.

## Choosing an approach

| You need | Use | Checked at compile time |
|---|---|---|
| Create, read, update and delete records of a type | A `@Repository` trait extending `Crud<T, K>` | The type's mapping, derived method names |
| Filters, sorting and paging built in code | `query()` with lambdas | Field names and types; the SQL is generated |
| A query only SQL expresses well (window functions, CTEs, reports) | `@Query("...")` on a repository method, or `db.query(sql, params)` | Parameters against the method's parameters |
| Several statements that succeed or fail together | `@Transactional` methods, or `db.transaction { }` | Propagation rules |
| A database inside the program, or one you run as a server | Dovy-DB, embedded or over the PostgreSQL protocol | Its SQL and its key-value API |
| Data that pushes its changes to the program | Dovy-DB's reactive API: watches and live queries | |

All of them take parameters apart from the SQL text, so input never becomes SQL ([Security](17-security.md#threats-and-what-stops-them)).

## Connecting

```kotlin dovy preview
import dovy.sql
import dovy.postgres

let db = postgres.connect(postgres.Config(host = "localhost", database = "shop", user = "app", password = secret))?
let local = sqlite.open("shop.db")?          // with `import dovy.sqlite`
let test = sql.memory()                 // in memory, for tests
```

The drivers live in `src/packages/drivers/` (`postgres`, `mysql`, `sqlite`, `mongo`) and are added as dependencies, so a program carries only the ones it uses. A `Database` holds a pool of connections and is safe to use from many fibers.

## Repositories

A `@Repository` trait that extends `Crud<T, K>` gets a generated class with `insert`, `find`, `get`, `all`, `update`, `save`, `delete` and `count`. `@Query` methods run the SQL they carry, with `?` or `:name` parameters checked against the method's parameters. Other methods are derived from their names, as in `findTop2ByPriorityOrderByIdDesc`, `countByDone` or `existsByTitleStartingWith`, and the compiler rejects a name that does not match the type's fields.

```kotlin dovy
import dovy.sql
import dovy.sql.{Crud, Migration}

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

A complete program, with relations turned into `exists` clauses:

```kotlin dovy
import dovy.sql
import dovy.sql.{Crud, Migration, Rel}

value Address(street: String, city: String)

@Table("customers")
value Customer(
    @Id id: Int,
    name: String,
    @Embedded address: Address,
    vip: Bool,
    credit: Int,
    nickname: String? = null,
    @HasMany(by = "customerId") orders: Rel<List<Order>> = Rel(),
)

@Table("orders")
value Order(@Id id: Int, customerId: Int, total: Int)

@Repository
trait CustomerRepo : Crud<Customer, Int> {
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table customers (id integer primary key, name text, addressStreet text, addressCity text, vip boolean, credit integer, nickname text); create table orders (id integer primary key, customerId integer, total integer)")])?
    let customers: any CustomerRepo = CustomerRepoImpl(db)
    customers.insertAll([
        Customer(1, "Ada", Address("1 Lovelace Way", "London"), true, 300, "countess"),
        Customer(2, "Grace", Address("2 Hopper St", "Arlington"), false, 120),
        Customer(3, "Alan", Address("3 Turing Rd", "London"), false, 80),
        Customer(4, "Edsger", Address("4 Dijkstra Ln", "Austin"), true, 50, "50%_off"),
    ])?
    db.execute("insert into orders (id, customerId, total) values (1, 1, 10), (2, 1, 20), (3, 3, 5)")?

    let city = "London"
    let limit = 100
    let q = customers.query()
        .filter { it.address.city == city and it.credit > limit - 10 * 2 }
        .orderBy { it.name }
    print(q.text())
    print((q.list()?).map { it.name })

    // Several filters all hold; `or`, `not`, null checks and arithmetic.
    let some = customers.query()
        .filter { it.vip or it.credit * 2 >= 240 }
        .filter { not (it.nickname == null) }
        .orderByDescending { it.credit }
    print(some.text())
    print((some.list()?).map { it.name })

    // String matching: the word is a pattern parameter, its `%` and `_`
    // matched as themselves.
    let word = "Hopper"
    print((customers.query().filter { it.address.street.contains(word) }.list()?).map { it.name })
    print((customers.query().filter { it.name.startsWith("A") }.orderBy { it.id }.list()?).map { it.name })
    print((customers.query().filter { it.name.lower().endsWith("ce") }.list()?).map { it.name })

    // `in` a list from outside, limits, the first row, counts.
    let ids = [2, 3, 4]
    let picked = customers.query().filter { ids.contains(it.id) }.orderBy { it.credit }
    print((picked.limit(2).list()?).map { it.name })
    print((picked.offset(1).limit(1).first()?)?.name ?? "none")
    print("${picked.count()?} picked, any in Paris: ${customers.query().filter { it.address.city == "Paris" }.exists()?}")

    // A relation inside the lambda is an `exists` over the related rows:
    // customers with an order over the limit, and those whose orders all
    // stay under it (no orders at all included).
    let small = 15
    let big = customers.query().filter { it.orders.any { o -> o.total > small } }
    print(big.text())
    print((big.list()?).map { it.name })
    let modest = customers.query().filter { it.orders.all { o -> o.total <= small } and it.credit > 60 }.orderBy { it.id }
    print((modest.list()?).map { it.name })

    // Relations named by `load` are read for every row at once.
    let withOrders = customers.query().filter { it.address.city == city }.orderBy { it.id }.load("orders").list()?
    for c in withOrders {
        print("${c.name}: ${c.orders.map { it.total }}")
    }
    return Ok(())
}
```

```text
select id, name, addressStreet, addressCity, vip, credit, nickname from customers where (((customers.addressCity = ?) and (customers.credit > ?))) order by customers.name
[Ada]
select id, name, addressStreet, addressCity, vip, credit, nickname from customers where ((customers.vip or ((customers.credit * ?) >= ?))) and (not (customers.nickname is null)) order by customers.credit desc
[Ada, Edsger]
[Grace]
[Ada, Alan]
[Grace]
[Edsger, Alan]
Alan
3 picked, any in Paris: false
select id, name, addressStreet, addressCity, vip, credit, nickname from customers where (exists (select 1 from orders where orders.customerId = customers.id and ((orders.total > ?))))
[Ada]
[Grace, Alan]
Ada: [10, 20]
Alan: [5]
```

Relations are declared on fields: `@HasMany(by = "customerId") orders: Rel<List<Order>>`, `@HasOne`, `@BelongsTo`, `@ManyToMany` and `@Embedded`. Which relations a query loads is tracked by the type checker, so reading a relation that was not loaded is a compile error.

A key of several columns is an `@Embedded` value marked `@Id`: `@Id @Embedded key: LineKey` makes `Crud<OrderLine, LineKey>` read and write by every column of `LineKey`. A relation to such a row names in `by` an `@Embedded` field of the key's type on the side holding the other's key: the line has `@HasMany(by = "line") notes: Rel<List<LineNote>>`, the note `@Embedded line: LineKey` and `@BelongsTo(by = "line") owner: Rel<OrderLine>`, and both load in one query.

## Paging and streaming

`Paging(page, size)` reads one page; a derived query can return a `Slice` (a page and whether there is a next one) or a `PageOf` (with the total count, which costs a `count` query). A `Sort` is checked against the row type when it runs, so a client-supplied sort field that does not exist is an error, not SQL. For large results, a `RowStream` reads rows in batches instead of holding them all:

```kotlin dovy
import dovy.sql
import dovy.sql.{Migration, Page, Paging, Slice, PageOf, Sort, RowStream}

@Table("products")
value Product(@Id id: Int, name: String, price: Int, active: Bool)

value Named(id: Int, name: String)

@Repository
trait ProductRepo : Paging<Product, Int> {
    fun findByActiveTrue(page: Page): Result<Slice<Product>>

    fun findByPriceGreaterThan(price: Int, page: Page, sort: Sort): Result<PageOf<Product>>

    fun findByNameStartingWith(prefix: String, sort: Sort): Result<List<Product>>

    fun streamByActiveTrueOrderByPriceDesc(): RowStream<Product>

    fun streamAllOrderById(): RowStream<Named>

    @Query("select id, name, price, active from products where price < ? order by id")
    fun cheap(limit: Int): RowStream<Product>
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table products (id integer primary key, name text, price integer, active boolean)")])?
    let repo: any ProductRepo = ProductRepoImpl(db)
    for i in 1..<8 {
        repo.insert(Product(i, "item$i", i * 10 % 45, i % 3 != 0))?
    }
    let p0 = repo.page(Page(0, 3))?
    print("${p0.items.map { it.id }} of ${p0.total}, ${p0.pages} pages, more: ${p0.hasNext}")
    let p2 = repo.page(Page(2, 3))?
    print("${p2.items.map { it.id }} more: ${p2.hasNext}")
    let s = repo.pageSorted(Page.first(4), Sort.by("price").desc().thenBy("id"))?
    print(s.items.map { "${it.id}:${it.price}" })
    print((repo.allSorted(Sort.by("name").desc())?).map { it.name })
    print(repo.allSorted(Sort.by("colour")))
    var slice = repo.findByActiveTrue(Page(0, 2))?
    while true {
        print("slice ${slice.page.number}: ${slice.items.map { it.id }}")
        if not slice.hasNext {
            break
        }
        slice = repo.findByActiveTrue(slice.page.next)?
    }
    let big = repo.findByPriceGreaterThan(15, Page(0, 2), Sort.by("price"))?
    print("${big.items.map { it.price }} of ${big.total}")
    print((repo.findByNameStartingWith("item", Sort.by("price").desc())?).map { it.id })
    let st = repo.streamByActiveTrueOrderByPriceDesc()
    while true {
        let x = st.next()?
        if x == null {
            break
        }
        let p: Product = x
        print("stream ${p.id} ${p.price}")
    }
    print((repo.streamAllOrderById().collect()?).map { it.name })
    print((repo.cheap(25).collect()?).count)
    return Ok(())
}
```

```text
[1, 2, 3] of 7, 3 pages, more: true
[7] more: false
[4:40, 3:30, 7:25, 2:20]
[item7, item6, item5, item4, item3, item2, item1]
Err(`Product` has no field `colour` to sort by)
slice 0: [1, 2]
slice 1: [4, 5]
slice 2: [7]
[20, 25] of 4
[4, 3, 7, 2, 6, 1, 5]
stream 4 40
stream 7 25
stream 2 20
stream 1 10
stream 5 5
[item1, item2, item3, item4, item5, item6, item7]
4
```

## Relations and optimistic locking

`Rel<T>` fields are loaded in batches (one query per relation, never one per row) by `@Load` paths on a repository method or by `load(x, path)`, and `@Loaded` on a parameter says which relations a function needs, checked at compile time. A `@Version` field makes `update` refuse a row that someone else changed since it was read:

```kotlin dovy
import dovy.sql
import dovy.sql.{Crud, Migration, Rel}

@Table("customers")
value Customer(
    @Id(generated = true) id: Int,
    name: String,
    @HasMany(by = "customerId") orders: Rel<List<Order>> = Rel(),
    @HasOne(by = "customerId") profile: Rel<Profile?> = Rel(),
)

@Table("profiles")
value Profile(@Id id: Int, customerId: Int, bio: String)

@Table("orders")
value Order(
    @Id id: Int,
    customerId: Int,
    total: Int,
    @Version version: Int = 0,
    @BelongsTo(by = "customerId") customer: Rel<Customer> = Rel(),
    @HasMany(by = "orderId") lines: Rel<List<OrderLine>> = Rel(),
)

@Table("lines")
value OrderLine(@Id id: Int, orderId: Int, item: String)

@Repository
trait CustomerRepo : Crud<Customer, Int> {
    @Load("orders.lines", "profile")
    fun getWithOrdersById(id: Int): Result<Customer>

    @Load("orders")
    fun findByNameStartingWith(prefix: String): Result<List<Customer>>
}

@Repository
trait OrderRepo : Crud<Order, Int> {
    @Load("customer")
    fun findByTotalGreaterThan(total: Int): Result<List<Order>>
}

fun invoiceTotal(@Loaded("orders") c: Customer): Int {
    var sum = 0
    for o in c.orders {
        sum += o.total
    }
    return sum
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table customers (id integer primary key, name text not null); create table profiles (id integer primary key, customerId integer, bio text); create table orders (id integer primary key, customerId integer, total integer, version integer); create table lines (id integer primary key, orderId integer, item text)")])?
    let customers: any CustomerRepo = CustomerRepoImpl(db)
    let orders: any OrderRepo = OrderRepoImpl(db)
    let ada = customers.insert(Customer(0, "Ada"))?
    let bob = customers.insert(Customer(0, "Bob"))?
    orders.insertAll([Order(1, ada.id, 30), Order(2, ada.id, 12), Order(3, bob.id, 7)])?
    db.execute("insert into lines (orderId, item) values (1, 'pen'), (1, 'ink'), (3, 'cup')")?
    db.execute("insert into profiles (customerId, bio) values (1, 'mathematician')")?
    let c = customers.getWithOrdersById(ada.id)?
    print("${c.name}: ${c.orders.count} orders, total ${invoiceTotal(c)}, profile ${c.profile?.bio}")
    for o in c.orders {
        print("  order ${o.id}: ${o.lines.map { it.item }}")
    }
    for x in customers.findByNameStartingWith("B")? {
        print("${x.name} ${x.orders.map { it.total }} ${x.profile.isLoaded}")
    }
    for o in orders.findByTotalGreaterThan(10)? {
        print("order ${o.id} of ${o.customer.name}")
    }
    let plain = customers.get(bob.id)?
    print(plain.orders.isLoaded)
    let loaded = customers.load(plain, "orders.lines")?
    print(loaded.orders[0].lines.map { it.item })
    print(customers.load(plain, "friends"))
    let o1 = orders.get(1)?
    orders.update(o1)?
    print((orders.get(1)?).version)
    print(orders.update(o1))
    return Ok(())
}
```

```text
Ada: 2 orders, total 42, profile mathematician
  order 1: [pen, ink]
  order 2: []
Bob [7] false
order 1 of Ada
order 2 of Ada
false
[cup]
Err(`Customer` has no relation `friends`)
1
Err(the row of `orders` with the key 1 was changed since it was read)
```

## Versions, timestamps, soft deletes and tenants

The features other ORMs grew one by one are annotations on the row type, and each one only changes the SQL the repository writes, which `dovy db queries` shows:

- `@Version` (an `Int`) makes `update` and `save` refuse a row that changed since it was read (`Err(Conflict)`), and `save` returns the row with its new version. `remove(x)` deletes the row as it was read, with the same check.
- `@CreatedAt` and `@UpdatedAt` (`Instant`) are written by `insert` and by every update; `@CreatedBy` and `@UpdatedBy` take the user given to `db.asAuditor(user) { ... }`.
- An `Instant` is written as its nanoseconds since 1970. It is read from a `bigint` column, and from the text a time column gives back, so a row read from a `timestamptz` column of Dovy-DB or PostgreSQL has its time. The `postgres` and `mysql` drivers write it to a time column (`timestamptz`, `timestamp`, `datetime`) as a time in UTC, to the microsecond; MariaDB does not say which parameters are times, so declare the column `bigint` there, as wherever the nanoseconds matter.
- A method marked `@BeforeInsert`, `@BeforeUpdate` or `@BeforeWrite` returns the row to write, so normalizing or refusing a row is ordinary code (`internal`, so the generated class can call it).
- `@SoftDelete` with a `@DeletedAt` field makes `delete` mark the row, every generated read skip it, and adds `restore`, `purge` and `allDeleted`.
- `sql.openTransaction.require()` is the database whose transaction is open around the caller, for a function that writes without being given one; marked `@Requires(sql.openTransaction)`, it compiles only when called inside `db.transaction { }` or a `@Transactional` method. A task started inside is not in the transaction.
- `@TenantId` keeps every generated query to the tenant of `db.forTenant(t) { ... }`; with no tenant in context, the repository refuses to run. Relations and `history(id)` keep to the tenant too.

```kotlin dovy
import dovy.sql
import dovy.sql.{Crud, Migration}
import dovy.time.{Instant}

@Table("accounts")
@SoftDelete
value Account(
    @Id id: Int,
    owner: String,
    balance: Int,
    @Version version: Int = 0,
    @CreatedAt createdAt: Instant = Instant(0),
    @UpdatedAt updatedAt: Instant = Instant(0),
    @UpdatedBy updatedBy: String? = null,
    @DeletedAt deletedAt: Instant? = null,
) {
    @BeforeWrite
    internal fun trimmed(): Account = self.copy(owner = owner.trim())
}

@Repository
trait AccountRepo : Crud<Account, Int> {
    fun findByOwnerStartingWith(prefix: String): Result<List<Account>>
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table accounts (id integer primary key, owner text, balance integer, version integer, createdAt integer, updatedAt integer, updatedBy text, deletedAt integer)")])?
    let accounts: any AccountRepo = AccountRepoImpl(db)
    let a = accounts.insert(Account(1, " Ada ", 10))?
    let b = db.asAuditor("bob") { accounts.save(a.copy(balance = 25)) }?
    print("'${b.owner}' v${b.version} by ${b.updatedBy}")
    print(accounts.update(a.copy(balance = 99)))
    print(accounts.remove(a))
    print(accounts.delete(1)?)
    print("${accounts.count()?} ${(accounts.allDeleted()?).map { it.owner }}")
    print(accounts.restore(1)?)
    print((accounts.findByOwnerStartingWith("A")?).map { "${it.owner} ${it.balance}" })
    return Ok(())
}
```

```text
'Ada' v1 by bob
Err(the row of `accounts` with the key 1 was changed since it was read)
Err(the row of `accounts` with the key 1 was changed since it was read)
true
0 [Ada]
true
[Ada 25]
```

## Bulk writes, aggregates and keyset pages

A typed query can change or delete every row it selects in one statement, with `set { field }.to { value }` read into SQL like `filter`, bumping `@Version` and setting `@UpdatedAt`; `sum`, `sumInt`, `avg`, `min` and `max` aggregate a column; and `after { key }` reads the rows after a key in the query's order, a page that costs the same however deep it is:

```kotlin dovy
import dovy.sql
import dovy.sql.{Crud, Migration}

@Table("items")
value Item(@Id id: Int, name: String, price: Int, stock: Int, @Version version: Int = 0)

@Repository
trait ItemRepo : Crud<Item, Int> {
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table items (id integer primary key, name text, price integer, stock integer, version integer)")])?
    let items: any ItemRepo = ItemRepoImpl(db)
    items.insertAll([Item(1, "pen", 3, 0), Item(2, "ink", 8, 5), Item(3, "pad", 5, 0), Item(4, "cap", 2, 9)])?
    let limit = 4
    print(items.query().filter { it.price > limit }.set { it.price }.to { it.price + 1 }.update()?)
    print(items.query().filter { it.stock == 0 }.delete()?)
    print("${items.query().sumInt { it.stock }?} ${items.query().avg { it.price }?} ${items.query().max { it.price }?}")
    let last = 2
    print((items.query().orderBy { it.id }.after { last }.limit(10).list()?).map { "${it.name} v${it.version}" })
    return Ok(())
}
```

```text
2
2
14 5.5 9
[cap v0]
```

## Converters, encrypted columns, history and caching

A field of a type the driver does not know is stored through a converter: a type that implements `sql.ColumnType` says which column value it is (`toColumn`) and how to read it back (`fromColumn`); `@AsJson` stores a value as JSON text and `@Separated(";")` a list of strings as one text. `@Encrypted` stores a `String` sealed with AES-256-GCM under the key given to `sql.encryptWith`: at random by default, or `deterministic = true` so equal values are stored equal and a derived query can still find one by equality, its parameter sealed for it. Comparing a random one, or a deterministic one with `Containing` or `IgnoreCase`, is a compile error. Typed queries follow the same rule: `filter { it.email == address }` compares the sealed value, and `it.email.startsWith(...)` does not compile.

```kotlin dovy
import dovy.sql
import dovy.sql.{Crud, Migration, SqlValue, DbError, DbErrorKind}

value Money(cents: Int, currency: String) : sql.ColumnType {
    fun toColumn(): SqlValue = SqlValue.Text("$cents $currency")

    static fun fromColumn(v: SqlValue): Result<Money, DbError> {
        let text: String = sql.fromValue(v, "price")?
        let parts = text.split(" ")
        let cents = parts[0].toInt() ?? return Err(DbError(DbErrorKind.Mapping, "not an amount: $text"))
        return Ok(Money(cents, parts[1]))
    }
}

@Derive(Json)
value Prefs(theme: String, digest: Bool)

@Table("customers")
value Customer(
    @Id id: Int,
    price: Money,
    @AsJson prefs: Prefs,
    @Separated(";") tags: List<String>,
    @Encrypted(deterministic = true) email: String,
    @Encrypted notes: String?,
)

@Repository
trait CustomerRepo : Crud<Customer, Int> {
    fun findByEmail(email: String): Result<Customer?>
}

fun main(): Result<Unit> {
    sql.encryptWith(Bytes.zeros(32))?          // in a real program, a secret from the configuration
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table customers (id integer primary key, price text, prefs text, tags text, email text, notes text)")])?
    let customers: any CustomerRepo = CustomerRepoImpl(db)
    customers.insert(Customer(1, Money(1250, "EUR"), Prefs("dark", true), ["vip", "eu"], "ada@example.org", "pays late"))?
    let raw = db.query("select price, prefs, tags, email from customers")?
    print("${raw.rows[0][0].show()} ${raw.rows[0][1].show()} ${raw.rows[0][2].show()}")
    print(raw.rows[0][3].show().startsWith("'enc:"))
    let found = customers.findByEmail("ada@example.org")?
    print(found)
    return Ok(())
}
```

```text
'1250 EUR' '{"theme":"dark","digest":true}' 'vip;eu'
true
Customer(id=1, price=Money(cents=1250, currency=EUR), prefs=Prefs(theme=dark, digest=true), tags=[vip, eu], email=ada@example.org, notes=pays late)
```

`@History` keeps every version of a row in `<table>_history`, which a migration creates with the row's columns and `validFrom`, `validTo` and `changedBy`. Every write through the database records the versions, bulk ones included, in the transaction that made them; `history(id)` lists them and `asOf(time)` is a typed query over the rows as they were:

```kotlin dovy
import dovy.sql
import dovy.sql.{Crud, Migration}
import dovy.time.{Instant}

@Table("prices")
@History
value Price(@Id id: Int, item: String, cents: Int, @Version version: Int = 0)

@Repository
trait PriceRepo : Crud<Price, Int> {
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table prices (id integer primary key, item text, cents integer, version integer); create table prices_history (id integer, item text, cents integer, version integer, validFrom integer, validTo integer, changedBy text)")])?
    let prices: any PriceRepo = PriceRepoImpl(db)
    let clock = TestClock()
    return clock.run<Result<Unit>> { repriced(db, prices, clock) }
}

fun repriced(db: sql.Database, prices: any PriceRepo, clock: TestClock): Result<Unit> {
    let pen = db.asAuditor("ada") { prices.insert(Price(1, "pen", 100)) }?
    clock.advance(Duration(1_000_000_000))
    let before = Instant.now()
    clock.advance(Duration(1_000_000_000))
    db.asAuditor("bob") { prices.save(pen.copy(cents = 120)) }?
    for v in prices.history(1)? {
        print("${v.row.cents} by ${v.changedBy}, still ${v.validTo == null}")
    }
    let old = prices.asOf(before).filter { it.item == "pen" }.list()?
    print(old.map { it.cents })
    return Ok(())
}
```

```text
100 by ada, still false
120 by bob, still true
[100]
```

On Dovy-DB there is no `<table>_history` to create: the database keeps the row versions itself (`alter table prices set history = on`, which the repository runs on first use), and `history` and `asOf` read them with `for system_time`. The auditor is kept with each commit, so `changedBy` reads the same ([Dovy-DB's history](../products/db/docs/history.md)).

`@CachedRows(ttl = 10min)` keeps the rows read by key in the database's cache (`queries = true` caches every read of the table); a write through the database drops them, and a read inside a transaction never fills the cache. With `store = "rates"` the rows go to the `cache.CacheStore` registered under that name with `cache.useStore`, such as a Dovy-Cache cluster, shared by every process of the service. `sql.routed(primary, replicas)` sends writes to the primary and reads to a replica, except just after a write (`stickiness`, one second by default), and runs `readOnly` transactions on a replica:

```kotlin dovy
import dovy.sql
import dovy.sql.{Crud, Migration, MemoryDriver}

@Table("rates")
@CachedRows(ttl = 10min)
value Rate(@Id id: Int, code: String, value: Int)

@Repository
trait RateRepo : Crud<Rate, Int> {
}

fun read(rates: any RateRepo): Result<Int> {
    let r = rates.get(1)?
    return Ok(r.value)
}

fun main(): Result<Unit> {
    let primary = MemoryDriver()
    let replica = MemoryDriver()
    for d in [sql.Database(primary), sql.Database(replica)] {
        d.apply([Migration("0001.sql", "create table rates (id integer primary key, code text, value integer)")])?
    }
    sql.Database(replica).execute("insert into rates (id, code, value) values (1, 'EUR', 7)")?
    let db = sql.routed(primary, [replica])
    let rates: any RateRepo = RateRepoImpl(db)
    let clock = TestClock()
    return clock.run<Result<Unit>> {
        rates.insert(Rate(1, "EUR", 9))?          // to the primary
        print(read(rates)?)                       // just written: the primary
        clock.advance(Duration(2_000_000_000))
        print(read(rates)?)                       // cached: no query at all
        clock.advance(Duration(11 * 60 * 1_000_000_000))
        print(read(rates)?)                       // the cache expired: a replica
        Ok(())
    }
}
```

```text
9
9
7
```

## Mapping to DTOs

A `@Mapper` trait does what MapStruct does in Java, at compile time: each method without a body copies its source into its result, field by field, with `@Map` rules for renamed fields (`"customerName = customer.name"`) and computed ones (`"lineCount = countLines()"`), the mapper's own methods for nested values, lists and sets, enums mapped by variant name, and `@Ignore` for fields left to their defaults. A field nothing gives is a compile error naming it, so a field added to the result cannot be forgotten. A `@Target` parameter is the value to update: the result is its copy with the other parameters' fields.

```kotlin dovy
@Mapper
trait OrderMapper {
    @Map("customerName = customer.name", "lineCount = countLines()")
    @Ignore("note")
    fun toDto(o: Order): OrderDto

    @Map("label = describe()")
    fun toLine(l: Line): LineDto

    fun applied(p: Patch, @Target o: Order): Order

    fun countLines(o: Order): Int = o.lines.count

    fun describe(l: Line): String = "${l.qty} x ${l.item}"
}

value Customer(name: String, email: String)

value Line(item: String, qty: Int)

value Order(id: Int, customer: Customer, lines: List<Line>, note: String)

value LineDto(item: String, qty: Int, label: String = "")

value OrderDto(id: Int, customerName: String, lines: List<LineDto>, lineCount: Int, note: String = "none")

value Patch(note: String)

fun main() {
    let m = OrderMapperImpl()
    let o = Order(7, Customer("Ada", "ada@example.org"), [Line("pen", 2), Line("ink", 1)], "rush")
    let d = m.toDto(o)
    print("${d.id} ${d.customerName} ${d.lineCount} ${d.note} ${d.lines.map { it.label }}")
    print(m.applied(Patch("call first"), o).note)
}
```

```text
7 Ada 2 none [2 x pen, 1 x ink]
call first
```

A mapper is a component: `wire` provides its generated class wherever the trait is asked for, so a service takes `any OrderMapper` and never names `OrderMapperImpl`.

## Transactions

`@Transactional` on a method commits when it returns `Ok` and rolls back on `Err`. A transactional method called inside another joins it; `Propagation.Nested` makes a savepoint, `readOnly = true` refuses writes, and `Propagation.Mandatory` requires a transaction around it.

When a method that joined fails, the whole transaction is rolled back, even if its caller handles the error and returns `Ok`: the caller then gets an error that says why, and half of the failed method's work is never kept. When the caller should go on without that part, give the method `Propagation.Nested`: only what it did is undone.

`Propagation.RequiresNew` and `Propagation.NotSupported` go the other way: the method runs outside its caller's transaction, `RequiresNew` in a transaction of its own and `NotSupported` in none, so an audit line stays though the caller is rolled back. The method runs on a second connection and does not see what its caller has not committed. Give the pool a `size` larger than the callers that may run together, since each uses two connections. When no second connection comes within 5 seconds (the pool's `patience`), or when the method needs a row its caller has changed, the call is an error, never a wait without end. SQLite has one writer at a time, so there call such a method before the caller writes, or use `Nested`.

`isolation` asks for a level: `@Transactional(isolation = Isolation.Serializable)`. The method runs at that level or a stronger one, or the call is an error: a database that lacks the level refuses it, and so does a transaction already open at a weaker one, since a level is chosen when a transaction begins. Put it on the method that starts the transaction, and add `@Retry`, because a serializable transaction may be asked to run again.

`timeout` limits the time of the method: with `@Transactional(timeout = 5s)`, once five seconds have passed the running statement is stopped, everything is rolled back, and the call gives an error of the kind `TimedOut`.

```kotlin dovy
import dovy.sql
import dovy.sql.{Migration, DbError, DbErrorKind}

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

New to this? Start with [Database schema versioning](30-database-schema-versioning.md), a short guide with a first migration. This section is the full reference.

Schema changes are SQL files under `migrations/`, applied in order and recorded in a history table. The model is Flyway's: a file is never edited once applied, and the next change is a new file. Like Hibernate, Dovy writes those files from the mapped types, but only for you to review, never straight into a live database. Like Liquibase, it has rollback, preconditions and contexts, written as comments in plain SQL.

| Command | What it does |
|---|---|
| `dovy db new add_orders` | Creates the next file, `migrations/NNNN_add_orders.sql` |
| `dovy db diff [name] [--dialect D]` | Writes the next migration from what the mapped types have that the migrations do not, with its `-- down` section |
| `dovy db migrate` | Checks the migrations and applies the pending ones |
| `dovy db status` | Shows each migration as applied, pending, changed, failed or missing, and the schema they build |
| `dovy db validate` | Fails if an applied migration was edited or removed, or one failed |
| `dovy db undo [n]` | Runs the `-- down` section of the last `n` migrations |
| `dovy db baseline VERSION` | Takes an existing database as being at `VERSION` |
| `dovy db repair` | Removes failed rows and missing files from the history, and takes the new checksum of a reviewed edit |
| `dovy db queries` | Lists every repository method with the SQL it runs |

Without a URL, these commands work on a development ledger in `target/db/applied`. With `--url` (`postgresql://`, `mysql://`, `sqlite:`, `dovydb://`), or the `[datasource] url` of `config/app.toml` and the profile's file, they work on that database through the `migrate` package of `db-drivers`.

### The workflow

1. Change a type: add a field, `@Renamed("old")` one, add a `@Table` type or a relation.
2. Run `dovy db diff "add due dates" --dialect postgres`. It writes `migrations/0007_add_due_dates.sql` with the statements and, after a line `-- down`, the statements that undo them. It adds an index on each relation's key columns that has none. A column the types no longer map becomes a commented-out `drop column`, because dropping data is your decision.
3. Read the file and edit it: backfill data, split a column, change a default.
4. Run `dovy db migrate`, then your tests (`test.database()` applies the migrations).
5. Deploy. The program starts with `db.schema(Mode.Migrate)` or `Mode.Validate`. Several instances can start at once: a lock lets one apply each migration while the others wait and skip it.

```sql
-- add due dates
-- context: prod, test
alter table todos add column due bigint;
create index ix_todos_ownerid on todos (ownerId);
-- down
drop index ix_todos_ownerid;
alter table todos drop column due;
```

### Kinds of migration

| File | Applied |
|---|---|
| `0007_name.sql`, `0007.1_name.sql` | Once, in version order. A version lower than one already applied is refused unless `outOfOrder = true` |
| `R_views.sql` | After the versioned ones, and again whenever its checksum changes (views, functions, grants). Its `-- down` section runs first when you undo |
| `0008_backfill.dovy` | Once, as Dovy code: `fun up(db: Database): Result<Unit>`, with an optional `fun down`, in the same order and transaction |
| `migrations/postgres/0007_name.sql` | Instead of `migrations/0007_name.sql` on that dialect (`postgres`, `mysql`, `sqlite`, `dovydb`, `memory`) |

Comment lines at the top of a file control how it runs. `-- context: test` applies it only when a listed context is active. `-- precondition: select count(*) from users where admin` with `-- on-fail: halt|skip|mark-ran` runs it only when the query returns a value that is not zero. `-- transaction: none` runs it outside a transaction, for statements such as `create index concurrently`.

### At startup

```kotlin dovy no-run
import dovy.postgres
import dovy.migrate.{Mode, Tables, schema, schemaFromConfig}

fun main(): Result<Unit> {
    let db = postgres.connect(postgres.Config.url(url)?)?
    // Or `db.schemaFromConfig()`, which reads `[sql] schema` from config/.
    use session = db.schema(Mode.Validate)?
    serve(db)
}
```

| Mode | What it does |
|---|---|
| `Validate` | Compares the live schema with the migrations and the history, and stops with the differences. Use it in production |
| `Migrate` | Applies the pending migrations, then validates |
| `Create` | Builds the schema from the types (`tables = Tables().add<Todo>()`) or the migrations |
| `CreateDrop` | Same as `Create`, and drops it when the session closes. Use it in tests |
| `None` | Does nothing |

Without `[sql] schema`, the default depends on the profile: dev `Migrate`, test `CreateDrop`, prod `Validate`. `Create` and `CreateDrop` are refused on a database on another machine unless `allowRemoteCreate = true`. A file, the database in memory and an embedded Dovy-DB are on this machine; a PostgreSQL or Dovy-DB server is when the connection reached it at `127.0.0.1` or `::1`, or over a socket of the machine.

The history is the `dovy_migrations` table: name, version, description, kind, checksum, installed_on, execution_ms and success. The lock is a PostgreSQL advisory lock, MySQL's `GET_LOCK`, or for other databases a row in `dovy_migrations_lock`, which another process takes over once it is stale.

### Dovy-DB's documents and other models

Collections live in Dovy-DB's storage layer, which SQL does not reach, so an embedded Dovy-DB is versioned by the `dovydb_migrate` package (`products/db/migrate`). It runs the same migrator on the database, so its tables and its other models share one history, one order and one lock. A document step is a `.dovydb` file with one command a line:

```text
-- migrations/0003_posts.dovydb
create collection posts
create unique index on posts (slug)
create index on posts (author.name)
rename field posts.body to text
default field posts.tags = []
-- down
drop index on posts (author.name)
drop index on posts (slug)
drop collection posts
```

Indexes are declared on the type, and checked, built or diffed from it:

```kotlin dovy no-run
import dovy.db
import dovy.migrate.{Mode}
import dovy.db.migrate.{Embedded, Models, Indexed}

@Document("posts")
value Post(@Id id: String, @Indexed(unique = true) slug: String, @Indexed author: String, text: String)

fun main(): Result<Unit> {
    let embedded = Embedded(dovydb.Database.open("data")?)
    let types = Models().add<Post>()
    // Writes the next .dovydb migration, with its down section, when the
    // database lacks what the types declare.
    _ = embedded.writeDiff(types, dir = "migrations", name = "posts")?
    use session = embedded.schema(Mode.Migrate, models = types)?
    serve(embedded.database)
}
```

`Validate` and `Migrate` stop with what is missing or differs; `Create` and `CreateDrop` build it from the types.

Key spaces, vector and geo indexes, graphs and time series are declared, checked and diffed the same way:

```kotlin dovy no-run
import dovy.db.geo.{GeoPoint}
import dovy.db.migrate.{Models, KeySpace, Indexed, Vector, GeoIndexed, Node, Edge, Series}
import dovy.db.timeseries.{Rollup, Aggregate}

// Values that live for half an hour, found by user too.
@KeySpace("sessions", ttl = 30min)
value Login(@Id key: String, @Indexed user: String)

// The vector index `shops_embedding` and the geo index `shops_at`.
@Document("shops")
value Shop(@Id id: String, @Vector(dims = 384) embedding: List<f64>, @GeoIndexed at: GeoPoint)

// Every person has a name; two people know each other once.
@Node("Person", graph = "social")
value Person(@Id id: String, name: String, email: String?)

@Edge("KNOWS", graph = "social", from = "Person", to = "Person", unique = true)
value Knows(since: Int)

// Points kept for 90 days, their hourly averages for a year.
@Series("metrics", retention = 90d, rollups = [Rollup(1h, Aggregate.Avg, keep = 365d)])
value Metric(name: String, at: Int, value: f64)

fun types(): Models = Models().add<Login>().add<Shop>().add<Person>().add<Knows>().add<Metric>()
```

`writeDiff` writes the commands for them, such as `create unique edge type social.KNOWS from Person to Person (since)` or `set retention of metrics = 30d`. What no type declares any more is written as a comment, for you to decide.

Some changes need your code. In a `.dovy` migration, `let m = models(db)?` gives the models of the step: `m.reshape("posts") { doc -> ... }` rewrites documents or a key space's values, and `m.reembed("shops_embedding", VectorConfig(768)) { id, payload -> ... }` fills a vector index again when its dimension or your embedding model changes. `writeDiff` tells you when that is needed. A rule the data breaks (a person without a name, two people who know each other twice) fails the migration, naming the culprit, and leaves everything as it was.

`embedded.versions()` gives each object's version, that of the last step that changed it. A `.dovydb` step is refused on any other database, a `dovydb://` server included.

In `src/std/sql`, `db.apply(migrations)` and `db.migrate(dir)` still apply a list of migrations, for one more release. Use the `migrate` package for new code.

## Dovy-DB

Dovy-DB is a database written in Dovy. One core holds the data models as modules compiled in only when used: relational tables (row and columnar), documents and key-value, vectors, full text, geospatial, graphs and time series, all under one transaction model with serializable isolation. It runs embedded in a program or as a server that speaks the PostgreSQL protocol, so `psql` and every PostgreSQL driver can use it. It has hot and incremental backups with point-in-time recovery, encryption per database, table or field, and Raft-replicated ranges across a cluster.

### Embedded, with SQL, live queries and keys

A program embeds Dovy-DB by adding its packages as dependencies (here from a checkout of the repository; a project elsewhere names the repository):

```toml
[dependencies]
dovydb = { path = "products/db/core" }
dovydb_sql = { path = "products/db/sql" }
```

The program below opens a database, runs SQL with parameters, keeps a query **live** while another session changes the table, and uses the key-value layer directly:

```kotlin dovy preview
import dovy.db.*
import dovy.db.sql.*
import dovy.fs

fun show(d: Datum): String = match d {
    Datum.I(x) -> "$x"
    Datum.S(s) -> s
    else -> "?"
}

fun main(): Result<Unit> {
    let dir = "data-${__wallNanos()}"
    _ = fs.createDir(dir)
    let db = Database.open(dir)?
    let s = Session(db)
    s.execute("create table jobs (id integer, state text, prio integer)")?
    s.execute("insert into jobs values (1, 'ready', 5), (2, 'done', 9), (3, 'ready', 2)")?

    // Parameters are sent apart from the SQL text.
    let rs = s.execute("select id, prio from jobs where state = \$1", [Datum.S("ready")])?
    for row in rs.rows {
        print(row.map { show(it) }.join(" "))
    }

    // A live query: the matching rows now, then each change of the result.
    let live = s.live("select id, state from jobs where state = 'ready' and prio >= 5")?
    let worker = Session(db)
    worker.execute("insert into jobs values (4, 'ready', 8)")?
    worker.execute("update jobs set prio = 6 where id = 3")?
    worker.execute("update jobs set state = 'done' where id = 1")?
    worker.execute("insert into jobs values (5, 'ready', 1)")?
    var seen = 0
    while seen < 4 {
        let e = (live.next() ?? break)?
        seen += 1
        match e {
            LiveEvent.Snapshot(rows, _) -> print("now: ${rows.map { show(it.values[0]) }}")
            LiveEvent.Added(row, _) -> print("added ${show(row.values[0])}")
            LiveEvent.Changed(row, _) -> print("changed ${show(row.values[0])}")
            LiveEvent.Removed(id, _) -> print("removed row $id")
        }
    }
    live.close()

    // Without SQL: a transactional, ordered key-value store.
    let stored: Result<Int, DbError> = db.transact<Int> { t ->
        t.put("user/42".bytes(), "Ada".bytes())?
        t.put("user/43".bytes(), "Bob".bytes())?
        Ok(2)
    }
    print("stored ${stored?}")
    let t = db.begin()
    for (key, value) in t.scan("user/".bytes(), "user0".bytes())? {
        print("${key.decodeUtf8() ?? ""} = ${value.decodeUtf8() ?? ""}")
    }
    _ = t.commit()?
    db.close()
    return Ok(Unit)
}
```

```text
1 5
3 2
now: [1]
added 4
added 3
removed row 1
stored 2
user/42 = Ada
user/43 = Bob
```

The live query first gave the rows that matched (`now: [1]`), then one event per change of its result: job 4 was inserted ready with priority 8, job 3 entered the result when its priority rose to 6, and job 1 left it when it was done. Job 5 never matched, so it gave nothing. `db.transact { }` runs its body again when the commit is refused by a conflict, so the body must have no other effects.

### The reactive API

A program does not poll a table to find new rows: it asks for the changes, or for a query to be kept up to date, and gets each commit's effect as it commits. Everything is read by pulling, with `next()` or as a `Seq` (`events()`), so a reader that does not ask is not sent anything, a slow reader never slows the database's commits, and one that falls behind is caught up from the log without missing or repeating a commit.

| Level | Call | Gives |
|---|---|---|
| Commits | `db.changes(since)` | Every commit: its token, wall time and writes |
| Keys | `db.watchKeys(low, high, since)` | The commits that write keys in `[low, high)`, with only those writes |
| Rows | `table.watch(db, since)` | `RowChange(commit, id, row)` for each row inserted, updated or deleted (`row` is null for a delete) |
| Live query | `table.live(db, select, ranges)` | The result now (`Snapshot`), then `Added`, `Changed` and `Removed` for each change of it |
| Live SQL | `session.live("select ... where ...")` | A live query from SQL, with its column names |

Every watch takes a commit token, so a reader that stops (a cache that restarts, a search indexer that crashed) goes on later from the last token it handled. As a `Seq`, the events combine with the stream stages (`map`, `filter`, `batch`, `debounce`, `throttle`), for example to update a search index in batches of 100 or at most once a second. A live SQL query reads one table with a conjunction of `=`, `<=`, `>=`, `between` and `in`; joins, aggregates and `order by ... limit` are not live yet.

Uses: caches that invalidate themselves, dashboards and user interfaces that update as data changes, notifications, search indexes, and event pipelines that must not lose a change.

### Its own documentation

[products/db/docs](../products/db/docs/README.md) covers getting started, data models, transactions and isolation, the [reactive API](../products/db/docs/reactive.md), the storage format and why it was chosen, replication, clusters, backups, security and operations.

## Pitfalls

- **One query per row (N+1).** Reading orders and then each order's customer in a loop is one query per order. Load relations with `@Load` or `load(x, path)`, which batch them.
- **Long transactions.** A transaction holds locks or a snapshot until it ends; do the slow work (calls to other services) before or after it, never inside.
- **Retries with side effects.** `transact { }` and serialization retries run the body again: send e-mails and publish events after the commit, or from the change feed.
- **Building SQL from input.** Never concatenate input into SQL; use parameters, typed queries, or a `Sort` checked against the type.
- **Unbounded reads.** `all()` on a large table loads it all; page, or stream with `RowStream`.
- **Pools and fibers.** A `Database` holds a pool of connections shared by every fiber; a fiber holding a transaction holds a connection, so thousands of fibers in transactions need a pool sized for it, or a bounded `parMap`.
- **Tests against the real dialect.** `sql.memory()` is fast and covers most of SQL; run the driver tests against the database you deploy for dialect-specific queries.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.

# 24. Built-in conveniences

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

This chapter covers what developers usually add a framework for: validating input, reading and writing data formats, loading configuration, wiring components, declaring HTTP endpoints, talking to a database, caching, scheduling, retrying, observing and reacting to events. In Dovy these ship with the language.

Three rules apply to everything here:

- **Built with the language, not beside it.** Every annotation in this chapter is an ordinary annotation from [chapter 13](13-annotations-and-comptime.md), written in Dovy and resolved by the compiler. Nothing uses runtime reflection, proxies or class-path scanning, so the cost at run time is the cost of the code you would have written by hand.
- **Errors at build time.** A missing dependency, a route that cannot be reached, a query against a column that does not exist, or a field that cannot be decoded is a compile error, not a startup failure.
- **No import needed.** The annotations in this chapter are in the prelude. Using one brings in its module.

The language server shows the code each annotation generates ([chapter 18](18-tooling.md#185-editor-support)).

## 24.1 Validation

```kotlin dovy
@Derive(Json)
value SignUp(
    @Length(3..30) @Pattern(r"[a-z0-9_]+") username: String,
    @Email email: String,
    @Range(13..130) age: Int,
    @Length(min = 12) @Hidden password: String,
    @Length(max = 5) tags: List<String> = [],
) {
    init {
        check(not password.contains(username), "must not contain the username", field = "password")
    }
}
```

| Constraint | On | Meaning |
|---|---|---|
| `@Range(a..b)`, `@Range(min = a)`, `@Range(max = b)` | Numbers, `Decimal`, `Duration` | Inclusive bounds |
| `@Length(a..b)`, `@Length(min = a)`, `@Length(max = b)` | Strings, collections | Number of characters or elements |
| `@NotBlank` | Strings | Not empty and not only whitespace |
| `@Pattern(r"...")` | Strings | The whole string matches; the pattern is checked at compile time |
| `@Email`, `@Url` | Strings | A syntactically valid address |
| `@Past`, `@Future` | Dates and times | Relative to the clock in context |

- A constraint on a field of type `T?` applies only when the value is not null. A nullable field is how a value is made optional.
- `check(cond, "message", field = "name")` in an `init` block states a rule that involves several fields.
- **Two ways to build, one set of rules.** A direct constructor call treats a broken constraint as a bug: it fails like `require`. `SignUp.checked(...)`, generated for every type with constraints, takes the same arguments and returns `Result<SignUp, ValidationErrors>` with every violation, not only the first.
- **Decoders validate.** `json.decode<SignUp>(text)`, an HTTP body, a configuration file and command-line arguments all go through `checked`. The caller gets one `Err` that lists each violation with its path, such as `tags[3]: length must be at most 5`.
- A constructor call whose arguments are all constants is checked at compile time.
- **Constraints hold for the value's whole life.** Assigning a constrained field runs its constraint, like a field guard ([4.4](04-type-members.md#44-properties)), and fails like `require` when it is broken; an `inout` argument is checked when the call returns. A field used by an `init` rule cannot be assigned on its own: it changes through `copy(...)`, which runs every constraint and rule once on the new value. So `signUp.age = 200` fails, `signUp.password = "x"` does not compile, and `signUp.copy(username = u, password = p)` checks both together.
- A rule that a whole program relies on deserves a type: `value Email(@Email raw: String)` is validated once, and every function that takes an `Email` can trust it.

## 24.2 Serialization

`@Derive(Json)`, `Toml`, `Yaml`, `Csv`, `Xml`, `Binary`, `Row` ([24.6](#246-databases)), `Args` ([chapter 17](17-standard-library.md)) and `Config` ([24.3](#243-configuration)) all read the same field annotations, so a type is described once for every format.

```kotlin dovy
@Derive(Json)
@Naming(Snake)
value Order(
    id: OrderId,
    @Name("customer") customerId: Int,
    placedAt: Instant,
    lines: List<Line>,
    @Skip cachedTotal: Money? = null,
    @Flatten audit: Audit,
)

@Derive(Json)
@Tagged("type")
enum Payment {
    Card(last4: String)
    Transfer(iban: String)
    Cash
}

let text = json.encode(order)                       // {"id":7,"customer":42,"placed_at":"2026-12-06T09:00:00Z",...}
let order = json.decode<Order>(text)?               // Result<Order, DecodeError>
let pretty = json.encode(order, pretty = true)
```

| Annotation | Effect |
|---|---|
| `@Name("x")` | The field's name in the format |
| `@Naming(Snake)` on a type | Names every field: `Snake`, `Kebab`, `Camel`, `Pascal`, `ScreamingSnake` |
| `@Skip` | Neither written nor read; the field must have a default |
| `@Flatten` | The fields of a nested value appear at this level |
| `@Tagged("type")` on an enum | A variant is written as an object with a `type` member. Without it, a variant with fields is written as `{"Card": {...}}` |
| `@Strict` on a type | Unknown fields are an error. By default they are ignored |

- A missing field takes its default from the header, and a missing `T?` field is null. Anything else missing is a `DecodeError` naming the path.
- An enum without fields is written as its variant name. A one-field `value` is written as its field, so `OrderId(7)` is `7`.
- Defaults that need no annotation: `Instant` and dates as ISO 8601, `Duration` as ISO 8601, `Decimal` as a string so no precision is lost, bytes as Base64, `Map<String, V>` as an object.
- `json.parse(text)` returns a `JsonValue` tree for data with no fixed shape. It can be used as `dyn`.
- Encoders and decoders are generated per type and stream: a large array is read element by element, never through an intermediate tree.

## 24.3 Configuration

```kotlin dovy
@Derive(Config)
value AppConfig(
    port: Int = 8080,
    @Name("database_url") db: String,
    @Hidden apiKey: String,
    pool: PoolConfig = PoolConfig(),
)

@Derive(Config)
value PoolConfig(@Range(1..500) maxSize: Int = 20, idleTimeout: Duration = 5min)

let config = Config.load<AppConfig>()?
```

`Config.load` reads these sources. Each one overrides the ones above it:

1. Defaults in the type.
2. `config/app.toml`, then `config/app.<profile>.toml`. The profile comes from `DOVY_PROFILE`, and is `dev` under `dovy run` and `prod` otherwise.
3. A `.env` file in the project directory, in the `dev` profile only.
4. Environment variables: `APP_PORT`, `APP_DATABASE_URL`, `APP_POOL_MAX_SIZE`. The prefix is the package name, or the one given by `@Prefix("SHOP")`.
5. Command-line options: `--port 9090`, `--pool.max-size 50`.

- Values are validated as in 24.1. Every problem is reported together, at startup, with the source of each value.
- `Config.explain<AppConfig>()` prints every setting, its value and where it came from. `@Hidden` values are masked there and in `show()`.
- A configuration type is an ordinary value, so tests build one directly.

## 24.4 Dependency injection

Components declare what they need in their header. The compiler builds the object graph; there is no container at run time.

```kotlin dovy
@Component
class OrderService(repo: any OrderRepo, mailer: any Mailer, clock: any Clock)

@Component
shared class PgOrderRepo(pool: Pool) : OrderRepo

@Component
shared class SmtpMailer(config: AppConfig) : Mailer

@Provides
fun pool(config: AppConfig): Result<Pool> = Pool.connect(config.db)

@Provides
fun config(): Result<AppConfig> = Config.load<AppConfig>()

fun main(): Result<Unit> {
    let service = wire<OrderService>()?
    ...
}
```

- `@Component` registers a type. Its header parameters are its dependencies. It is also registered under every trait it implements.
- `@Provides` registers a function's return type. A function returning `Result<T>` makes the wiring fallible.
- `wire<T>()` builds `T` and everything it needs. The compiler turns it into plain constructor calls in dependency order. It returns `T`, or `Result<T>` when any provider can fail.
- A missing binding, two bindings for the same type, or a cycle is a compile error that shows the chain of dependencies. There are no qualifiers: when two things of one type are needed, each gets its own one-field `value` type, such as `value ReadPool(pool: Pool)`.
- By default `wire` creates one instance of each component and shares it. `@Component(scope = Each)` creates a new instance for every dependent. A component with the default scope is shared by every fiber that uses it, so `@Component` and `@Controller` make a class a `shared class` ([11.6](11-concurrency.md#116-shared-class)): its fields must be shareable, which the compiler checks, and a component with no `var` fields takes no lock, so this costs nothing. A `@Component(scope = Each)` class stays a plain class. Per-request data travels in context values, not in components.
- Components that implement `Closeable` are closed in reverse order of creation when the value returned by `wire` is released.
- Tests replace bindings: `wire<OrderService>(with = [mock<Mailer>(), fake<Clock>()])`. Each instance passed replaces the binding of its type.
- Injection is optional. `OrderService(repo, mailer, clock)` still works.

## 24.5 HTTP endpoints and clients

### Controllers

```kotlin dovy
@Controller("/todos")
@Component
class TodoApi(repo: any TodoRepo) {
    /// Lists todos, newest first.
    @Get
    fun list(@Query done: Bool? = null, @Query @Range(1..200) limit: Int = 50): Result<List<Todo>> =
        repo.all(done, limit)

    @Get("/{id}")
    fun find(id: Int): Result<Todo?> = repo.find(id)        // null becomes 404

    @Post
    @Auth(role = "editor")
    fun add(@Body todo: NewTodo): Result<Created<Todo>> = Ok(Created(repo.add(todo)?))

    @Delete("/{id}")
    fun remove(id: Int): Result<Unit> = repo.delete(id)     // Unit becomes 204
}

fun main(): Result<Unit> = Server(port = 8080).serve(wire<TodoApi>()?)
```

- `@Get`, `@Post`, `@Put`, `@Patch`, `@Delete` declare a route. Path parameters bind by name. `@Query`, `@Header`, `@Cookie` and `@Body` bind the rest.
- Parameters are converted and validated (24.1). A request that does not fit gets a 400 response listing the violations, before the function runs.
- Return types map to responses: a value with a format derive becomes 200 with a body; `null` becomes 404; `Unit` becomes 204; `Created<T>` becomes 201; `Response` is sent as it is. An `Err` whose error implements `HttpError` uses its status. Any other `Err` becomes 500 and is logged.
- Two routes that match the same requests are a compile error.
- **OpenAPI is generated** from the same declarations at compile time, with documentation comments as descriptions. `Server(openapi = true)` serves it at `/openapi.json`, and `dovy doc --openapi` writes it to a file.
- Each request runs on its own fiber, as in [chapter 17](17-standard-library.md#175-a-web-service). The `Router` API there remains for code that builds routes dynamically. Both produce the same route table.

### Middleware

Middleware is a wrapping annotation on a controller or a route, or a value passed to `Server(middleware = [...])`:

| Middleware | Annotation |
|---|---|
| Authentication with bearer tokens, JWT, sessions or API keys | `@Auth`, `@Auth(role = "admin")` |
| Rate limiting | `@RateLimit(100, per = 1min)` |
| Request time limit | `@Timeout(5s)` |
| CORS | `@Cors(origins = ["https://app.example.com"])` |
| Request logging, request identifiers, compression, static files, cookies, CSRF protection | Configured on `Server` |
| Health and readiness | `/health` and `/ready`, on by default |

WebSocket and server-sent event endpoints use `@WebSocket("/path")` and `@Events("/path")` on a function that takes the connection.

### Typed clients

```kotlin dovy
@HttpClient
trait GitHub {
    @Get("/users/{name}")
    fun user(name: String): Result<GitHubUser>

    @Post("/repos/{owner}/{repo}/issues")
    fun openIssue(owner: String, repo: String, @Body issue: NewIssue): Result<Issue>
}

let github = HttpClient.create<GitHub>(baseUrl = "https://api.github.com", auth = Bearer(token))
let ada = github.user("ada")?
```

The implementation is generated at compile time. Clients honour `@Timeout`, `@Retry` and `@CircuitBreaker` (24.7), and propagate trace context.

## 24.6 Databases

### Checked queries

```toml
[sql]
dialect = "postgres"
schema = "migrations/"
```

With a schema declared, every SQL literal passed to `sql` is checked at compile time against the schema built from the migration files: table and column names, the number and types of parameters, and the columns returned against the row type. No database is needed for the check.

### Migrations

Migration files live in `migrations/`, named `0001_create_todos.sql`, `0002_add_due_date.sql`, and so on. `db.migrate()?` applies the pending ones, each in a transaction, and records them in the database. `dovy db new <name>`, `dovy db migrate` and `dovy db status` do the same from the command line.

### Repositories

```kotlin dovy
@Derive(Row)
@Table("todos")
value Todo(@Id id: Int, title: String, done: Bool = false)

@Repository
trait TodoRepo : Crud<Todo, Int> {
    @Query("select * from todos where done = ? order by id desc limit ?")
    fun byStatus(done: Bool, limit: Int): Result<List<Todo>>

    @Query("update todos set done = true where id = ?")
    fun complete(id: Int): Result<Unit>
}
```

- `@Repository` generates the implementation of a trait, as a component (24.4).
- `@Query` methods run exactly the SQL written. Parameters bind by position, or by name with `:name`.
- `Crud<T, K>` adds `find(id)`, `all()`, `insert(x)`, `update(x)`, `delete(id)` and `count()` for a type with `@Table` and `@Id`.
- Every query is visible in the source. There is no generated query language, no lazy loading and no change tracking.

### Transactions

`db.transaction { tx -> ... }` commits when the block returns `Ok` and rolls back on `Err`, on a failure and on cancellation. A transaction is a `Finish` ([9.7](09-errors.md#97-deterministic-cleanup)), so `use tx = db.begin()?` does the same for the rest of a block: `finish()` commits and reports a failed commit as an error, `close()` rolls back. `@Transactional` on a function does the same, and nested calls join the outer transaction. The transaction travels as a context value, so repositories called inside it use it automatically.

## 24.7 Caching, scheduling and resilience

```kotlin dovy
@Cached(ttl = 10min, size = 10_000)
fun exchangeRate(from: Currency, to: Currency): Result<Decimal> = ratesApi.get(from, to)

@Every(5min)
fun refreshCatalog() { ... }

@Cron("0 3 * * *", zone = "Europe/Paris")
fun nightlyReport() { ... }

@Retry(times = 3, delay = 200ms, backoff = 2.0)
@Timeout(2s)
@CircuitBreaker(failures = 5, reset = 30s)
fun charge(payment: Payment): Result<Receipt> = gateway.charge(payment, idempotencyKey = payment.id)
```

| Annotation | Effect |
|---|---|
| `@Cached(ttl, size)` | Keeps results per argument tuple. The arguments must implement `Hash`. Only `Ok` results of a `Result` are kept. Safe from every fiber. `cache.invalidate(exchangeRate)` clears it. The store is a trait, so an external cache can be plugged in |
| `@Every(d)`, `@Cron(expr, zone)` | Runs a function of a component on a schedule, under the application's supervisor. A run that would overlap the previous one is skipped and logged |
| `@Retry(times, delay, backoff)` | Retries a function returning `Result` when the error reports `isTransient`; other errors return at once. A retry repeats the call, so the function must be idempotent: a timeout does not mean the first attempt failed. Calls that change state elsewhere pass an idempotency key, as `charge` does above. |
| `@Timeout(d)` | Cancels the call after `d` and returns `Err(TimedOut)` |
| `@CircuitBreaker(failures, reset)` | After `failures` consecutive errors, returns `Err(CircuitOpen)` without calling, until `reset` has passed |
| `@RateLimit(n, per)` | Waits, or returns `Err(RateLimited)`, past `n` calls per period |

Each annotation is also a function in the `resilience`, `cache` and `schedule` modules, for use inside a body: `retry(times = 3) { gateway.charge(p) }`.

## 24.8 Observability

| Annotation | Effect |
|---|---|
| `@Timed` | Records the duration of each call in a histogram named after the function |
| `@Counted` | Counts calls, split by `Ok` and `Err` |
| `@Traced` | Opens a span per call. `@Traced(fields = ["id"])` records chosen arguments. `@Hidden` arguments are never recorded |

- Each package logs under its own name. Levels are set by `DOVY_LOG`, such as `DOVY_LOG=info,orders=debug`, or in configuration, and can be changed at run time through the diagnostics endpoint ([chapter 20](20-debugging.md)).
- The message parameter of the logging functions is `lazy` ([chapter 3](03-bindings-and-functions.md#lazy-parameters)), so `log.debug("state: ${expensive()}")` costs nothing when debug logging is off.
- `Server(metrics = true)` serves metrics at `/metrics` in the Prometheus format. Traces and metrics export through OpenTelemetry.

## 24.9 Events

```kotlin dovy
value OrderPlaced(orderId: OrderId, total: Money)

@On(OrderPlaced)
fun sendConfirmation(event: OrderPlaced, mailer: any Mailer) { ... }

events.publish(OrderPlaced(order.id, order.total))
```

- `@On(T)` registers a handler at compile time. Its other parameters are injected as in 24.4.
- `publish` runs each handler on its own fiber in the current scope and returns at once. `publishAndWait` returns when every handler has finished, with the first error if any failed.
- Events stay inside the process. Messaging between services uses a broker client from the standard library or a package.

## 24.10 Testing these features

- `TestClient(wire<TodoApi>(with = [...]))` sends requests to controllers in process, with no network, and returns typed responses ([chapter 19](19-testing.md)).
- `test.database()` provides an empty database with the migrations applied, rolled back after the test.
- `test.clock` drives `@Every`, `@Cron`, `@Cached` expiry, `@Timeout` and `@Retry` delays, so none of them makes a test wait.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.

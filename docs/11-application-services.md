# Application services

Services need the same things again and again: configuration, wiring, validation, serialization, logs and metrics, retries, scheduled jobs, events and caches. In Dovy they are part of the standard library, generated at compile time from your types and annotations, with no reflection at run time and no framework to start. Every complete program on this page is part of the compiler's test suite.

## Serialization: JSON, YAML, TOML, XML, CSV

`json.encode(value)` and `json.decode<T>(text)` work on any value type, with code the compiler writes for that type. Annotations rename fields (`@Name`, `@Naming(Snake)`), leave them out (`@Skip`) or refuse unknown fields (`@Strict`), and errors give the path of what is wrong. `yaml`, `toml`, `xml` and `csv` read the same annotations.

```kotlin dovy preview
import json

@Naming(Snake)
value Line(pub productName: String, pub unitPrice: f64, pub qty: i32 = 1)

let text = json.encode(Line("pen", 1.5, 2))     // {"product_name":"pen","unit_price":1.5,"qty":2}
let back = json.decode<Line>(text)              // Ok(Line(productName=pen, unitPrice=1.5, qty=2))
let doc = json.parse(text)                      // a JsonValue, for documents of any shape
```

## Validation

Constraints are annotations on fields: `@Length`, `@Range`, `@NotBlank`, `@Pattern`, `@Email`, `@Url`. `validation.validate(x)` lists every violation with its path, and every decoder (JSON, CSV, XML, config, HTTP bodies) checks them as it reads.

```kotlin dovy
import csv
import json
import validation
import xml

value Address(@NotBlank pub city: String, @Pattern("[0-9]{5}") pub zip: String)

value SignUp(
    @Length(3..30) @Pattern("[a-z0-9_]+") pub username: String,
    @Email pub email: String,
    @Range(13..130) pub age: Int,
    @Length(min = 12) @Hidden pub password: String,
    @Length(max = 2) pub tags: List<String> = [],
    @Url pub site: String? = null,
    @Range(min = 0) pub score: f64 = 0.0,
    pub addresses: List<Address> = [],
)

value Pair(@Range(1..2) pub a: Int?, @Length(max = 1) pub b: Map<String, Int>)

fun main() {
    let good = SignUp("ada_l", "ada@example.org", 36, "correct horse battery", ["a"], "https://ada.dev")
    print(validation.validate(good))
    let bad = SignUp("A!", "nope@", 7, "short", ["a", "b", "c"], "ftp://x", -1.5, [Address(" ", "75001"), Address("Paris", "7500")])
    let r = validation.validate(bad)
    match r {
        Ok(_) -> print("ok?")
        Err(e) -> {
            for v in e.violations {
                print(v)
            }
        }
    }
    print(json.decode<SignUp>("{\"username\":\"bob\",\"email\":\"b@x.io\",\"age\":200,\"password\":\"0123456789abc\"}"))
    print(json.decode<SignUp>("{\"username\":\"bob\",\"email\":\"b@x.io\",\"age\":20,\"password\":\"0123456789abc\",\"tags\":[\"a\",\"b\",\"c\"],\"addresses\":[{\"city\":\"\",\"zip\":\"1\"}]}"))
    print(csv.decode<Address>("city,zip\nParis,75001\nLyon,690"))
    print(xml.decode<Address>("<Address><city>Nice</city><zip>x</zip></Address>"))
    print(validation.validate(Pair(null, ["k": 1, "j": 2])))
    print("${validation.isEmail("a@b.c")} ${validation.isEmail("a@b")} ${validation.isUrl("http://x.y/z")} ${validation.isUrl("https://")}")
}
```

```text
Ok(())
username: length must be at least 3
username: must match `[a-z0-9_]+`
email: must be an email address
age: must be at least 13
password: length must be at least 12
tags: length must be at most 2
site: must be a URL
score: must be at least 0
addresses[0].city: must not be blank
addresses[1].zip: must match `[0-9]{5}`
Err($.age: must be at most 130)
Err($.tags: length must be at most 2; $.addresses[0].city: must not be blank; $.addresses[0].zip: must match `[0-9]{5}`)
Err(line 3, `zip`: must match `[0-9]{5}`)
Err(/Address.zip: must match `[0-9]{5}`)
Err(b: length must be at most 1)
true false true false
```

## Configuration

`config.load<T>()` fills a value type from defaults, the files of the active profile (`app.toml`, `app.dev.toml`), a `.env` file, environment variables and command-line options, each overriding the one before. `config.explain<T>()` says where each setting came from, `@Hidden` masks secrets, and every problem is reported with its source.

```kotlin dovy
import config
import config.{Sources}
import fs

value PoolConfig(@Range(1..500) pub maxSize: Int = 20, pub idle: String = "5min")

@Prefix("SHOP")
value AppConfig(
    pub port: Int = 8080,
    @Name("database_url") pub db: String,
    @Hidden pub apiKey: String = "",
    pub debug: Bool = false,
    pub hosts: List<String> = [],
    pub pool: PoolConfig = PoolConfig(),
)

fun main() {
    let dir = fs.join("/tmp", "dovy-config-${__wallNanos()}")
    let _ = fs.createDir(dir)
    let _ = fs.writeText("$dir/app.toml", "port = 9000\ndatabase_url = \"postgres://base\"\n\n[pool]\nmaxSize = 30\n")
    let _ = fs.writeText("$dir/app.dev.toml", "[pool]\nidle = \"1min\"\n")
    let _ = fs.writeText("$dir/.env", "# local\nSHOP_API_KEY=\"s3cret\"\nexport SHOP_DEBUG=yes\n")
    let env = ["SHOP_PORT": "9100", "SHOP_DEBUG": "off"]
    let base = Sources(dir = dir, profile = "dev", env = env, args = ["--pool.max-size", "40", "--hosts=a, b", "--debug"], dotEnv = "$dir/.env")
    print(config.load<AppConfig>(base))
    print((config.explain<AppConfig>(base).ok() ?? "").replace(dir, "<dir>"))
    print(config.load<AppConfig>(Sources(dir = dir, profile = "prod", env = ["SHOP_POOL_MAX_SIZE": "900", "SHOP_PORT": "x"], args = ["--nope", "1"])))
    print(config.load<AppConfig>(Sources(dir = dir, profile = "prod", env = ["SHOP_POOL_MAX_SIZE": "900"], args = [])))
    print(config.load<AppConfig>(Sources(dir = "missing", env = [:], args = [])))
    let _ = fs.remove("$dir/app.toml")
    let _ = fs.remove("$dir/app.dev.toml")
    let _ = fs.remove("$dir/.env")
    let _ = fs.removeDir(dir)
}
```

```text
Ok(AppConfig(port=9100, db=postgres://base, debug=true, hosts=[a, b], pool=PoolConfig(maxSize=40, idle=1min)))
port = 9100  (env SHOP_PORT)
database_url = "postgres://base"  (<dir>/app.toml)
apiKey = ****  (<dir>/.env SHOP_API_KEY)
debug = true  (--debug)
hosts = ["a","b"]  (--hosts)
pool.maxSize = 40  (--pool.max-size)
pool.idle = "1min"  (<dir>/app.dev.toml)

Err(env SHOP_PORT: `x` is not a whole number
--nope: no setting has this name)
Err(pool.maxSize: must be at most 500 (from env SHOP_POOL_MAX_SIZE))
Err(database_url: missing, and no source sets it)
```

## Dependency injection

`@Component` classes and `@Provides` functions form a graph that the compiler wires: `wire<T>()` builds `T` and everything it needs, checked at compile time, so a missing dependency is a compile error rather than a crash at startup. Components can be bound under their traits, have a shared or per-dependent scope (`@Component(scope = Each)`), be chosen by profile and conditions, and providers may fail with a `Result`.

```kotlin dovy
trait OrderRepo {
    fun find(id: Int): String
}

trait Mailer {
    fun send(to: String): String
}

value AppConfig(pub db: String, pub sender: String)

class Pool(pub url: String) {
    init {
        print("pool to $url")
    }
}

value ReadPool(pub pool: Pool)

@Component
class OrderService(repo: any OrderRepo, mailer: any Mailer, readPool: ReadPool, retries: Int = 3) {
    pub fun handle(id: Int): String = "${repo.find(id)} / ${mailer.send("ada")} / ${readPool.pool.url} / $retries"
}

@Component
class PgOrderRepo(pool: Pool) : OrderRepo {
    pub fun find(id: Int): String = "order $id from ${pool.url}"
}

@Component
class SmtpMailer(config: AppConfig) : Mailer {
    pub fun send(to: String): String = "mail to $to from ${config.sender}"
}

@Component(scope = Each)
class Counter() {
    init {
        print("a counter")
    }
}

@Component
class Report(a: Counter, b: Counter)

value Failure(pub message: String) : Error

@Provides
fun pool(config: AppConfig): Result<Pool, Failure> {
    if config.db == "" {
        return Err(Failure("no database"))
    }
    return Ok(Pool(config.db))
}

@Provides
fun readPool(): ReadPool = ReadPool(Pool("replica"))

@Provides
fun config(): AppConfig = AppConfig("postgres://main", "shop@example.org")

fun main(): Result<Unit> {
    let service = wire<OrderService>()?
    print(service.handle(7))
    let _ = wire<Report>()
    let mailer = wire<SmtpMailer>()
    print(mailer.send("bob"))
    return Ok(())
}
```

```text
pool to postgres://main
pool to replica
order 7 from postgres://main / mail to ada from shop@example.org / replica / 3
a counter
a counter
mail to bob from shop@example.org
```

## Logs, metrics and traces

- **Logs**: `log.info("…", [field("orderId", 42)])` writes structured records, as text or JSON lines. Levels are set per logger, as `DOVY_LOG=warn,orders=debug` sets them, and a message is only built when its level is on.
- **Metrics**: `metrics.counter`, `gauge` and `histogram`, `metrics.timed { }`, and `@Timed` on a method; `metrics.render()` writes the Prometheus format.
- **Traces**: `trace.span("checkout") { s -> s.span("charge") { … } }` nests spans into one trace, continues a trace from its `traceparent` header, and the `otel` package exports to OpenTelemetry.

```kotlin dovy preview
import log
import log.{field}
import metrics
import trace

let orders = log.logger("orders")
orders.debug("order placed", [field("orderId", 42), field("total", 9.5)])

let requests = metrics.counter("http_requests_total", "Requests served.", [("method", "GET")])
requests.increment()

let total = trace.span("checkout") { s ->
    s.span("charge") { c -> charge(order) }
}
```

## Resilience

The `resilience` package wraps calls that may fail: `retry` with back-off for transient errors, `withTimeout`, a circuit `Breaker` that opens after repeated failures and half-opens after a delay, a `RateLimiter` that refuses or waits, and a `Bulkhead` that limits concurrent calls.

```kotlin dovy preview
import resilience
import resilience.{Breaker, RateLimiter}

let r = resilience.retry(times = 4, delay = 100ms) { fetchPrices() }   // transient errors are retried

let breaker = Breaker(failures = 3, reset = 30s)
let price = breaker.call { fetchPrices() }

let limiter = RateLimiter(permits = 100, per = 1min)
let answer = limiter.call { callPartner() }
```

## Scheduling

`CronExpression.parse("30 9 * * MON-FRI")` reads cron expressions, including names, steps and `@hourly`, and gives their next times across time-zone changes. A `Scheduler` runs jobs on fibers at a fixed rate, once after a delay, or on a cron expression; failures are counted and logged, and overlapping runs are skipped.

```kotlin dovy preview
import schedule.{Scheduler}

var s = Scheduler()
s.every(5min, name = "refresh") { refreshRates() }
s.after(10s, name = "warm-up") { warmCaches() }
```

## Events

A `Topic<T>` carries events of one type inside a program. `publish` returns at once and runs each handler on its own fiber, `publishAndWait` waits for them, a failing handler does not stop the others, and a subscription can be cancelled.

```kotlin dovy preview
import events.{Topic}

value OrderPlaced(pub orderId: Int, pub total: Int)

let placed = Topic<OrderPlaced>()
placed.subscribe { e -> sendConfirmation(e.orderId) }
placed.publish(OrderPlaced(1, 30))
```

## Caches

`Cache<K, V>(size = …)` evicts the least recently used entries past a size and can expire them after a time to live. `getOrLoad` loads each missing key once, even when many fibers ask at the same time, `getOrTry` keeps only successful loads, and `cache.memoize` caches a function.

```kotlin dovy preview
import cache
import cache.{Cache}

let squares = Cache<Int, Int>(size = 1000)
let v = squares.getOrLoad(12) { 12 * 12 }
let slowSquare = cache.memoize(size = 10) { n: Int -> n * n }
```

## Time

The `time` package has instants, durations, dates and date-times, time zones from the embedded tz database, and formatting in several locales. Durations have literals: `30ms`, `5s`, `10min`, `2h`.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.

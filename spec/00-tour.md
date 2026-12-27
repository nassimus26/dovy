# A tour of Dovy

[Back to the index](../SPEC.md)

This tour shows the language by example. Each section links to the chapter that specifies it.

## Hello

```kotlin dovy
fun main() {
    print("Hello, Dovy")
}
```

No semicolons, no class around `main`, no `new`.

## Bindings ([chapter 3](03-bindings-and-functions.md))

```kotlin dovy
let name = "Ada"          // immutable
var count = 0             // mutable
count += 1
print("$name has $count items, total ${count * 2}")
```

## Functions ([chapter 3](03-bindings-and-functions.md))

```kotlin dovy
fun area(width: f64, height: f64) = width * height

fun connect(host: String, port: Int = 5432, timeout: Duration = 5s): Connection { ... }

connect("db", timeout = 2s)
```

## Values and classes ([chapter 2](02-types.md))

```kotlin dovy
value Point(x: f64, y: f64)                // no identity, stored inline, copied on assignment
class Account(id: Int, pub var balance: Money) // identity, shared by reference; members are private unless marked

var p = Point(1, 2)
var q = p
q.x = 10               // p is unchanged

let a = Account(1, Money(100))
let b = a
b.balance = Money(50)  // a sees it
```

## Null safety ([chapter 9](09-errors.md))

```kotlin dovy
fun city(user: User?): String = user?.address?.city ?? "unknown"

let port = config["port"]?.toInt() ?? 8080
let user = repo.find(id) ?? return Response.notFound()
```

## Enums and pattern matching ([chapter 8](08-control-flow.md))

```kotlin dovy
enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
}

fun area(shape: Shape) = match shape {
    Circle(r)  -> PI * r ** 2
    Rect(w, h) -> w * h
}
```

## Errors ([chapter 9](09-errors.md))

```kotlin dovy
fun loadConfig(path: Path): Result<Config> {
    use file = File.open(path)?        // closed automatically; `?` passes the error up
    let text = file.readAll()?
    Config.parse(text)
}

let config = loadConfig(Path("app.toml")).ok() ?? Config.default()   // drop the error on purpose
```

## Collections and lambdas ([chapter 17](17-standard-library.md))

```kotlin dovy
let names = users
    .filter { it.active }
    .sortedBy { it.name }
    .map { it.name.upper() }

let byCity = users.groupBy { it.city }
let total = orders.sumOf { it.price * it.quantity }
```

## Traits ([chapter 5](05-traits-and-inheritance.md))

```kotlin dovy
trait Shape {
    get name: String
    fun area(): f64
    fun describe() = "$name with area ${area()}"
}

value Square(side: f64) : Shape {
    get name = "square"
    fun area() = side ** 2
}
```

A trait is both an interface and an abstract class: it may also carry fields.

## Properties, statics and extensions ([chapter 4](04-type-members.md))

```kotlin dovy
value Rect(width: f64, height: f64) {
    pub get area: f64 = width * height             // members are private unless marked
    pub static fun square(side: f64): Rect = Rect(side, side)
}

fun String.shout() = upper() + "!"
```

## Concurrency ([chapter 11](11-concurrency.md))

```kotlin dovy
fun dashboard(id: Int): Dashboard {
    let user   = async { fetchUser(id) }
    let orders = async { fetchOrders(id) }
    Dashboard(await user, await orders)
}

let pages = urls.parMap(limit = 8) { fetch(it) }
```

Every call may block; blocking parks a fiber, not a thread. There are no `async` functions.

## Generics ([chapter 2](02-types.md))

```kotlin dovy
value Page<T>(items: List<T>, next: String?)

fun largest<T: Ord>(items: List<T>): T? = items.max()
```

## Annotations and compile-time code ([chapter 13](13-annotations-and-comptime.md))

```kotlin dovy
@Derive(Json, Row)
value Todo(id: Int, title: String, done: Bool = false)

@Route("GET", "/todos/:id")
fun getTodo(id: Int): Todo? = repo.find(id)
```

## Mathematics ([chapter 14](14-numerics-and-ai.md))

```kotlin dovy
import py "numpy" as np

let a = np.array([[1.0, 2.0], [3.0, 4.0]])
let b = a @ a.T + 2 * np.eye(2)
let firstColumn = b[.., 0]
```

## Tests ([chapter 19](19-testing.md))

```kotlin dovy
test "area of a square" {
    assert Square(3).area() == 9
}
```

## A web service ([chapter 17](17-standard-library.md))

```kotlin dovy
import http.{Server, Router, Response}

fun main(): Result<Unit> {
    let db = Pool.connect(os.env("DATABASE_URL") ?? "postgres://localhost/app")?
    let repo = TodoRepo(db)

    let routes = Router()
        .get("/todos") { _ -> Response.json(repo.all()?) }
        .get("/todos/:id") { req ->
            let todo = repo.find(req.param("id")?.toInt() ?? return Response.badRequest())?
            if todo == null then Response.notFound() else Response.json(todo)
        }

    Server(port = 8080).serve(routes)
}
```

The same service with the built-in conveniences: validated input, configuration, injection, and a query checked against the schema at compile time ([chapter 24](24-conveniences.md)):

```kotlin dovy
@Derive(Json, Row)
@Table("todos")
value Todo(@Id id: Int, @Length(1..200) title: String, done: Bool = false)

@Repository
trait TodoRepo : Crud<Todo, Int>

@Controller("/todos")
@Component
class TodoApi(repo: any TodoRepo) {
    @Get fun list(): Result<List<Todo>> = repo.all()
    @Get("/{id}") fun find(id: Int): Result<Todo?> = repo.find(id)
    @Post fun add(@Body todo: Todo): Result<Created<Todo>> = Ok(Created(repo.insert(todo)?))
}

@Derive(Config)
value AppConfig(port: Int = 8080, databaseUrl: String)

@Provides fun appConfig() = config.load<AppConfig>()
@Provides fun pool(c: AppConfig) = Pool.connect(c.databaseUrl)

fun main(): Result<Unit> = Server(port = 8080, openapi = true).serve(wire<TodoApi>()?)
```

## Migration ([chapter 16](16-migration.md))

```
dovy migrate ./my-spring-app --from java --out ./my-app-dovy
```

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

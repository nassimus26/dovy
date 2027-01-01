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
fun main() {
    let name = "Ada"          // cannot change
    var count = 0             // can change
    count += 1
    print("$name has $count item, twice that is ${count * 2}")
}
```

```text
Ada has 1 item, twice that is 2
```

## Functions ([chapter 3](03-bindings-and-functions.md))

```kotlin dovy
fun area(width: f64, height: f64) = width * height

fun connect(host: String, port: Int = 5432, tries: Int = 3): String =
    "$host:$port, $tries tries"

fun main() {
    print(area(3, 4))
    print(connect("db"))
    print(connect("db", tries = 5))         // name the argument you change
}
```

```text
12
db:5432, 3 tries
db:5432, 5 tries
```

## Values and classes ([chapter 2](02-types.md))

```kotlin dovy
value Point(x: f64, y: f64)                       // copied
class Account(id: Int, pub var balance: Int)      // shared

fun main() {
    let p = Point(1, 2)
    var q = p
    q.x = 10
    print("p is $p, q is $q")                     // p did not change

    let a = Account(1, 100)
    let b = a
    b.balance = 50
    print("a has ${a.balance}")                   // a and b are the same account
}
```

```text
p is Point(x=1, y=2), q is Point(x=10, y=2)
a has 50
```

## Null safety ([chapter 9](09-errors.md))

```kotlin dovy
value Address(pub city: String?)
value User(pub name: String, pub address: Address?)

fun city(user: User?): String = user?.address?.city ?? "unknown"

fun main() {
    print(city(User("Ada", Address("London"))))
    print(city(User("Alan", null)))
    print(city(null))

    let config = ["port": "9000"]
    let port = config["port"]?.toInt() ?? 8080
    print("port $port")
}
```

```text
London
unknown
unknown
port 9000
```

## Enums and pattern matching ([chapter 8](08-control-flow.md))

```kotlin dovy
enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
}

fun area(shape: Shape): f64 = match shape {
    Circle(r)  -> 3.14 * r * r
    Rect(w, h) -> w * h
}

fun main() {
    print(area(Circle(2)))
    print(area(Rect(3, 4)))
}
```

```text
12.56
12
```

## Errors ([chapter 9](09-errors.md))

```kotlin dovy
enum ConfigError : Error {
    Missing(key: String)
    NotANumber(text: String)

    get message = match self {
        Missing(key)     -> "missing: $key"
        NotANumber(text) -> "not a number: $text"
    }
}

fun port(config: Map<String, String>): Result<Int, ConfigError> {
    let text = config["port"] ?? return Err(Missing("port"))
    let n = text.toInt() ?? return Err(NotANumber(text))
    Ok(n)
}

fun next(config: Map<String, String>): Result<Int, ConfigError> {
    let n = port(config)?              // `?` passes the error up
    Ok(n + 1)
}

fun main() {
    for config in [["port": "80"], ["port": "abc"], ["host": "db"]] {
        match next(config) {
            Ok(n)  -> print("next port: $n")
            Err(e) -> print(e.message)
        }
    }
}
```

```text
next port: 81
not a number: abc
missing: port
```

## Collections and lambdas ([chapter 17](17-standard-library.md))

```kotlin dovy
value User(pub name: String, pub city: String, pub active: Bool)

fun main() {
    let users = [
        User("Grace", "New York", true),
        User("Alan", "London", false),
        User("Ada", "London", true),
    ]

    let names = users
        .filter { it.active }
        .sortedBy { it.name }
        .map { it.name.upper() }
    print(names)

    let byCity = users.groupBy { it.city }
    for (city, people) in byCity {
        print("$city: ${people.count}")
    }
}
```

```text
[ADA, GRACE]
New York: 1
London: 2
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
    fun area() = side * side
}

value Circle(radius: f64) : Shape {
    get name = "circle"
    fun area() = 3.14 * radius * radius
}

fun main() {
    print(Square(3).describe())
    print(Circle(1).describe())
}
```

```text
square with area 9
circle with area 3.14
```

A trait is both an interface and an abstract class: it may also carry fields.

## Properties, statics and extensions ([chapter 4](04-type-members.md))

```kotlin dovy
value Rect(width: f64, height: f64) {
    pub get area: f64 = width * height
    pub static fun square(side: f64): Rect = Rect(side, side)
}

fun String.shout() = upper() + "!"

fun main() {
    print(Rect(2, 3).area)
    print(Rect.square(4).area)
    print("hello".shout())
}
```

```text
6
16
HELLO!
```

## Concurrency ([chapter 11](11-concurrency.md))

```kotlin dovy
fun load(name: String, wait: Duration): String {
    sleep(wait)                              // as if it came from the network
    return "$name loaded"
}

fun main() {
    let user = async { load("user", 30ms) }      // both start now
    let orders = async { load("orders", 10ms) }
    print(await user)
    print(await orders)

    let pages = ["home", "news", "help"].parMap(limit = 2) { load(it, 5ms) }
    print(pages)
}
```

```text
user loaded
orders loaded
[home loaded, news loaded, help loaded]
```

Every call may block; blocking parks a fiber, not a thread. There are no `async` functions.

## Generics ([chapter 2](02-types.md))

```kotlin dovy
value Page<T>(pub items: List<T>, pub next: String?)

fun largest<T: Ord>(items: List<T>): T? = items.max()

fun main() {
    let page = Page([3, 9, 4], next = null)
    print(largest(page.items))
    print(largest(["pear", "apple"]))
}
```

```text
9
pear
```

## Annotations and compile-time code ([chapter 13](13-annotations-and-comptime.md))

```kotlin dovy
import dovy.format.json

@Derive(Json)
value Todo(id: Int, title: String, done: Bool = false)

fun main(): Result<Unit> {
    let text = json.encode(Todo(1, "Learn Dovy"))
    print(text)

    let todo = json.decode<Todo>(text)?
    print(todo)
    Ok(Unit)
}
```

```text
{"id":1,"title":"Learn Dovy","done":false}
Todo(id=1, title=Learn Dovy, done=false)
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
import dovy.http.{Server, Router, Response}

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

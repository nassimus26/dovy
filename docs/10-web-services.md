# Web services and HTTP

The standard library has everything a web service needs: an HTTP server and client for HTTP/1.1, HTTP/2 and HTTP/3, TLS, WebSockets, server-sent events, controllers with validation, typed clients, OpenAPI, gRPC and GraphQL. Requests are served on fibers, so a handler is plain sequential code that may wait on a database or another service without blocking anything. Every program on this page is part of the compiler's test suite.

## Routers and the server

A `Router` maps methods and paths to handlers. `{id}` captures a segment and `{path...}` the rest of the path. `Server(...).bind()` opens the port and `serve` handles connections on fibers.

```kotlin dovy preview
import http.{Server, Router, Response}

let router = Router()
    .get("/hello") { req -> Response.text("hello ${req.queryParam("name") ?? "world"}") }
    .get("/todos/{id}") { req -> Response.jsonText("{\"id\": ${req.param("id") ?? "?"}}") }
    .get("/files/{path...}") { req -> Response.text(req.param("path") ?? "") }
    .post("/echo") { req -> Response.bytes(req.body, "application/octet-stream", 201) }

let server = Server(host = "0.0.0.0", port = 8080, workers = 4).bind()?
server.serve(router)
```

## Middleware and JSON bodies

`.use` wraps every request; the last one added is the outermost. A handler decodes its body with `req.json<T>()` and answers with `Response.json(value)`.

```kotlin dovy
import http.{Server, Router, Response, Request, HttpError, Headers}
import http

@Derive(Json)
value NewTodo(title: String, done: Bool = false)

@Derive(Json)
value Todo(id: Int, title: String, done: Bool)

fun main(): Result<Unit, HttpError> {
    let router = Router()
        .post("/todos") { req ->
            match req.json<NewTodo>() {
                Ok(t) -> Response.json(Todo(7, t.title, t.done), 201)
                Err(e) -> Response.badRequest("invalid body: `${e.path}` ${e.reason}")
            }
        }
        .get("/hello") { req -> Response.text("hello ${req.header("X-User") ?? "nobody"}") }
        .use { req, next ->
            // Inner: names the user from a token.
            let token = req.header("Authorization") ?? ""
            let user = if token == "Bearer ada" { "ada" } else { "" }
            next(Request(req.method, req.path, req.query, req.headers.with("X-User", user), req.body, req.params, req.version))
        }
        .use { req, next ->
            // Outer: refuses requests without a token, and stamps responses.
            if req.header("Authorization") == null and req.path != "/todos" {
                Response.text("unauthorized", 401)
            } else {
                next(req).withHeader("X-Served-By", "dovy")
            }
        }
    let server = Server(host = "127.0.0.1", port = 0, workers = 2).bind()?
    let port = server.port
    let serving = async { server.serve(router, connections = 4) }
    let base = "http://127.0.0.1:$port"
    let a = http.get("$base/hello", Headers().with("Authorization", "Bearer ada"))?
    print("${a.status} ${a.bodyText()?} [${a.header("X-Served-By") ?? "-"}]")
    let b = http.get("$base/hello")?
    print("${b.status} ${b.bodyText()?} [${b.header("X-Served-By") ?? "-"}]")
    let c = http.send("POST", "$base/todos", "{\"title\": \"write docs\"}".bytes())?
    print("${c.status} ${c.bodyText()?} ${c.header("Content-Type") ?? "?"}")
    let d = http.send("POST", "$base/todos", "{\"done\": true}".bytes())?
    print("${d.status} ${d.bodyText()?}")
    (await serving)?
    return Ok(Unit)
}
```

```text
200 hello ada [dovy]
401 unauthorized [-]
201 {"id":7,"title":"write docs","done":false} application/json
400 invalid body: `$.title` missing
```

## Controllers

A `@Controller` class turns annotated methods into routes. Parameters come from the path, the query (`@Query`), headers (`@RequestHeader`) and the JSON body (`@Body`), are converted to their types and validated; results become responses: a value is JSON, `Created` is 201, `null` is 404, `Unit` is 204, and an error carries its status. A parameter that cannot be read, or a body that breaks a constraint such as `@Length`, gives a 400 that says why.

```kotlin dovy
import http.{Request, Response, Headers}
import web
import web.{Created, HttpStatus}

value Todo(pub id: Int, pub title: String, pub done: Bool = false)

value NewTodo(@Length(1..40) pub title: String)

@Controller("/todos")
shared class TodoApi(seed: String) {
    @Get
    fun list(@Query done: Bool? = null, @Query limit: Int = 50): List<Todo> {
        var out: List<Todo> = []
        for t in [Todo(1, "$seed a"), Todo(2, "$seed b", true)] {
            if (done == null or t.done == done) and out.count < limit {
                out.add(t)
            }
        }
        return out
    }

    @Get("/{id}")
    fun find(id: Int): Result<Todo?, HttpStatus> {
        if id == 0 {
            return Err(HttpStatus(418, "zero"))
        }
        return Ok(if id < 3 { Todo(id, "$seed found") } else { null })
    }

    @Post
    fun add(@Body todo: NewTodo, @RequestHeader("x-user") user: String = "anon"): Created<Todo> = Created(Todo(9, "${todo.title} by $user"))

    @Delete("/{id}")
    fun remove(id: Int) {
    }

    @Get("/hello/{name}")
    fun hello(name: String): String = "hello $name"
}

fun show(r: Response) {
    print("${r.status} ${r.bodyText().ok() ?? ""}")
}

fun main() {
    let router = TodoApi("t").router()
    show(router.handle(Request("GET", "/todos")))
    show(router.handle(Request("GET", "/todos", query = "done=true&limit=5")))
    show(router.handle(Request("GET", "/todos", query = "limit=x")))
    show(router.handle(Request("GET", "/todos/2")))
    show(router.handle(Request("GET", "/todos/7")))
    show(router.handle(Request("GET", "/todos/0")))
    show(router.handle(Request("GET", "/todos/abc")))
    show(router.handle(Request("POST", "/todos", body = "{\"title\":\"milk\"}".bytes())))
    show(router.handle(Request("POST", "/todos", headers = Headers().with("x-user", "ada"), body = "{\"title\":\"\"}".bytes())))
    show(router.handle(Request("DELETE", "/todos/4")))
    show(router.handle(Request("GET", "/todos/hello/bob")))
}
```

```text
200 [{"id":1,"title":"t a","done":false},{"id":2,"title":"t b","done":true}]
200 [{"id":2,"title":"t b","done":true}]
400 `limit`: `x` is not a whole number
200 {"id":2,"title":"t found","done":false}
404 not found
418 zero
400 `id`: `abc` is not a whole number
201 {"id":9,"title":"milk by anon","done":false}
400 $.title: length must be at least 1
204 
200 hello bob
```

`router.handle(request)` answers a request without a network, which is how controllers are tested. `api.openApi()` gives the OpenAPI 3.1 document of a controller, with schemas from its types and constraints, and its router serves it at `/openapi.json`; `dovy doc --openapi` writes it to a file.

## Typed HTTP clients

A trait marked `@HttpClient` gets a generated client class that makes the calls its annotations describe.

```kotlin dovy
import http.{Server, HttpError}
import web
import web.{Created, HttpStatus}

value Todo(pub id: Int, pub title: String)

value NewTodo(pub title: String)

@Controller("/todos")
shared class TodoApi() {
    @Get("/{id}")
    fun find(id: Int): Todo? = if id < 3 { Todo(id, "todo $id") } else { null }

    @Get
    fun search(@Query q: String, @Query limit: Int? = null): List<Todo> = [Todo(1, "$q ${limit ?? 0}")]

    @Post
    fun add(@Body todo: NewTodo): Created<Todo> = Created(Todo(5, todo.title))

    @Delete("/{id}")
    fun remove(id: Int): Result<Unit, HttpStatus> = if id == 1 { Ok(()) } else { Err(HttpStatus(409, "busy")) }
}

@HttpClient
trait Todos {
    @Get("/todos/{id}")
    fun find(id: Int): Result<Todo?>

    @Get("/todos")
    fun search(@Query q: String, @Query limit: Int? = null): Result<List<Todo>>

    @Post("/todos")
    fun add(@Body todo: NewTodo): Result<Todo>

    @Delete("/todos/{id}")
    fun remove(id: Int): Result<Unit>
}

fun main(): Result<Unit, HttpError> {
    let server = Server(host = "127.0.0.1", port = 0, workers = 2).bind()?
    let router = TodoApi().router()
    let serving = async { server.serve(router, connections = 6) }
    let client: any Todos = TodosClient("http://127.0.0.1:${server.port}")
    print(client.find(2))
    print(client.find(9))
    print(client.search("a b&c", 3))
    print(client.add(NewTodo("milk")))
    print(client.remove(1))
    print(client.remove(2))
    let _ = await serving
    return Ok(())
}
```

```text
Ok(Todo(id=2, title=todo 2))
Ok(null)
Ok([Todo(id=1, title=a b&c 3)])
Ok(Todo(id=5, title=milk))
Ok(())
Err(busy)
```

For one-off calls, `http.get`, `http.postText` and `http.send` return a `Response`, and the client keeps connections in a pool.

## Server-sent events and WebSockets

`.events(path)` streams server-sent events, and `EventSource` reads them.

```kotlin dovy
import http.{Server, Router, EventSource, HttpError}

fun main(): Result<Unit, HttpError> {
    let router = Router()
        .events("/ticks/{from}") { sink ->
            let from = (sink.request.param("from") ?? "0").toInt() ?? 0
            for i in from..<from + 3 {
                _ = sink.send("tick $i", id = "$i")
            }
            _ = sink.comment("still here")
            _ = sink.send("first line\nsecond line", event = "note")
            _ = sink.retry(1500ms)
        }
    let server = Server(host = "127.0.0.1", port = 0, workers = 2).bind()?
    let port = server.port
    let serving = async { server.serve(router, connections = 1) }
    let source = EventSource.open("http://127.0.0.1:$port/ticks/7")?
    while true {
        let e = source.next()?
        if e == null {
            break
        }
        print("${e.event} [${e.id ?? "-"}]: ${e.data.replace("\n", " | ")}")
    }
    print("last id ${source.lastId ?? "none"}")
    source.close()
    (await serving)?
    return Ok(Unit)
}
```

```text
message [7]: tick 7
message [8]: tick 8
message [9]: tick 9
note [9]: first line | second line
last id 9
```

`.websocket(path) { ws -> }` upgrades a route to a WebSocket, with text and binary messages and the closing handshake; `WebSocket.connect("ws://…")` or `"wss://…"` is the client.

## TLS, HTTP/2 and HTTP/3

`Server(..., tls = TlsServerConfig(chain, key))` serves HTTPS, and `http.get(url, tls = config)` chooses which roots a client trusts. The server offers HTTP/2 through ALPN and the client uses it when offered; `serveHttp3` serves HTTP/3 over QUIC, which is written in Dovy. TLS 1.3 and 1.2 use AWS-LC for the cryptography, with certificate checks, OCSP and certificate transparency on the client side.

## gRPC

`import proto "file.proto" as name` reads a Protocol Buffers file at compile time: its messages become values, and each service a trait, a router and a client.

```kotlin dovy preview
import grpc
import proto "shop.proto" as shop

shared class Shop() : shop.Shop {
    fun place(request: shop.Order): Result<shop.Order> {
        if request.lines.isEmpty {
            return Err(grpc.GrpcStatus(grpc.INVALID_ARGUMENT, "an order needs lines"))
        }
        return Ok(shop.Order(id = "placed", status = shop.OrderStatus.Placed, lines = request.lines))
    }
}

// Serving, and calling it:
server.serve(shop.shopRouter(Shop()))
let client = shop.ShopClient("http://127.0.0.1:8080", timeout = 5s)
```

Unary calls, server streams, client streams and both-way streams are supported, with status codes and deadlines.

## GraphQL

A `@GraphQL` class's `@Query` and `@Mutation` methods are the root fields. The schema comes from the types, `enum`s with data become unions, `@Batch` fields load a whole level in one call, and results carry only the fields selected, through aliases, fragments, variables and directives.

```kotlin dovy preview
@GraphQL
shared class TodoGraph() {
    var items: List<Todo> = []

    @Query
    fun todos(state: State? = null, first: Int = 50): List<Todo> =
        items.filter { t -> state == null or t.state == state }.take(first)

    @Mutation
    fun addTodo(input: NewTodo): Todo {
        let t = Todo(items.count + 1, input.title, State.Open, input.tags)
        items.add(t)
        return t
    }
}
```

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.

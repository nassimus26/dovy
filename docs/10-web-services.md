# Web services and HTTP

The standard library has everything a web service needs: an HTTP server and client for HTTP/1.1, HTTP/2 and HTTP/3, TLS, WebSockets, server-sent events, controllers with validation, typed clients, OpenAPI, gRPC and GraphQL. Requests are served on fibers, so a handler is plain sequential code that may wait on a database or another service without blocking anything. Every program on this page is part of the compiler's test suite.

## Choosing the pieces

| You are building | Use |
|---|---|
| A small service or a few endpoints | A `Router` with handlers |
| A JSON API with validation, typed parameters and OpenAPI | `@Controller` classes |
| Partial updates of resources | `@Patch` routes taking `Partial<T>`: JSON Merge Patch or JSON Patch |
| Calls to another HTTP service | A typed client trait, or `http.get`/`http.post` with a pooled `Client` |
| Pushing events to browsers | Server-sent events (one way) or WebSockets (both ways) |
| Services talking to services with a schema | gRPC from `.proto` files |
| A flexible API for front ends | GraphQL from a `@GraphQL` class |

Every handler runs on its own fiber, so it is written as straight-line code: a database call or a call to another service parks the fiber, not a thread. A failure in a handler (a bug such as an index out of range, an integer overflow or `fail`) answers 500 with the text `internal server error`, writes the failure and its trace on the standard error, and the server goes on; the client is never told what failed. An `Err` that is not an `HttpStatus` is answered the same way, with status 500 and nothing about the error, which goes to the log. To tell the client something, return an `HttpStatus` with your own words. A header's name and value cannot hold a line break: `withHeader` and `Headers.with` fail on one, so a visitor's text placed in a header cannot add a header of its own.

## Routers and the server

A `Router` maps methods and paths to handlers. `{id}` captures a segment and `{path...}` the rest of the path. `Server(...).bind()` opens the port and `serve` handles connections on fibers.

```kotlin dovy preview
import dovy.http.{Server, Router, Response}

let router = Router()
    .get("/hello") { req -> Response.text("hello ${req.queryParam("name") ?? "world"}") }
    .get("/todos/{id}") { req -> Response.jsonText("{\"id\": ${req.param("id") ?? "?"}}") }
    .get("/files/{path...}") { req -> Response.text(req.param("path") ?? "") }
    .post("/echo") { req -> Response.bytes(req.body, "application/octet-stream", 201) }

let server = Server(host = "0.0.0.0", port = 8080, workers = 4).bind()?
server.serve(router)
```

**Which address it listens on.** `host = "0.0.0.0"` accepts connections from every network the machine is on, which is what a container or a server behind a load balancer needs. It is also what `Server(port = 8080)` does when no `host` is given. On your own computer, while you develop or run an exercise, write `host = "127.0.0.1"`: the server then answers this machine only, and nobody on the same Wi-Fi can reach it.

### Stopping in order

A deploy, `docker stop`, Kubernetes and Ctrl-C all ask a program to end before they force it (`SIGTERM`, `SIGINT`). A server that ignores the request is cut off in the middle of its answers. `serveUntilShutdown` hears it: the server stops accepting connections, answers the requests it has, and the call returns what asked.

```kotlin dovy no-run
import dovy.http.{HttpError, Router, Server}
import dovy.os.{Shutdown}

fun main(): Result<Unit, HttpError> {
    let by = Server(port = 8080).serveUntilShutdown(router)?
    print(if by == Shutdown.Interrupt then "stopped by the user" else "stopped by the system")
    return Ok(Unit)
}
```

When more than the server has to end (a scheduler, a consumer, a pool of connections), wait for the request yourself and close each piece:

```kotlin dovy no-run
let listening = Server(port = 8080).bind()?
let stop = async {
    os.awaitShutdown()      // parks this fiber until Ctrl-C or SIGTERM
    listening.close()       // requests being answered are answered
}
listening.serve(router)?
jobs.close()
db.close()
```

A second Ctrl-C or `SIGTERM` ends the program at once, so a shutdown that hangs can still be stopped. A program that never calls `os.awaitShutdown` or `os.shutdownAsked` ends on the first request, as before.

A service is also told things while it keeps running. `os.signals(Signal.Hangup)` gives the arrivals of `SIGHUP`, which `kill -HUP` and `systemctl reload` send to say "read the configuration again":

```dovy no-run
let reloads = os.signals(Signal.Hangup)      // from here SIGHUP no longer ends the program
let reloading = async {
    while true {
        reloads.next()                       // parks until the signal comes
        applySettings(readSettings())
    }
}
```

`Signal.User1` and `Signal.User2` are free for the program's own use, such as reopening its log files after a rotation. An arrival while the last one is being handled is not lost: the next `next()` returns at once. Windows has none of these signals, so there no arrival ever comes.

## Middleware and JSON bodies

`.use` wraps every request; the last one added is the outermost. A handler decodes its body with `req.json<T>()` and answers with `Response.json(value)`.

```kotlin dovy
import dovy.http.{Server, Router, Response, Request, HttpError, Headers}
import dovy.http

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
import dovy.http.{Request, Response, Headers}
import dovy.web
import dovy.web.{Created, HttpStatus}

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
400 {"type":"about:blank","title":"Bad Request","status":400,"detail":"title: length must be at least 1","errors":[{"path":"title","code":"length.min","message":"length must be at least 1"}]}
204 
200 hello bob
```

`router.handle(request)` answers a request without a network, which is how controllers are tested. `api.openApi()` gives the OpenAPI 3.1 document of a controller, with schemas from its types and constraints, and its router serves it at `/openapi.json`; `dovy doc --openapi` writes it to a file.

## Typed HTTP clients

A trait marked `@HttpClient` gets a generated client class that makes the calls its annotations describe.

```kotlin dovy
import dovy.http.{Server, HttpError}
import dovy.web
import dovy.web.{Created, HttpStatus}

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

## PATCH: partial updates

A PATCH request changes some fields of a resource and leaves the others. Dovy supports both standard formats: **JSON Merge Patch** (RFC 7396, `application/merge-patch+json`: the fields given replace the old ones, `null` removes) and **JSON Patch** (RFC 6902, `application/json-patch+json`: a list of `add`, `remove`, `replace`, `move`, `copy` and `test` operations). A `@Patch` route takes a `Partial<T>` body, which accepts either and applies it to a value of type `T`; the result is validated against `T`'s constraints before it is saved, and OpenAPI describes both formats.

```kotlin dovy
import dovy.format.json
import dovy.format.json.{JsonValue, Partial}

value Todo(pub id: Int, @Length(1..80) pub title: String, pub done: Bool = false, pub tags: List<String> = [], pub note: String? = null)

fun doc(text: String): JsonValue = json.parse(text).ok() ?? JsonValue.Null

fun merged(target: String, patch: String): String = json.mergePatch(doc(target), doc(patch)).show()

fun patched(target: String, ops: String): String = match json.jsonPatch(doc(target), doc(ops)) {
    Ok(v) -> v.show()
    Err(e) -> "error: ${e.message}"
}

fun main() {
    // RFC 7396, appendix A.
    print(merged("{\"a\":\"b\"}", "{\"a\":\"c\"}"))
    print(merged("{\"a\":\"b\"}", "{\"b\":\"c\"}"))
    print(merged("{\"a\":\"b\"}", "{\"a\":null}"))
    print(merged("{\"a\":\"b\",\"b\":\"c\"}", "{\"a\":null}"))
    print(merged("{\"a\":[\"b\"]}", "{\"a\":\"c\"}"))
    print(merged("{\"a\":{\"b\":\"c\"}}", "{\"a\":{\"b\":\"d\",\"c\":null}}"))
    print(merged("{\"a\":[{\"b\":\"c\"}]}", "{\"a\":[1]}"))
    print(merged("[\"a\",\"b\"]", "[\"c\",\"d\"]"))
    print(merged("{\"e\":null}", "{\"a\":1}"))
    print(merged("{}", "{\"a\":{\"bb\":{\"ccc\":null}}}"))

    // RFC 6902, appendix A.
    print(patched("{\"foo\":\"bar\"}", "[{\"op\":\"add\",\"path\":\"/baz\",\"value\":\"qux\"}]"))
    print(patched("{\"foo\":[\"bar\",\"baz\"]}", "[{\"op\":\"add\",\"path\":\"/foo/1\",\"value\":\"qux\"}]"))
    print(patched("{\"baz\":\"qux\",\"foo\":\"bar\"}", "[{\"op\":\"remove\",\"path\":\"/baz\"}]"))
    print(patched("{\"foo\":[\"bar\",\"qux\",\"baz\"]}", "[{\"op\":\"remove\",\"path\":\"/foo/1\"}]"))
    print(patched("{\"baz\":\"qux\",\"foo\":\"bar\"}", "[{\"op\":\"replace\",\"path\":\"/baz\",\"value\":\"boo\"}]"))
    print(patched("{\"foo\":{\"bar\":\"baz\",\"waldo\":\"fred\"},\"qux\":{\"corge\":\"grault\"}}", "[{\"op\":\"move\",\"from\":\"/foo/waldo\",\"path\":\"/qux/thud\"}]"))
    print(patched("{\"foo\":[\"all\",\"grass\",\"cows\",\"eat\"]}", "[{\"op\":\"move\",\"from\":\"/foo/1\",\"path\":\"/foo/3\"}]"))
    print(patched("{\"baz\":\"qux\",\"foo\":[\"a\",2,\"c\"]}", "[{\"op\":\"test\",\"path\":\"/baz\",\"value\":\"qux\"},{\"op\":\"test\",\"path\":\"/foo/1\",\"value\":2}]"))
    print(patched("{\"baz\":\"qux\"}", "[{\"op\":\"test\",\"path\":\"/baz\",\"value\":\"bar\"}]"))
    print(patched("{\"foo\":\"bar\"}", "[{\"op\":\"add\",\"path\":\"/child\",\"value\":{\"grandchild\":{}}}]"))
    print(patched("{\"foo\":\"bar\"}", "[{\"op\":\"add\",\"path\":\"/baz/bat\",\"value\":\"qux\"}]"))
    print(patched("{\"foo\":[\"bar\"]}", "[{\"op\":\"add\",\"path\":\"/foo/-\",\"value\":[\"abc\",\"def\"]}]"))
    print(patched("{\"/\":9,\"~1\":10}", "[{\"op\":\"test\",\"path\":\"/~01\",\"value\":10},{\"op\":\"copy\",\"from\":\"/~1\",\"path\":\"/c\"}]"))
    print(patched("{\"foo\":1}", "[{\"op\":\"replace\",\"path\":\"/foo\",\"value\":2},{\"op\":\"remove\",\"path\":\"/nope\"}]"))
    print(patched("{\"foo\":[1]}", "[{\"op\":\"add\",\"path\":\"/foo/01\",\"value\":2}]"))

    // Partial<T>: only the fields sent change; the result is checked.
    let todo = Todo(7, "write the docs", tags = ["docs"])
    let p = json.decode<Partial<Todo>>("{\"done\":true,\"note\":\"by Friday\"}").ok() ?? fail("decode")
    print(p.fields())
    print(json.encode(json.applyPatch(todo, p).ok() ?? fail("apply")))
    let ops = json.decode<Partial<Todo>>("[{\"op\":\"add\",\"path\":\"/tags/-\",\"value\":\"urgent\"},{\"op\":\"remove\",\"path\":\"/note\"}]").ok() ?? fail("decode")
    print("${ops.isJsonPatch} ${ops.fields()}")
    print(json.encode(json.applyPatch(Todo(7, "write the docs", tags = ["docs"], note = "x"), ops).ok() ?? fail("apply")))
    let empty = json.decode<Partial<Todo>>("{\"title\":\"\"}").ok() ?? fail("decode")
    match json.applyPatch(todo, empty) {
        Ok(_) -> print("accepted")
        Err(e) -> print("refused: ${e.message}")
    }
    let wrong = json.decode<Partial<Todo>>("{\"done\":\"yes\"}").ok() ?? fail("decode")
    match json.applyPatch(todo, wrong) {
        Ok(_) -> print("accepted")
        Err(e) -> print("refused: ${e.message}")
    }
    let cleared = Partial<Todo>.merge([json.JsonMember("note", JsonValue.Null)])
    print(json.encode(json.applyPatch(Todo(7, "write the docs", note = "gone"), cleared).ok() ?? fail("apply")))
}
```

```text
{"a":"c"}
{"a":"b","b":"c"}
{}
{"b":"c"}
{"a":"c"}
{"a":{"b":"d"}}
{"a":[1]}
["c","d"]
{"e":null,"a":1}
{"a":{"bb":{}}}
{"foo":"bar","baz":"qux"}
{"foo":["bar","qux","baz"]}
{"foo":"bar"}
{"foo":["bar","baz"]}
{"baz":"boo","foo":"bar"}
{"foo":{"bar":"baz"},"qux":{"corge":"grault","thud":"fred"}}
{"foo":["all","cows","eat","grass"]}
{"baz":"qux","foo":["a",2,"c"]}
error: operation 0: the test of `/baz` failed
{"foo":"bar","child":{"grandchild":{}}}
error: operation 0: `/baz` does not exist
{"foo":["bar",["abc","def"]]}
{"/":9,"~1":10,"c":9}
error: operation 1: `/nope` does not exist
error: operation 0: `/foo/01` is not an index of the array
[done, note]
{"id":7,"title":"write the docs","done":true,"tags":["docs"],"note":"by Friday"}
true [tags, note]
{"id":7,"title":"write the docs","done":false,"tags":["docs","urgent"],"note":null}
refused: $.title: length must be at least 1
refused: $.done: expected a boolean, found a string
{"id":7,"title":"write the docs","done":false,"tags":[],"note":null}
```

The same patches through a controller and a repository row:

```kotlin dovy
import dovy.http.{Request, Response, Headers}
import dovy.format.json
import dovy.format.json.{Partial}
import dovy.sql
import dovy.sql.{Crud, Migration}
import dovy.web
import dovy.web.{HttpStatus}

@Table("todos")
value Todo(@Id pub id: Int, @Length(1..40) pub title: String, pub done: Bool = false, pub note: String? = null)

@Repository
trait TodoRepo : Crud<Todo, Int> {
}

shared class Todos {
    var current = Todo(1, "write the docs", note = "draft")

    pub fun todo(): Todo = current

    // Apply `changes` to the todo `id` under the lock: the new todo, null
    // when there is none, or why the patch was refused.
    pub fun patch(id: Int, changes: Partial<Todo>): Result<Todo?, HttpStatus> {
        if id != current.id {
            return Ok(null)
        }
        current = match json.applyPatch(current, changes) {
            Ok(t) -> t
            Err(e) -> return Err(HttpStatus(422, e.message))
        }
        return Ok(current)
    }
}

@Controller("/todos")
shared class TodoApi(todos: Todos) {
    @Patch("/{id}")
    fun edit(id: Int, @Body changes: Partial<Todo>): Result<Todo?, HttpStatus> = todos.patch(id, changes)
}

fun show(r: Response) {
    print("${r.status} ${r.bodyText().ok() ?? ""}")
}

fun main(): Result<Unit> {
    let todos = Todos()
    let api = TodoApi(todos)
    let router = api.router()
    let merge = Headers().with("content-type", "application/merge-patch+json")
    let ops = Headers().with("content-type", "application/json-patch+json")
    show(router.handle(Request("PATCH", "/todos/1", headers = merge, body = "{\"done\":true,\"note\":null}".bytes())))
    show(router.handle(Request("PATCH", "/todos/1", headers = ops, body = "[{\"op\":\"test\",\"path\":\"/done\",\"value\":true},{\"op\":\"replace\",\"path\":\"/title\",\"value\":\"ship it\"}]".bytes())))
    // Refused: a constraint, a failed test, a missing row; nothing changes.
    show(router.handle(Request("PATCH", "/todos/1", headers = merge, body = "{\"title\":\"\"}".bytes())))
    show(router.handle(Request("PATCH", "/todos/1", headers = ops, body = "[{\"op\":\"test\",\"path\":\"/done\",\"value\":false}]".bytes())))
    show(router.handle(Request("PATCH", "/todos/9", headers = merge, body = "{\"done\":true}".bytes())))
    print(todos.todo().title)
    // OpenAPI: both patch media types.
    let doc = json.parse(api.openApi().text()).ok()
    let content = doc?.get("paths")?.get("/todos/{id}")?.get("patch")?.get("requestBody")?.get("content")
    match content ?? json.JsonValue.Null {
        json.JsonValue.Object(members) -> print(members.map { it.key })
        else -> print("no body")
    }
    print(doc?.get("components")?.get("schemas")?.get("JsonPatchOperation") != null)

    // A repository row: read, patched, checked, updated; the key stays.
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table todos (id integer primary key, title text, done integer, note text)")])?
    let repo: any TodoRepo = TodoRepoImpl(db)
    repo.insert(Todo(1, "write the docs", note = "draft"))?
    let p = json.decode<Partial<Todo>>("{\"done\":true,\"note\":null}").ok() ?? fail("decode")
    let patched = sql.patch(repo, 1, p)?
    print("${patched.done} ${patched.note ?? "none"} ${(repo.get(1)?).done}")
    let rekey = json.decode<Partial<Todo>>("{\"id\":2}").ok() ?? fail("decode")
    match sql.patch(repo, 1, rekey) {
        Ok(_) -> print("accepted")
        Err(e) -> print("refused: ${e.message}")
    }
    match sql.patch(repo, 9, p) {
        Ok(_) -> print("accepted")
        Err(e) -> print("refused: ${e.message}")
    }
    return Ok(())
}
```

```text
200 {"id":1,"title":"write the docs","done":true,"note":null}
200 {"id":1,"title":"ship it","done":true,"note":null}
422 $.title: length must be at least 1
422 operation 0: the test of `/done` failed
404 not found
ship it
[application/merge-patch+json, application/json-patch+json, application/json]
true
true none true
refused: $.id: the key of a row cannot be patched
refused: no row
```

## Timeouts and failures

A client call's `timeout` covers the whole exchange, so a slow server ends the call with a `TimedOut` error instead of a hung fiber:

```kotlin dovy
import dovy.http.{Server, Router, Response, HttpError, HttpErrorKind}
import dovy.http

fun main(): Result<Unit, HttpError> {
    let router = Router()
        .get("/fast") { req -> Response.text("fast") }
        .get("/slow") { req ->
            sleep(400ms)
            Response.text("slow")
        }
    let server = Server(host = "127.0.0.1", port = 0, workers = 2).bind()?
    let port = server.port
    let serving = async { server.serve(router, connections = 3) }
    let base = "http://127.0.0.1:$port"
    let fast = http.get("$base/fast", timeout = 2s)?
    print("${fast.status} ${fast.bodyText()?}")
    match http.get("$base/slow", timeout = 50ms) {
        Ok(r) -> print("unexpected ${r.status}")
        Err(e) -> print("slow: ${e.kind == HttpErrorKind.TimedOut}")
    }
    let late = http.get("$base/slow")?
    print("${late.status} ${late.bodyText()?}")
    (await serving)?
    return Ok(Unit)
}
```

```text
200 fast
slow: true
200 slow
```

A client has `Server(requestTimeout = 60s)` to send its request, counted from its connection or from the last answer, with a second more for each KiB of the body that arrives. A slower client is disconnected, so connections that send nothing do not hold the server's workers; `null` removes the limit. A client that stops reading what it is sent, an answer, an event stream or a WebSocket, is disconnected after the same time; one that reads slowly is not. How long a handler takes is not limited by it. A route that streams its body gives the client this long for each piece instead.

On the server side, wrap a handler's slow parts in `timeout(d) { }`, and use the `resilience` package (`retry`, `Breaker`, `Bulkhead`) around calls to other services ([Application services](11-application-services.md#resilience)).

## Streamed bodies

`.stream(method, path) { exchange -> ... }` serves a request whose body is read as it arrives and whose response is sent piece by piece. The handler starts as soon as the request's headers are in: `exchange.receive()` gives the next piece of the body (null at its end), `exchange.send(bytes)` sends a piece of the response at once, and `exchange.finish(trailers)` ends it. A client that leaves half-way ends the body early: check `exchange.isCancelled` before you take what arrived for the whole. `exchange.abort()` breaks a response off, so that the client does not take half of it for all. The server's `maxBody` does not apply to a streamed body, so count the bytes yourself when they come from outside.

`client.stream(method, url)` is the other side, on an HTTP/2 connection of the client; `http.Pool` streams over HTTP/1.1 (below). gRPC's streaming calls run on streamed routes.

```kotlin dovy
import dovy.http
import dovy.http.{Server, Headers}

fun main(): Result<Unit, http.HttpError> {
    let router = http.Router()
        .stream("POST", "/echo") { ex ->
            ex.respond(200, Headers().with("x-kind", "echo"))
            while true {
                let piece = ex.receive() ?? break
                ex.send("got ${piece.count};".bytes())
            }
            ex.finish(Headers().with("x-done", "yes"))
        }
    let server = Server(host = "127.0.0.1", port = 0, workers = 2).bind()?
    let serving = async { server.serve(router, connections = 2) }
    let client = http.Client(priorKnowledge = true)
    let s = client.stream("POST", "http://127.0.0.1:${server.port}/echo")?
    s.send("abc".bytes())?
    let first = s.receive()? ?? Bytes.empty()
    print(first.decodeUtf8() ?? "")
    print(s.response()?.status ?? 0)
    s.send("hello".bytes())?
    print((s.receive()? ?? Bytes.empty()).decodeUtf8() ?? "")
    s.finish()?
    while true {
        let p = s.receive()? ?? break
        print("more ${p.count}")
    }
    print(s.trailers().get("x-done") ?? "none")
    s.close()
    // The same route over HTTP/1.1.
    let whole = http.send("POST", "http://127.0.0.1:${server.port}/echo", "xyz".bytes())?
    print("${whole.status} ${whole.bodyText()?}")
    client.close()
    let _ = await serving
    return Ok(())
}
```

## Calling services from a server

An `http.Client` belongs to one fiber. In a server, where each request runs on a fiber of its own, share one `http.Pool`: it keeps connections open between calls, whoever makes them.

```kotlin dovy
import dovy.http
import dovy.http.{Pool, Response, Router, Server}

fun main(): Result<Unit, http.HttpError> {
    let orders = Server(host = "127.0.0.1", port = 0, workers = 4).bind()?
    let serving = async { orders.serve(Router().get("/orders/{id}") { r -> Response.text("order ${r.param("id") ?? ""}") }) }
    let pool = Pool()
    for id in 1..3 {
        let r = pool.send("GET", "http://127.0.0.1:${orders.port}/orders/$id", timeout = 2s)?
        print(r.bodyText()?)
    }
    print("${pool.opened} connection")
    pool.close()
    orders.close()
    let _ = await serving
    return Ok(())
}
```

For long bodies, `pool.open(method, url, length = -1)` gives a `Call`: `send` and `finish` for the request, `response` and `receive` for the answer, and `close` to give up. The answer is read once the request's body has been sent. A pool speaks HTTP/1.1.

`http.tunnel(exchange, url, headers)` passes a WebSocket on to another server, from a streamed `GET` route.

## Server-sent events and WebSockets

`.events(path)` streams server-sent events, and `EventSource` reads them.

```kotlin dovy
import dovy.http.{Server, Router, EventSource, HttpError}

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

`Server(..., tls = TlsServerConfig(chain, key))` serves HTTPS, and `http.get(url, tls = config)` chooses which roots a client trusts. The server offers HTTP/2 through ALPN and the client uses it when offered; `serveHttp3` serves HTTP/3 over QUIC, which is written in Dovy, with requests of `maxBody` bytes at most (16 MiB unless told otherwise). TLS 1.3 and 1.2 use AWS-LC for the cryptography, with certificate checks, OCSP and certificate transparency on the client side.

## gRPC

`import proto "file.proto" as name` reads a Protocol Buffers file at compile time: its messages become values, and each service a trait, a router and a client.

```kotlin dovy preview
import dovy.grpc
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

Unary calls, server streams, client streams and both-way streams are supported, with status codes and deadlines. A stream is a `Seq`: over HTTP/2 each message is sent as soon as it is made and read as soon as it arrives, so a server stream can go on without end, and a request of a both-way call can wait for the answer to the one before. A complete service, served and called over HTTP/2:

```kotlin dovy
import dovy.grpc
import dovy.http
import dovy.http.{Server, HttpError}
import proto "proto_messages.proto" as shop

shared class Shop() : shop.Shop {
    fun place(request: shop.Order): Result<shop.Order> {
        if request.lines.isEmpty {
            return Err(grpc.GrpcStatus(grpc.INVALID_ARGUMENT, "an order needs lines — at least one"))
        }
        return Ok(shop.Order(id = "placed-${request.lines.count}", status = shop.OrderStatus.Placed, lines = request.lines))
    }

    // Without end: the client takes what it wants and cancels the call.
    fun watch(request: shop.Customer): Seq<shop.Order, any Error> {
        let name = request.name
        return seq {
            yield(shop.Order(id = "$name-1"))
            yield(shop.Order(id = "$name-2", status = shop.OrderStatus.Shipped))
            var i = 3
            while true {
                yield(shop.Order(id = "$name-$i"))
                i += 1
            }
        }
    }

    fun collect(requests: Seq<shop.OrderLine, any Error>): Result<shop.Order> =
        Ok(shop.Order(id = "collected", lines = requests.tryToList()?))

    // Each answer is sent as soon as its request has arrived.
    fun echo(requests: Seq<shop.Test1, any Error>): Seq<shop.Test1, any Error> =
        requests.map { r -> shop.Test1(a = r.a * 10) }
}

fun main(): Result<Unit, HttpError> {
    let server = Server(host = "127.0.0.1", port = 0, workers = 2).bind()?
    let serving = async { server.serve(shop.shopRouter(Shop()), connections = 7) }
    let pooled = shop.ShopClient("http://127.0.0.1:${server.port}", timeout = 5s)
    let client: any shop.Shop = pooled
    match client.place(shop.Order(lines = [shop.OrderLine("tea", 2)])) {
        Ok(o) -> print("${o.id} ${o.status} ${o.lines}")
        Err(e) -> print("failed: ${e.message}")
    }
    match client.place(shop.Order()) {
        Ok(o) -> print("unexpected $o")
        Err(e) -> print(e.message)
    }
    // Streams: server, client and both ways.
    match client.watch(shop.Customer(name = "ana")).take(4).tryToList() {
        Ok(orders) -> print(orders.map { o -> "${o.id} ${o.status}" })
        Err(e) -> print("failed: ${e.message}")
    }
    match client.collect(Seq.of([shop.OrderLine("tea", 1), shop.OrderLine("milk", 3)]).mapError<any Error> { e -> e }) {
        Ok(o) -> print("${o.id} ${o.lines}")
        Err(e) -> print("failed: ${e.message}")
    }
    // Each request waits for the answer to the one before: only a call
    // whose messages go out and come in as they are made gets through.
    let answered = Channel<Int>(4)
    let requests: Seq<shop.Test1, any Error> = seq {
        var a = 1
        while a <= 3 {
            yield(shop.Test1(a = a))
            let got = answered.receive() ?? break
            a = got / 10 + 1
        }
    }
    var echoed = List<Int>()
    for x in client.echo(requests) {
        echoed.add(x.a)
        answered.send(x.a)
    }
    print(echoed)
    let missing = grpc.call("http://127.0.0.1:${server.port}", "/shop.v1.Shop/Nope", Bytes.empty())
    print(missing)
    // gRPC-Web over HTTP/1.1: the message, then the status as a last frame.
    let web = http.send("POST", "http://127.0.0.1:${server.port}/shop.v1.Shop/Place", grpc.frame(shop.Order(lines = [shop.OrderLine("tea", 1)]).encode()), http.Headers().with("content-type", "application/grpc-web+proto"))?
    print("${web.status} ${web.header("content-type") ?? ""} ${web.body.count}")
    print((web.body.drop(web.body.count - 15).decodeUtf8() ?? "").trim())
    // A streaming call over gRPC-Web is answered whole.
    let webEcho = http.send("POST", "http://127.0.0.1:${server.port}/shop.v1.Shop/Echo", grpc.frameAll([shop.Test1(a = 4).encode(), shop.Test1(a = 5).encode()]), http.Headers().with("content-type", "application/grpc-web+proto"))?
    print("${webEcho.status} ${webEcho.body.count}")
    // A message that says it is longer than the server takes is refused
    // before it is gathered.
    let long = http.send("POST", "http://127.0.0.1:${server.port}/shop.v1.Shop/Echo", Bytes.fromHex("007fffffff0801") ?? Bytes.empty(), http.Headers().with("content-type", "application/grpc-web+proto"))?
    print((long.body.drop(5).decodeUtf8() ?? "").trim().replace("\r\n", " "))
    // Reflection, as grpcurl asks it: the services, then the file that
    // declares one.
    let reflection = http.Client(priorKnowledge = true)
    let ask = grpc.ProtoWriter()
    ask.string(7, "*")
    let about = grpc.ProtoWriter()
    about.string(4, "shop.v1.Shop")
    let answers = grpc.streamOn(reflection, "http://127.0.0.1:${server.port}", "/grpc.reflection.v1.ServerReflection/ServerReflectionInfo", Seq.of([ask.toBytes(), about.toBytes()]).mapError<any Error> { e -> e }).tryToList()
    match answers {
        Ok(all) -> print("reflection: ${all.count} answers, ${all[0].count} and ${all[1].count} bytes")
        Err(e) -> print("failed: ${e.message}")
    }
    reflection.close()
    // The health service answers SERVING (1).
    print((grpc.call("http://127.0.0.1:${server.port}", "/grpc.health.v1.Health/Check", Bytes.empty()).ok() ?? Bytes.empty()).hex())
    // The calls went over one kept connection.
    print("opened ${pooled.opened()}")
    pooled.close()
    let _ = await serving
    return Ok(())
}
```

```text
placed-1 Placed [OrderLine(sku=tea, quantity=2)]
gRPC status 3: an order needs lines — at least one
[ana-1 Unspecified, ana-2 Shipped, ana-3 Unspecified, ana-4 Unspecified]
collected [OrderLine(sku=tea, quantity=1), OrderLine(sku=milk, quantity=3)]
[10, 20, 30]
Err(GrpcStatus(code=12, details=HTTP status 404))
200 application/grpc-web+proto 46
grpc-status:0
200 34
grpc-status:8 grpc-message:a message of more than 16777216 bytes
reflection: 2 answers, 23 and 903 bytes
0801
opened 1
```


## GraphQL

A `@GraphQL` class's `@Query`, `@Mutation` and `@Subscription` methods are the root fields. A subscription returns a `Seq` of events, served over WebSocket (`graphql-transport-ws`) at the same path and over server-sent events at `path/stream`. The schema comes from the types, `enum`s with data become unions, fields of type `any Trait` become interfaces, `@Batch` fields load a whole level in one call, and results carry only the fields selected, through aliases, fragments, variables and directives.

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

A `@GraphQLClient` trait calls a GraphQL service: each `@Operation` is checked against the schema file while the program is compiled, its variables against the method's parameters and its selection against the result type, so a misspelt field or a nullable result read as non-null is a build error. The generated `ShelfClient(url)` implements the trait.

```kotlin dovy preview
import dovy.graphql
import dovy.http
import dovy.http.{Server, HttpError}
import dovy.format.json

value Author(pub name: String, pub born: Int)

value Book(pub id: Int, pub title: String, pub author: Author)

@GraphQL
shared class Library() {
    @Query
    fun book(id: Int): Book? = if id == 1 { Book(1, "Dune", Author("Herbert", 1920)) } else { null }

    @Query
    fun books(): List<Book> = [Book(1, "Dune", Author("Herbert", 1920)), Book(2, "Emma", Author("Austen", 1775))]

    @Query
    fun closed(): Result<Int, graphql.GraphQLFailure> = Err(graphql.GraphQLFailure("the library is closed"))
}

// What the client reads: the fields it selects, and no others.
value Writer(pub name: String)

value Entry(pub title: String, pub author: Writer)

value Title(pub title: String)

@GraphQLClient(schema = "graphql_client.graphql")
trait Shelf {
    @Operation("query(\$id: Int!) { book(id: \$id) { title author { name } } }")
    fun book(id: Int): Result<Entry?>

    @Operation("{ books { title } }")
    fun titles(): Result<List<Title>>

    @Operation("query { closed }")
    fun closed(): Result<Int>
}

fun main(): Result<Unit, HttpError> {
    let library = Library()
    // The schema file is the server's own schema.
    print(Library.graphqlSchema() == embed("graphql_client.graphql"))
    let server = Server(host = "127.0.0.1", port = 0, workers = 2).bind()?
    let serving = async { server.serve(library.graphqlRouter(), connections = 4) }
    let shelf: any Shelf = ShelfClient("http://127.0.0.1:${server.port}/graphql")
    match shelf.book(1) {
        Ok(e) -> print(e)
        Err(e) -> print("error: ${e.message}")
    }
    match shelf.book(2) {
        Ok(e) -> print(e)
        Err(e) -> print("error: ${e.message}")
    }
    match shelf.titles() {
        Ok(ts) -> print(ts.map { t -> t.title })
        Err(e) -> print("error: ${e.message}")
    }
    match shelf.closed() {
        Ok(n) -> print(n)
        Err(e) -> print("error: ${e.message}")
    }
    (await serving)?
    return Ok(())
}
```

## OpenAPI

`dovy doc --openapi` writes the OpenAPI document of a program's controllers: paths, parameters, bodies, responses and the validation constraints of each type. `import openapi "spec.yaml"` goes the other way and generates a typed client from someone else's document.

```kotlin dovy
import dovy.http.{Request}
import dovy.format.json
import dovy.web
import dovy.web.{Created, HttpStatus}

enum Status { Open, Done }

value TodoId(pub value: Int)

value Todo(pub id: TodoId, pub title: String, pub status: Status = Status.Open, pub tags: Set<String> = Set(), pub parent: TodoId? = null)

value NewTodo(@Length(1..40) pub title: String, @Range(0..5) pub priority: Int = 0, @Email pub owner: String? = null)

@Controller("/todos")
shared class TodoApi() {
    @Get
    fun list(@Query status: Status? = null, @Query limit: Int = 50): List<Todo> = []

    @Get("/{id}")
    fun find(id: Int): Result<Todo?, HttpStatus> = Ok(null)

    @Post
    fun add(@Body todo: NewTodo, @RequestHeader("x-user") user: String): Created<Todo> = Created(Todo(TodoId(1), todo.title))

    @Delete("/{id}")
    fun remove(id: Int) {
    }

    @Get("/counts")
    fun counts(): Map<String, Int> = Map()

    @Get("/hello/{name}")
    fun hello(name: String): String = "hello $name"
}

fun main() {
    let api = TodoApi()
    print(api.openApi().text())
    let served = api.router().handle(Request("GET", "/openapi.json"))
    print("${served.status} ${served.headers.get("content-type") ?? ""} ${(served.bodyText().ok() ?? "") == api.openApi().text()}")
    // The document reads back as JSON.
    let doc = json.parse(api.openApi().text()).ok()
    print(doc?.get("paths")?.get("/todos/{id}")?.get("get")?.get("operationId") != null)
}
```

```text
{"openapi":"3.1.0","info":{"title":"TodoApi","version":"1.0.0"},"paths":{"/todos":{"get":{"operationId":"list","parameters":[{"name":"status","in":"query","required":false,"schema":{"anyOf":[{"type":"string","enum":["Open","Done"]},{"type":"null"}]}},{"name":"limit","in":"query","required":false,"schema":{"type":"integer","format":"int64"}}],"responses":{"200":{"description":"OK","content":{"application/json":{"schema":{"type":"array","items":{"$ref":"#/components/schemas/Todo"}}}}},"400":{"description":"A parameter or the body cannot be read, or breaks a constraint"}}},"post":{"operationId":"add","parameters":[{"name":"x-user","in":"header","required":true,"schema":{"type":"string"}}],"requestBody":{"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/NewTodo"}}}},"responses":{"201":{"description":"Created","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Todo"}}}},"400":{"description":"A parameter or the body cannot be read, or breaks a constraint"}}}},"/todos/{id}":{"get":{"operationId":"find","parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"integer","format":"int64"}}],"responses":{"200":{"description":"OK","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Todo"}}}},"404":{"description":"Not found"},"400":{"description":"A parameter or the body cannot be read, or breaks a constraint"},"default":{"description":"An error, with its status and message"}}},"delete":{"operationId":"remove","parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"integer","format":"int64"}}],"responses":{"204":{"description":"No content"},"400":{"description":"A parameter or the body cannot be read, or breaks a constraint"}}}},"/todos/counts":{"get":{"operationId":"counts","responses":{"200":{"description":"OK","content":{"application/json":{"schema":{"type":"object","additionalProperties":{"type":"integer","format":"int64"}}}}}}}},"/todos/hello/{name}":{"get":{"operationId":"hello","parameters":[{"name":"name","in":"path","required":true,"schema":{"type":"string"}}],"responses":{"200":{"description":"OK","content":{"text/plain":{"schema":{"type":"string"}}}},"400":{"description":"A parameter or the body cannot be read, or breaks a constraint"}}}}},"components":{"schemas":{"Todo":{"type":"object","properties":{"id":{"type":"integer","format":"int64"},"title":{"type":"string"},"status":{"type":"string","enum":["Open","Done"]},"tags":{"type":"array","uniqueItems":true,"items":{"type":"string"}},"parent":{"anyOf":[{"type":"integer","format":"int64"},{"type":"null"}]}},"required":["id","title"]},"NewTodo":{"type":"object","properties":{"title":{"type":"string","minLength":1,"maxLength":40},"priority":{"type":"integer","format":"int64","minimum":0,"maximum":5},"owner":{"anyOf":[{"type":"string"},{"type":"null"}],"format":"email"}},"required":["title"]}}}}
200 application/json true
true
```

## An API gateway

The `gateway` package (`src/packages/gateway`) gives several services one address, with sign-in, limits and failures handled in one place:

```kotlin dovy preview
import dovy.gateway.{Gateway, Path}
import dovy.http.{Server}
import dovy.security.{Rule, Security, bearer}

let gate = Gateway([
    Path("/admin/{rest...}", ["http://admin:8080"], rule = Rule.withRole("admin")),
    Path("/catalog/{rest...}", ["http://catalog:8080/api"], rule = Rule.public(), strip = "/catalog"),
    Path("/orders/{rest...}", ["http://orders-1:8080", "http://orders-2:8080"], limit = 100, per = 1min),
])
Server(port = 8080).serve(Security([bearer(tokens)]).protect(gate))
```

The first path that matches takes the request, so put the narrow ones first. A path needs a caller who has signed in unless its `rule` says otherwise. The service reads the caller from `X-User-Id` and `X-User-Roles`, which only the gateway can set, so let nothing but the gateway reach the services. Addresses take turns, and one that keeps failing is left alone for a while (`failures`, `reset`).

Bodies pass through as they arrive, both ways, so a large upload or a long answer takes no memory. WebSockets are carried to their service, after the same sign-in and limits. `timeout` is the longest wait for the answer to begin and for each piece of it, not for the whole.

The gateway speaks HTTP/1.1 to the services, so it does not carry gRPC. A client's WebSocket must come over HTTP/1.1, as browsers open them, and over TLS 1.3 when it is encrypted.

## Links in responses

The `hypermedia` package (`src/packages/hypermedia`) puts links in a response, so that a client follows them instead of building addresses:

```kotlin dovy preview
import dovy.hypermedia
import dovy.hypermedia.{Link}

fun show(order: Order): Response = hypermedia.resource(order, [
    Link("self", "/orders/${order.id}"),
    Link("cancel", "/orders/${order.id}/cancel", title = "Cancel it"),
])

fun page(orders: List<Order>, n: Int, total: Int): Response =
    hypermedia.collection("orders", orders, hypermedia.pageLinks("/orders", n, 20, total), { o -> [Link("self", "/orders/${o.id}")] })
```

The body is HAL: the order's own fields, and its links in `_links`. To keep the body as it is, put `hypermedia.linkHeader(links)` in a `Link` header.

## Tools for AI agents

The `mcp` package lets AI agents call the methods of a service. Add it with `dovy add mcp`, mark a method with `@Tool` and say what it does; the same method can also be a route:

```kotlin dovy preview
import dovy.http.{Server}
import dovy.mcp.{About, McpServer, Tool, ToolError}
import dovy.web

@Controller("/items")
shared class Stock() {
    var units: Map<String, Int> = ["plumbus": 5]

    @Get("/{item}/stock")
    @Tool("Get the number of units of an item in stock", readOnly = true)
    pub fun unitsOf(@About("The item's name") item: String): Int = units[item] ?? 0

    @Tool("Take units of an item out of the stock")
    pub fun reserve(item: String, @Positive count: Int): Result<Int> {
        let left = units[item] ?? return Err(ToolError("there is no `$item`"))
        if left < count {
            return Err(ToolError("only $left left"))
        }
        units[item] = left - count
        return Ok(left - count)
    }
}

fun main(): Result<Unit> {
    let stock = Stock()
    let agents = McpServer("shop").offer(stock)
    Server(host = "127.0.0.1", port = 8080).serve(stock.router().include(agents.router()))?
    return Ok(())
}
```

`GET /items/plumbus/stock` answers a browser, and agents find both tools at `/mcp`. The names, the parameters and the result are described from the types.

**Who can call the tools.** Everyone who can reach the server: this example asks for no sign-in, and `host = "127.0.0.1"` keeps it to your own computer. Without `host`, the whole network can call them. Before you open it, ask for a sign-in:

```kotlin dovy no-run
let app = Security([bearer(tokens)]).protect(Routes().add(stock).with(agents, Rule.signedIn()))
Server(port = 8080).serve(app)?
```

- Each route of the service then says who may call it, with `@Auth` or `@Public`. A controller that does so keeps what changes, such as `units`, in a `shared class` of its own.
- `@Auth` on a method that a tool calls is then checked for the agent's caller.
- `@Allow` is checked on routes only, so a tool must not call a method that relies on it.
- The agent never says who calls: a parameter that holds a `Principal` or a `Request`, at any depth, does not compile. Read `Principal.current()` in the method.
- A web page on another site needs its address in `McpServer("shop", origins = ["https://app.example.com"])`, and in `Security(..., defences = Defences(cors = Cors(["https://app.example.com"])))`.

**What the agent reads.** The message of a `ToolError`, a constraint that does not hold, and what a route would answer with a status under 500. Any other error, a text in `Err("...")` included, is only "the tool failed", and the details go to your log. A result is written as a route writes it: `@Hidden` fields are in it, and `@Skip` leaves a field out.

**A route that is a tool too.** `@Body`, `@Validated` and `@RequestHeader` do not go on a method marked `@Tool`, since the route's own checks would not run for an agent. Give the tool a method of its own.

For an agent that starts your program itself, call `agents.serveStdio()` instead of serving, and print nothing else.

**Test which tools are offered.** With Dovy 0.5.4, a method that has both `@Tool` and an annotation such as `@Auth` or `@Transactional` is not offered, and nothing stops the program; from 0.5.5 it is, with what the annotation does. For 0.5.4, put `@Tool` on a method that calls the other one, and keep a test with the list you expect:

```kotlin dovy no-run
test "the tools offered to agents" {
    assert McpServer("shop").offer(Stock()).toolNames == ["unitsOf", "reserve"]
}
```

## Pitfalls

- **Blocking calls in handlers.** There are none to worry about: I/O parks the fiber. But CPU-heavy work in a handler holds its core; split it with `parMap` or move it to a worker pool ([Producers and consumers](21-producer-consumer.md#a-pool-of-workers)).
- **No timeouts.** Give every outgoing call a `timeout`, and every incoming request a limit, or one slow dependency holds every fiber that waits for it.
- **Unbounded request bodies.** Set the server's body limit for the largest request you accept, and stream large uploads instead of reading them whole.
- **Shared state in controllers.** A controller is a `shared class`: its `var` fields are locked per call. Keep state in a database or a `sync` collection, not in controller fields.
- **PUT for partial updates.** PUT replaces the whole resource; use PATCH with `Partial<T>` for changes of some fields, so a client that does not know a new field does not erase it.
- **Validation in handlers.** Put constraints on the types: they are checked when the body is decoded, for every route that takes the type.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.

# Scripting and shared hosting

Any Dovy program can run Dovy scripts while it runs: rules, formulas, automations and extensions its users write, checked when they are loaded, sandboxed, and bounded in time and memory. The same engine serves websites: `dovy serve` runs a folder of `.dovy` pages next to HTML, CSS and images, as PHP hosting runs `.php` files. This page is the guide; [chapter 31](../spec/31-scripting.md) of the specification is the reference, and the [tutorial](../tutorials/16-scripting-and-web-pages.md) builds both step by step.

## Scripts in your program

The `script` package of the standard library holds the engine: parser, checker, interpreter and sandbox, written in Dovy. A program that does not import it links none of it. It has two interpreters: the compact one, in your program, runs the part of the language rules and formulas need, and the full one runs the whole language with the compiler's own front end ([below](#the-whole-language-enginefull)).

```kotlin dovy
import script.{ScriptHost, ScriptValue, Allow, Limits}

fun main() {
    let host = ScriptHost(allow = Allow(packages = ["math", "text"]), limits = Limits(time = 50ms, depth = 100))

    // A formula with named inputs.
    let vars = ["price": ScriptValue.float(19.9), "qty": ScriptValue.int(3)]
    print(host.eval("price * f64(qty) * 0.8", vars))

    // A script with functions, called by name.
    let s = host.compile("greet.dovy", """
        import text

        fun greet(name: String, times: Int = 1): String {
            var parts: List<String> = []
            for i in 1..times {
                parts.add("Hello, \${text.escapeHtml(name)}!")
            }
            return parts.join(" ")
        }
        """).ok() ?? fail("not loaded")
    print(s.call("greet", [ScriptValue.text("<Ada>"), ScriptValue.int(2)]))

    // What the sandbox refuses, before anything runs.
    for src in ["import os\nprint(os.env(\"HOME\"))", "fun total(): Int = 1\nprint(totl())"] {
        match host.compile("bad.dovy", src) {
            Ok(_) -> print("loaded")
            Err(e) -> print(e.message)
        }
    }

    // A limit stops the script, never the program.
    let deep = host.compile("deep.dovy", "fun f(n: Int): Int = f(n + 1)\nprint(f(0))").ok() ?? fail("not loaded")
    match deep.run() {
        Ok(_) -> print("finished")
        Err(e) -> print("stopped: ${e.text}")
    }
}
```

```text
Ok(47.76)
Ok(Hello, &lt;Ada&gt;! Hello, &lt;Ada&gt;!)
bad.dovy:1: error: the package `os` is not available to this script: processes and the environment are never available to scripts
bad.dovy:2: error: unknown name `totl`: did you mean `total`?
stopped: the script's calls nested deeper than its limit (100)
```

| Call | What it does |
|---|---|
| `ScriptHost(api, apis, allow, limits, root, engine)` | The engine with what scripts may use: the host's API (one `ScriptApi`, or several in `apis`), the packages and files in `allow`, the limits of each call, the folder file grants are relative to, and which interpreter runs them (`Engine.Auto` by default) |
| `host.load(path)`, `host.compile(name, source)` | Parses and checks a script: `Ok(Script)`, or `Err(ScriptError)` listing every problem by file and line. Checked scripts are kept by source, so loading the same source again costs nothing |
| `host.check(source)` | The problems alone, for an editor inside the application |
| `host.complete(source, offset)` | What may be written at that byte of a script, for the same editor: the functions of your API after `crm.`, an enum's cases, the names in reach elsewhere. It works on a script that does not parse yet |
| `host.eval(expression, vars)` | One expression with named inputs: formulas, filters, computed fields |
| `script.call(name, args)`, `script.run()` | Calls a function of the script, or runs its top-level statements: `Ok(ScriptValue)` or `Err(ScriptFailure)` |
| `host.watch(dir)`, `folder.refresh()` | Every `.dovy` file of a folder, reloaded when it changes; a new version that does not check leaves the old one in use |

### The host's API

A script imports the host's API by its name and calls it as a package. The host declares it with `ScriptApi`: functions with their parameter and result types written as in Dovy, and the record and enum types they use. The function behind each one gets a `HostCall` (`call.string(0)`, `call.int(1)`, `call.args`, and `call.run`, the state of the current call) and returns `Ok(ScriptValue)`, or `Err(text)`, which stops the script with that message:

```kotlin dovy
let api = ScriptApi("crm", version = 2)
    .record("Deal", ["id", "owner", "amount", "stage"])
    .enumType("Stage", ["Lead", "Negotiation", "Won"])
    .function("deal", ["id: String"], result = "Deal?", call = findDeal)
    .function("tag", ["id: String", "label: String"], call = tagDeal)
```

```kotlin dovy
// rules/big-deals.dovy, written by a user of the CRM
// script: crm 2
import crm

fun onDealChanged(deal: Deal) {
    if deal.amount > 50_000 and deal.stage == Stage.Negotiation {
        crm.tag(deal.id, "big")
    }
}
```

A trait marked `@ScriptApi` writes all of that for you: the compiler gives it a function `<name>ScriptApi(impl)` that builds the `ScriptApi` from the trait's methods, with the value and enum types they name (and the types of those types' fields) as records and enums, and each host function calling the implementation you pass. `name` defaults to the trait's name with a lower first letter, `version` to 1. The implementation is a `shared class` (or a value), since the host calls it from any script's fiber:

```kotlin dovy
pub enum Stage { Lead, Won }

pub value Deal(pub id: String, pub amount: Int, pub stage: Stage)

@ScriptApi(name = "crm", version = 2)
pub trait Crm {
    fun deal(id: String): Deal?
    fun close(id: String): Result<Int, String>
}

shared class CrmForScripts() : Crm {
    fun deal(id: String): Deal? = if id == "d1" then Deal("d1", 900, Stage.Won) else null
    fun close(id: String): Result<Int, String> = if id == "d1" then Ok(900) else Err("no deal $id")
}

let host = ScriptHost(api = crmScriptApi(CrmForScripts()))
```

An `Err` of a method reaches the script as an `Err` holding its text. Enums whose cases carry fields cross too (`enumType("Shape", ["Dot", "Circle(r: f64)"])` when written by hand); a method with type parameters or a receiver is not offered to scripts.

The checker refuses a call to a function the API does not have (with the nearest name as a hint), a wrong number of arguments, and a script written for another version of the API (`// script: crm 1`). Arguments and results are checked against the declared types when they cross. `api.declarations()` gives the API as Dovy declarations, to publish for script writers, and `api.writeDovyi("rules", Allow(packages = ["text"]))` writes them to `rules/crm-v2.dovyi` with a `script.toml` that names the file and the allowed packages. Script writers then check their folder without the application: `dovy check rules` checks every script in it against the API, with the compiler's own messages, and an editor with the Dovy extension shows them as they type, completes the API's functions and shows their `///` documentation.

To run or test a script without the application, put a `stubs.dovy` in the folder with a class that answers for the host:

```kotlin dovy
// rules/stubs.dovy
shared class Stubs(): crm {
    fun deal(id: String): Deal? = if id == "none" { null } else { Deal(id, "ana", 90_000, Stage.Negotiation) }
    fun tag(id: String, label: String) { print("tagged $id $label") }
}
```

Then `dovy run big-deals.dovy` runs a script, and `dovy test` runs the `test` blocks of every script in the folder.

### Objects of the host that scripts hold

A method may give or take another `@ScriptApi` trait. The script then holds the object itself, not a copy: it calls its functions, and the object stays in the host.

```kotlin dovy
@ScriptApi
pub trait Folder {
    fun name(): String
    fun files(): List<String>
    fun child(name: String): any Folder?
}

@ScriptApi(name = "drive")
pub trait Drive {
    fun root(): any Folder
}
```

```kotlin dovy
// a script
import drive

fun report(): String {
    let docs = drive.root().child("docs") ?? return "no such folder"
    return "${docs.name()}: ${docs.files().count} files"
}
```

- In a script the type is written `Folder`, so its functions can take one: `fun sizes(f: Folder): Int`.
- A script cannot make a `Folder`, and one kept after the call that gave it no longer works.
- To give one to a script's function, use the `folderHandle` the compiler writes, with the run the script is called with: `script.call("sizes", [folderHandle(run, folder)], run)`.
- In `stubs.dovy`, a class implements `Folder` and is given as `Folder(MyFolder())`.

### Keeping scripts written for an earlier version

When the API changes in a way old scripts would not survive, give it a new version and keep the old one beside it. The old version is an API of its own, whose functions you write over what the application has today:

```kotlin dovy
let v1 = ScriptApi("crm", version = 1)
    .function("amount", ["id: String"], result = "Int") { call -> Ok(ScriptValue.int(cents(call.string(0)?) / 100)) }
let v2 = ScriptApi("crm", version = 2)
    .record("Money", ["cents: Int", "currency: String"])
    .function("amount", ["id: String"], result = "Money") { call -> Ok(money(call.string(0)?)) }

let host = ScriptHost(api = v2.serving(v1))
```

A script that starts with `// script: crm 1` is checked against version 1 and calls its functions; a script that names version 2, or no version, gets version 2. `host.check` and `host.complete` follow the same line, so an editor inside the application shows each script the API it was written for. A script that names a version the host does not serve is refused when it is loaded, with the versions the host does serve.

### Typed calls and scripts as plugins

`script.function<F>(name)` takes a function with the signature the host expects, checked when it is taken, and calls it with the host's own values: `call1(deal)` gives the type the call is expected to give, so no `ScriptValue` is built by hand.

```kotlin dovy
let big = rules.function<(Deal) -> Bool>("isBig")?     // Err(ScriptError) if the script declares otherwise
let answer: Result<Bool, ScriptFailure> = big.call1(deal)
```

A trait marked `@PluginInterface` can be implemented by a script: `host.loadAs<any Exporter>("exporters/markdown.dovy")` gives an `Exporter` whose methods call the script's functions of the same names, after checking that the script has each with the right signature. A method with a body in the trait is a default the script need not write. A failure of the script inside a method fails that method.

### The sandbox and the limits

| A script may use | Granted by |
|---|---|
| The host's API | `api =`, `apis =` |
| `math`, `text`, `json`, `time` | `Allow(packages = [...])` |
| The clock and random numbers | Yes by default; `Allow(clock = false)` makes every run the same |
| Files | `Allow(packages = ["fs"], files = [FileGrant("data", write = true)])`: paths relative to the host's `root`, never absolute, never through `..` out of a grant or through a symbolic link |
| The network, as a client | `Allow(connect = ["api.example.com"])` with `ScriptHost(fetcher = ...)`: the script imports `http` |
| Processes, the environment, listening on the network, other languages | Never |

A script reaches the network only through the host. `Allow(connect)` names the hosts (`"api.example.com"` for ports 80 and 443, `"data.example.com:8443"` for another), and the host hands `ScriptHost` a `Fetcher`, the function that makes each request with whatever client it likes: its HTTP client, a proxy, a cache, recorded answers in a test. A script then calls `http.get(url)`, `http.post(url, body, contentType)` or `http.send(method, url, headers, body)` and gets `Result<Response, String>`; a host no grant names stops the script:

```kotlin dovy
import script.{ScriptHost, Allow, Fetcher, FetchRequest, FetchResponse}
import http as web

fun fetch(r: FetchRequest): Result<FetchResponse, String> {
    let answer = web.get(r.url).ok() ?? return Err("cannot reach ${r.url}")
    return Ok(FetchResponse(answer.status, body = answer.body.decodeUtf8() ?? ""))
}

let host = ScriptHost(allow = Allow(connect = ["api.example.com"]), fetcher = Fetcher { r -> fetch(r) })
```

Each call has `Limits(time = 1s, memory = 64 * 1024 * 1024, depth = 200, output = 8 * 1024 * 1024)` by default (memory and output in bytes). Time is counted in the interpreter's steps and checked against a deadline, so a loop that calls nothing is stopped too; memory is charged for every string, list and map the script makes; depth bounds recursion with the interpreter's own stack. A limit, a `fail`, or a bug in the script (an index out of range, an overflow) ends the call with a `ScriptFailure` that gives its kind and the script's stack trace by line, and the program goes on.

### The language of scripts

Scripts are Dovy. The compact interpreter takes `let`, `var`, `const`, functions with default and named arguments, lambdas, `value` records and `enum`s, `if`, `match`, loops, strings with interpolation, lists, maps, ranges, `T?`, `Result` and `?`, durations and `sleep`. Lists and maps are values, as in compiled Dovy. `async`, `await` and `parMap` work, but a script runs the tasks one after the other: same results, not the speed. Classes, traits, tuples and generics need the full interpreter.

### The whole language: `Engine.Full`

The full interpreter checks a script with the compiler's own front end, so a script may use the whole language (classes, traits, `any`, tuples, generic functions, enums with fields) and its mistakes get the messages of `dovy check`. The checked program is lowered to the compiler's MIR and run by its reference interpreter, in a worker process the host starts once, `dovy script-worker`: no machine code is made while the program runs, and a script that crashes takes only the worker with it. The host finds `dovy` in `DOVY_SCRIPT_WORKER`, `ScriptHost(dovy = ...)` or the `PATH`.

`Engine.Auto`, the default, keeps the compact interpreter for every script it accepts and gives the full one the scripts that use more, when every field and parameter of the host's API has a type (`"amount: Int"`, not `"amount"`), since the compiler checks the script against them. `Engine.Full` sends every script there; `Engine.Compact` none.

```kotlin dovy
import script.{ScriptHost, ScriptApi, ScriptValue, Engine}

fun main() {
    let api = ScriptApi("shop", version = 1)
        .record("Order", ["customer: String", "total: Int"])
        .function("ordersOf", ["customer: String"], result = "Int") { call -> Ok(ScriptValue.int(7)) }
    let host = ScriptHost(api = api, engine = Engine.Full)
    let rules = host.compile("discount.dovy", """
        import shop

        trait Rule {
            fun percent(o: Order): Int
        }

        class Loyal(min: Int) : Rule {
            pub fun percent(o: Order): Int = if shop.ordersOf(o.customer) >= min then 10 else 0
        }

        class Big() : Rule {
            pub fun percent(o: Order): Int = if o.total >= 100 then 5 else 0
        }

        fun discount(o: Order): Int {
            let rules: List<any Rule> = [Loyal(5), Big()]
            return min(rules.map { it.percent(o) }.sum(), 20)
        }
        """).ok() ?? fail("not loaded")
    let order = ScriptValue.record("Order", ["customer": ScriptValue.text("ada"), "total": ScriptValue.int(120)])
    print("${rules.engine}: ${rules.call("discount", [order])}")
    match host.compile("typo.dovy", "fun f(): Int = \"one\"") {
        Ok(_) -> print("loaded")
        Err(e) -> print(e.message)
    }
}
```

```text
Full: Ok(15)
typo.dovy:1: error: expected `Int`, found `String`
```

The full interpreter's sandbox refuses `import os`, `fs`, `net`, `http` and other packages that reach the machine, code of other languages and `unsafe`, whatever `Allow` lists; the other packages of the standard library are refused unless `Allow(packages = [...])` names them. It has every limit of the compact interpreter: `time`, `memory`, `tasks`, `depth` and `output`. Values cross as JSON: numbers, strings, `Bool`, lists, maps with `String` keys, `T?`, records, enum cases with or without fields, tuples and `Result` (a script's `Err` as its text). A function whose parameters or result cannot cross is not callable by the host (`script.has(name)` is false). The worker also confines itself through the operating system once it starts: on Linux a seccomp filter and a Landlock ruleset stop it starting programs, opening sockets and writing outside its own folder, and on macOS a sandbox profile does the same.

The compiler checks a script in the worker process, and the script then runs in your program's own process. Against CPython 3.13, loops take a fifth of its time or less, recursive calls and lists about half, and maps the same time. A call into a script that returns at once takes under a microsecond.

### What runs where

- A call that starts tasks, or uses a package that needs the machine, moves to the worker by itself, where it is 4 to 25 times slower than CPython on loops. The host is not asked anything twice.
- `script.runsInProcess("discount")` tells which way a call goes.
- `ScriptHost(inProcess = false)` is for scripts of people you do not trust: every script runs in the worker, small ones included, and none in the program's process. Scripts with inputs, built scripts and WebAssembly components run only in the program, so such a host refuses them.
- `Int`, `Bool`, `f64` and `String` cross as they are. Lists, maps, records, enums, `Result` and `T?` cross in their parts when a script calls the host: 1,000 rows of five columns take about 6 ms. What the host gives a script's function, other than the four simple types, crosses as JSON.
- A host function that takes a list of `Any`, as `db.query` does, takes `[id, name, null]`.

The first load of a script that needs the whole language takes 50 to 150 ms, because the compiler checks it. `ScriptHost(diskCache = dir)` keeps each checked program in `dir`, keyed by the script, the host's API, its grants and the build of `dovy`, so a later run loads the same script in under a millisecond, with no worker while no call needs one. A script with errors is never kept, and a changed script or API is a new entry. `diskCacheLimit` is what the folder may take (64 MB by default); past it, the scripts kept longest ago are removed. The worker may write in that folder and its own, nowhere else.

### Scripts built ahead

A program can take its scripts already checked, so that no `dovy` is needed where it runs:

```text
$ dovy build --script rules/big-deals.dovy     # writes rules/big-deals.built
```

The script is checked against the API file its folder's `script.toml` names, or the one given with `--api`. The program loads the file as it loads source, `host.load("rules/big-deals.built")`, in under a millisecond, with its own grants and limits. `host.build(name, source)` gives the same text from inside a program, and `ScriptHost(sources = false)` refuses everything else.

- When the host's API changes, the script is built again: a file built for another API is refused, and the message says so.
- A `.built` file holds no source, and it cannot start tasks.
- The same script gives the same file each time, so a changed file means a changed script.

A script whose calls compute for long can be built as a WebAssembly component instead, which runs 2 to 4 times as fast and can start tasks:

```text
$ dovy build --script rules/big-deals.dovy --target wasm32-wasi     # writes rules/big-deals.wasm
```

```kotlin
import script.{ScriptHost}
import wasm

let host = ScriptHost(api = crmScriptApi(app), wasm = wasm.scripts())
let rules = host.load("rules/big-deals.wasm")?
```

The API, the grants and the limits are the same as for the source.

<details><summary>Read more</summary>

- The package `wasm` holds the engine, about 30 MB in your program: `dovy add wasm`.
- Starting a call takes about 0.25 ms, and a microsecond for a script that is not a component. Choose a component when a call computes for a millisecond or more.
- Loading compiles the component, in about 0.3 s. `wasm.scripts(cache = "folder")` keeps the machine code there, and the next start takes 5 ms. The code runs as it is, so nobody else may be able to write to that folder.
- Each call has a memory of its own, and reaches nothing but your API.
- `Limits.depth` is counted as stack, 2 KB for each level. `Limits.tasks` is not counted; the memory of the tasks is.

</details>

## Websites: `dovy serve`

How this compares with PHP on the same shared hosting, for security and measured speed: [Dovy instead of PHP](https://dovy.cc/dovy-vs-php.html).

```text
$ dovy serve site                 # http://127.0.0.1:8080
$ dovy serve site --check         # checks every page, for a deployment script
```

A request for `/guestbook` runs `site/guestbook.dovy` (or the template `guestbook.dhtml`, below); `/blog/` runs `site/blog/index.dovy`; other files are served as they are, with caching headers. A page is a script with the `page` API, and what it prints is the response:

```kotlin dovy
import page

let name = page.query("name") ?? "visitor"
print("<h1>Hello, ${page.escape(name)}!</h1>")
```

| `page.` | |
|---|---|
| `method()`, `path()`, `url()`, `host()`, `isHttps()`, `remoteAddress()` | The request |
| `query(name)`, `form(name)`, `param(name)`, `queryAll(name)`, `formAll(name)`, `params()`, `body()`, `header(name)`, `cookie(name)` | What it sent (`queryAll` and `formAll` give every value of a repeated name, such as `tags[]`) |
| `write(text)`, `status(code)`, `setHeader(name, value)`, `setCookie(name, value, maxAge)`, `setScriptCookie(name, value, maxAge)`, `deleteCookie(name)`, `redirect(url)` | The response. `setCookie` makes the cookie `HttpOnly` and `SameSite=Lax` (and `Secure` over HTTPS), so the page's JavaScript cannot read it; `setScriptCookie` is the one way to leave out `HttpOnly`, for a value JavaScript must read, such as a theme, and never for a session or a token |
| `escape(text)` | Text made safe inside HTML |
| `log(text)` | A line in the site's error log, as PHP's `error_log` |
| `session(name)`, `setSession(name, value)`, `removeSession(name)`, `endSession()`, `renewSession()`, `flash(name, message)`, `takeFlash(name)` | The visitor's session, kept on the server; values keep their type; `renewSession` gives it a new id when a visitor signs in |
| `csrfToken()`, `csrfField()`, `checkCsrf()` | A form's protection against requests forged by other sites |
| `hashPassword(password)`, `verifyPassword(password, hash)`, `passwordNeedsRehash(hash)` | Salted PBKDF2-SHA256 hashes to store; `verifyPassword` also checks PHP's bcrypt hashes (`$2y$...`) |
| `uploads()`, `upload(field)`, `saveUpload(field, path)`, `safeFileName(name)` | Files sent with a form, saved only into folders the site may write |
| `mail(to, subject, text)` | A mail through the SMTP server of `[mail]` in site.toml |

A page can share code with others: `import "lib/menu.dovy"` (relative to the page, `/` for the site's root) brings in that file's functions, constants and types. `text` has what pages format with (`text.format("%s owes %.2f", who, amount)`, `text.formatNumber(1234.5, 2)`, patterns with `text.search`, `text.replacePattern` and `text.splitPattern`, `text.stripTags`, `text.slug`, hashes and base64), and `time` reads and writes dates in a time zone (`time.format(ms, "dd/MM/yyyy HH:mm", "Europe/Paris")`, `time.parse(text, pattern)`).

### Template pages: `.dhtml`

A page that is mostly HTML can be written as HTML, with marks where Dovy fills in values: `guestbook.dhtml` answers `/guestbook` (and `/guestbook.php`) as `guestbook.dovy` would.

```html
{% import fs %}
{%
let title = "Guestbook"
let book = (fs.readText("data/book.txt").ok() ?? "").lines()
%}
{% include "_header.dhtml" %}
<h1>{{ title }}</h1>
{% if book.isEmpty %}
<p>Nobody has signed yet.</p>
{% else %}
<ul>
{% for line in book %}
  <li>{{ line }}</li>
{% end %}
</ul>
{% end %}
{% include "_footer.dhtml" %}
```

| Mark | |
|---|---|
| `{{ value }}` | The value as text, escaped for HTML; `null` writes nothing |
| `{{{ value }}}` | The value as it is, for HTML the page trusts |
| `{% if c %}`, `{% else if d %}`, `{% else %}`, `{% for x in xs %}`, `{% while c %}`, `{% end %}` | Parts shown under a condition or repeated |
| `{% include "_part.dhtml" %}` | Another template in place, seeing this page's variables; a path from the page's folder, or from the site's with `/` |
| `{% import x %}`, `{% any code %}` | Imports, and any Dovy code (`let`, `var`, functions, calls), over one line or several |
| `{# note #}` | A comment, left out of the page |

Escaping is the default, so a value a visitor typed never becomes HTML unless the page says `{{{ }}}`. A line that holds only `{% %}` or `{# #}` marks leaves no blank line in the page. `import page` is implied. A template whose name starts with `_` is a part that pages include, never a page itself, and like every page's source it is never sent as a file. The server turns a template into a page script once and keeps it, in memory and in the site's `.cache/` folder (for CGI, where each request is a new process), until the template or a part it includes changes; an error names the template's file and line, a part's included.

### The site's database

With `[database]` in `site.toml`, pages query the site's MySQL or MariaDB database, the one shared hosting gives next to PHP:

```toml
[database]
url = "mysql://shop@localhost:3306/shop"
password_env = "SHOP_DB_PASSWORD"   # or password = "..."
```

```text
import db
import page

let id = (page.query("id") ?? "").toInt() ?? 0
let post = db.queryOne("select title, body from posts where id = ?", [id])
if post == null {
    page.status(404)
    return
}
print("<h1>${page.escape(post["title"])}</h1>")
for c in db.query("select author, text from comments where post = ? order by id", [id]) {
    print("<p><b>${page.escape(c["author"])}</b>: ${page.escape(c["text"])}</p>")
}
```

`db.query` gives the rows as maps, `db.queryOne` the first or null, `db.queryValue` one value, `db.execute` the number of rows changed and `db.tryExecute` a `Result` for a statement the database may refuse (a duplicate key); `db.lastInsertId()`, `db.begin()`, `db.commit()` and `db.rollback()` complete it. Values go only as parameters, so what a visitor types never becomes SQL. Each request opens one connection on its first query and closes it at its end.

### Moving from PHP

`dovy-serve --from-php site` writes a Dovy template next to each PHP page, keeping its HTML as it was, and lists what it could not translate; `x.php` addresses then run `x.dhtml`, and PHP sources are never sent. [Moving from PHP](27-moving-from-php.md) is the guide.

### What a site may do

Pages may import `page`, `db`, `math`, `text`, `json`, `time` and `fs`. `fs` reaches only the site's folder and writes only under `data/`. `data/`, `private/`, `logs/`, `site.toml`, `cgi-bin/`, every name starting with `.`, the `.dovy` sources themselves and the files other servers run (`.php`, `.inc`, `.env`...) are never served. A page that takes longer than its time limit answers `504`, one that fails answers `500`, and neither affects other pages or sites. The limits are set in the site's `site.toml`, under the server's own:

```toml
[site]
debug = true       # errors on the page, while developing

[limits]
time = "2s"
memory = "64mb"
concurrency = 16   # pages running at once; past it, 503
body = "8mb"       # largest request; past it, 413
```

### Logs

Each request is written to the site's access logs and each failure, and each line a page writes with `page.log`, to its error logs. Access logs use Apache's `combined` (the default) or `common` format, or JSON lines, so a hosting dashboard that shows a customer's Apache logs shows these too; error logs are text or JSON. The host chooses files for every site, and a site may add its own:

```text
$ dovy serve --sites /srv/sites --access-log "/var/log/dovy/{site}/access.log" --error-log "json:/var/log/dovy/{site}/error.json"
```

```toml
# site.toml
[log]
access = ["logs/access.log", "logs/access.json"]   # several files
format = "combined"
error = "logs/error.log"
level = "info"          # "error" leaves out page.log lines
max_size = "10mb"       # then logs/access.log.1, .2 ... up to keep
keep = 5
```

A site's own log files are inside its folder (`logs/` is never served); without an error log, errors go to standard error, which under CGI and FastCGI is the web server's error log.

### A playground

A site can let its visitors run Dovy: `dovy.cc` does it at [dovy.cc/playground.html](https://dovy.cc/playground.html), and the examples of these pages that run as scripts have a Run button that sends them there.

```toml
# site.toml
[playground]
path = "play/run"          # POST the source here, get JSON back
time = "300ms"             # defaults: 200ms, 8mb, 64kb; at most 1s, 32mb, 1mb
memory = "8mb"
output = "64kb"
runs_per_minute = 30       # for one visitor address (default 20)
site_runs_per_minute = 600 # for the whole site (default 300)
```

The code runs with nothing granted: no `page` API, no files, network or environment, no tasks, only packages that compute (`math`, `text`, `json`, `time`, `collections`, `sync`, `validation`, `encoding`, `csv`, `toml`, `yaml`, `xml`, `uuid`), and nothing is kept between runs. A program with classes, traits, generics or members of values runs in the full engine, under the same limits: put `dovy-script-worker` (the engine alone, a quarter of the size of `dovy`) or the `dovy` command beside `dovy-serve` (on CGI hosting, in `cgi-bin/`, where the `.htaccess` of `--init-cgi` keeps it from being served). `dovy-serve --play file.dovy` runs one file as the playground would. The answer is JSON with `ok`, `output`, `error` and `ms`; past the limits of a minute it is `429`.

### Hosting it

| How | Command |
|---|---|
| Alone, or behind nginx, Apache or Caddy as a reverse proxy | `dovy serve site --listen 127.0.0.1:8080` |
| FastCGI, as PHP-FPM | `dovy serve site --fastcgi 127.0.0.1:9000` |
| CGI, on hosting that runs CGI scripts | `dovy-serve` in the site's `cgi-bin/`, with the `.htaccess` files `dovy serve --init-cgi site` writes (the [tutorial](../tutorials/16-scripting-and-web-pages.md#putting-a-site-online) shows them; `--keep-php` while PHP pages remain) |
| Many sites, by host name | `dovy serve --sites /srv/sites --listen ...` |

`dovy serve` runs `dovy-serve`, one static program (about 15 MB, no dependency) from the release archives, so the server needs neither the compiler nor anything installed besides that file. With nginx in front, a FastCGI configuration is:

```text
location / {
    include fastcgi_params;
    fastcgi_param REQUEST_URI $request_uri;
    fastcgi_pass 127.0.0.1:9000;
}
```

The server's options `--time`, `--memory`, `--output`, `--max-body`, `--concurrency` and `--connections` cap the limits of every site it serves, and each site can only lower them.

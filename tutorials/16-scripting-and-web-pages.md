# Scripting and web pages

**Level 16 · Advanced.** Running Dovy scripts inside your own program, with the sandbox and limits you choose, and serving a folder of `.dovy` pages as PHP hosting serves `.php` files.

A compiled program cannot know every rule its users will want: a shop's discounts, a CRM's automations, a report's formulas. With the `script` package of the standard library, any Dovy program can load Dovy source while it runs, check it, and run it in a sandbox, so its users change those rules without a new build. The same engine runs web pages: `dovy serve` serves a folder where `.dovy` pages sit next to HTML, CSS and images. [Chapter 31](../spec/31-scripting.md) of the specification has every detail.

## A rule written by a user

The shop's owner writes the discount rule as a script. It is plain Dovy: a constant, a function, an `if`. It imports `shop`, the API the program gives its scripts, and names the version of that API it was written for on its first lines:

```kotlin dovy
// file: rules/scripts/discount.dovy
// script: shop 1
import shop

const LOYAL: Int = 5

// The discount, in percent, for an order: written by the shop's owner.
fun discount(order: Order): Int {
    var percent = 0
    if order.total >= 100 {
        percent += 5
    }
    if shop.ordersOf(order.customer) >= LOYAL {
        percent += 10
    }
    return min(percent, 20)
}
```

## The program that runs it

The program describes what scripts may see with a `ScriptApi`: a record type `Order` and one function, `ordersOf`, whose parameter and result types are written as in Dovy. The function behind it is an ordinary Dovy function that gets the script's arguments. A `ScriptHost` puts the API together with what else scripts may use (`Allow`) and the limits of every call (`Limits`):

```kotlin dovy
// file: rules/src/main.dovy
import dovy.script.{ScriptHost, ScriptApi, ScriptValue, Allow, Limits, HostCall}

// What the shop lets its scripts see and call.
fun ordersOf(call: HostCall): Result<ScriptValue, String> {
    let customer = call.string(0)?
    let n = if customer == "ada" { 7 } else { 1 }
    return Ok(ScriptValue.int(n))
}

fun order(customer: String, total: Int): ScriptValue =
    ScriptValue.record("Order", ["customer": ScriptValue.text(customer), "total": ScriptValue.int(total)])

fun main(): Result<Unit> {
    let api = ScriptApi("shop", version = 1)
        .record("Order", ["customer", "total"])
        .function("ordersOf", ["customer: String"], result = "Int", call = ordersOf)
    let host = ScriptHost(api = api, allow = Allow(packages = ["math"]), limits = Limits(time = 100ms))

    let rules = host.load("scripts/discount.dovy")?
    for (who, total) in [("ada", 120), ("bob", 120), ("bob", 30)] {
        let percent = rules.call("discount", [order(who, total)])?
        print("$who, $total euros: $percent% off")
    }

    // A formula typed by a user, with named inputs.
    print(host.eval("price * qty - 5", ["price": ScriptValue.int(12), "qty": ScriptValue.int(3)])?)

    // A mistake is found when the script is loaded, before anything runs.
    match host.compile("typo.dovy", "import shop\nprint(shop.orderOf(\"ada\"))") {
        Ok(_) -> print("loaded")
        Err(e) -> print(e.message)
    }

    // A runaway script stops at its limit; the program goes on.
    let loop = host.compile("loop.dovy", "var n = 0\nwhile true {\n    n += 1\n}")?
    match loop.run() {
        Ok(_) -> print("finished")
        Err(e) -> print("stopped: ${e.text}")
    }
    return Ok(())
}
```

```text
rules$ dovy run
ada, 120 euros: 15% off
bob, 120 euros: 5% off
bob, 30 euros: 0% off
31
typo.dovy:2: error: `shop` has no function `orderOf`: did you mean `ordersOf`?
stopped: the script ran past its time limit (100ms)
```

Four things to notice:

- **Checked before it runs.** `host.load` and `host.compile` parse the script and check every name, every call's number of arguments, every import and every call into the API. A mistake is an `Err(ScriptError)` with each problem by file and line, and nothing of the script runs.
- **Nothing by default.** A script reaches only the API and the packages listed in `Allow` (`math`, `text`, `json`, `time`, and `fs` for the folders granted with `Allow(files = [...])`). `import dovy.os` or `import dovy.net` is refused when the script is loaded.
- **Bounded.** Each call has a time, memory, call depth and output limit. Reaching one returns `Err(ScriptFailure)` with its kind (`Limit(Time)` here) and the script's stack trace; the program is never stopped by a script.
- **Values cross the boundary.** Arguments and results are `ScriptValue`s: numbers, strings, lists, maps, records and enum cases. Their types are checked against the API's and the script's declarations at each crossing.

When the API grows, write it as a trait instead and mark it `@ScriptApi`: the compiler writes the `ScriptApi` for you, with the records and enums the methods name, and every call goes to the implementation you hand it.

```kotlin dovy
@ScriptApi(name = "shop", version = 1)
pub trait Shop {
    fun ordersOf(customer: String): Int
}

shared class ShopForScripts(db: Orders) : Shop {
    fun ordersOf(customer: String): Int = db.count(customer)
}

let host = ScriptHost(api = shopScriptApi(ShopForScripts(db)))
```

A rule that needs the network gets it from the host, never directly: list the hosts in `Allow(connect = ["rates.example.com"])` and give `ScriptHost(fetcher = ...)` the function that makes the requests, and the rule may `import dovy.http` and call `http.get(url)`. A URL on any other host stops the rule.

## Rules that change while the program runs

`host.watch(dir)` loads every `.dovy` file of a folder. `refresh()` loads the files that changed since, and keeps the previous version of a file whose new version does not check, so a typo saved by mistake never takes a rule away:

```kotlin dovy
let rules = host.watch("rules").ok() ?? fail("no rules")
// ... later, on a timer or a file notification:
let change = rules.refresh()
print("${change.loaded.count} loaded, ${change.rejected.count} rejected")
for s in rules.all() {
    if s.has("onOrder") {
        _ = s.call("onOrder", [order("ada", 120)])
    }
}
```

## Rules that use the whole language

The interpreter that ran the rule above lives in your program and takes the part of Dovy rules and formulas need. When the shop's owner wants more, classes, traits, tuples or generic functions, the host gives the script to the full interpreter: the compiler's own front end checks it, with the messages of `dovy check`, and the compiler's MIR interpreter runs it, in a worker process the host starts (`dovy script-worker`). Nothing in the rule or the calls changes. Give every field and parameter of the API its type, so the compiler can check the script against them, and the default `Engine.Auto` picks the full interpreter for the scripts that need it:

```kotlin dovy
let api = ScriptApi("shop", version = 1)
    .record("Order", ["customer: String", "total: Int"])
    .function("ordersOf", ["customer: String"], result = "Int", call = ordersOf)
let host = ScriptHost(api = api, allow = Allow(packages = ["math"]))
let rules = host.load("scripts/tiers.dovy")?    // a rule written with a trait and classes
print(rules.engine)                             // Full; a rule stage 1 accepts stays Compact
```

The host finds `dovy` through `DOVY_SCRIPT_WORKER`, `ScriptHost(dovy = ...)` or the `PATH`, so ship it with the program when its scripts need the full interpreter. `Engine.Full` sends every script there and `Engine.Compact` none. [The guide](../docs/26-scripting-and-hosting.md) lists what crosses between the two and the speed of each.

## Web pages

`dovy serve` serves a folder as a website. A `.dovy` file is a page: a script with the `page` API, run for each request, whose `print` output is the response. Everything else is served as a file:

```text
site/
  index.dovy        /
  hello.dovy        /hello
  css/site.css      /css/site.css
  data/             what pages may write; never served
  site.toml         the site's settings; never served
```

```kotlin dovy
// site/hello.dovy
import page

let name = page.query("name") ?? "visitor"
var visits = page.session("visits") ?? 0
visits += 1
page.setSession("visits", visits)

print("""
    <!doctype html>
    <html>
    <head><title>Hello</title><link rel="stylesheet" href="/css/site.css"></head>
    <body>
      <h1>Hello, ${page.escape(name)}!</h1>
      <p>You have seen this page $visits times.</p>
    </body>
    </html>
    """)
```

```text
$ dovy serve site
serving site on http://127.0.0.1:8080
```

Open `http://127.0.0.1:8080/hello?name=Ada`: the page says hello to Ada and counts your visits in a session. Edit the file and reload: the page is checked again on the next request, with no restart. `page.escape` makes text safe inside HTML; `page.form`, `page.param`, `page.cookie`, `page.setCookie`, `page.redirect` and `page.status` cover forms, cookies and redirects (`setCookie` cookies are `HttpOnly`, out of the page's JavaScript's reach; `page.setScriptCookie` is the explicit exception, for a value JavaScript must read); sessions keep numbers, lists and maps as they are. Pages also have CSRF tokens (`page.csrfField()`, `page.checkCsrf()`), password hashes (`page.hashPassword`, `page.verifyPassword`), file uploads (`page.saveUpload`), mail (`page.mail`), files of the site shared between pages (`import "lib/menu.dovy"`) and, with `[database]` in `site.toml`, the site's MySQL database (`import db`, then `db.query("select * from posts where id = ?", [id])`); [31.11](../spec/31-scripting.md#3111-shared-hosting-dovy-serve) lists them all.

### Pages written as HTML

A page that is mostly HTML reads better as a template: a `.dhtml` file is HTML with marks where Dovy writes values, and runs like a `.dovy` page (`/hello` finds `hello.dhtml` too). The same page:

```html
{# site/hello.dhtml #}
{%
let name = page.query("name") ?? "visitor"
let visits = (page.session("visits") ?? 0) + 1
page.setSession("visits", visits)
let title = "Hello"
%}
{% include "_header.dhtml" %}
  <h1>Hello, {{ name }}!</h1>
  <p>You have seen this page {{ visits }} times.</p>
{% if visits > 3 %}
  <p>Welcome back.</p>
{% end %}
{% include "_footer.dhtml" %}
```

`{{ value }}` writes a value escaped for HTML, so a visitor's `<script>` shows as text and there is no `escape` to forget; `{{{ value }}}` writes HTML the page trusts as it is. `{% if %}`, `{% else %}`, `{% for x in xs %}` and `{% end %}` wrap the parts a page hides or repeats, and other `{% %}` hold any Dovy code. `{% include "_header.dhtml" %}` puts another template in place, which sees the page's variables (here `title`); a file whose name starts with `_` is such a part, never a page. A line holding only tags leaves no blank line in the page, and an error names the template's own line. The server keeps each template's script, in memory and in `.cache/` for CGI, until the file or a part it includes changes.

Each request runs in the site's sandbox: a page may write files only under `data/`, may not run programs or open connections, and stops at the site's limits (2 seconds, 64 MB by default, set lower in `site.toml`). A page that fails answers `500` and the rest of the site goes on; with `debug = true` in `site.toml` the error and the line show on the page while you develop.

## Putting a site online

`dovy serve` runs `dovy-serve`, one static program of about 15 MB with no dependency, which ships in the release archives (`dovy-serve-linux-x64.tar.gz`). It runs a site in three ways:

- **Behind a reverse proxy**: `dovy serve site --listen 127.0.0.1:8080`, with nginx, Apache or Caddy in front for HTTPS.
- **As a FastCGI server**, as PHP-FPM runs: `dovy serve site --fastcgi 127.0.0.1:9000`, then `fastcgi_pass 127.0.0.1:9000;` in nginx or `ProxyPass "/" "fcgi://127.0.0.1:9000/"` in Apache.
- **As a CGI program**, on hosting that runs CGI scripts but no server of yours: put `dovy-serve` in the site's `cgi-bin/` and send the pages to it from `.htaccess`, while Apache serves the other files itself. This is how the demo at [dovy.cc/demo](https://dovy.cc/demo/) runs, on OVHcloud's shared hosting.

Apache then answers every request for a file that exists, so the `.htaccess` must also refuse everything that is not for visitors: the `.dhtml` and `.dovy` sources go to `dovy-serve` (which runs them and never sends them), and hidden files (`.env`, `.git`, the template cache, the sessions), `data/`, `private/`, `logs/`, settings, databases, logs and backups are refused. `dovy serve --init-cgi site` writes these rules, and `cgi-bin/.htaccess` beside them; `dovy serve site --check` warns when a site with a `cgi-bin/` has no `.htaccess`, or one that is not this deny-list. The rules it writes:

```text
# dovy-serve: deny-list v1 (written by `dovy serve --init-cgi`; `dovy serve --check` looks for this line)
# Dovy pages on shared hosting: Apache serves the files, cgi-bin/dovy-serve runs the pages.
Options -MultiViews -Indexes
RewriteEngine On
# Never served: hidden files and folders (.env, .git, .cache, .sessions),
# except .well-known.
RewriteRule (^|/)\.(?!well-known(/|$)) - [F]
# The site's data, private files and logs.
RewriteRule ^(data|private|logs)(/|$) - [F]
# Settings, lock files, databases, logs, backups and editor files.
RewriteRule \.(toml|lock|env|ini|log|sql|sqlite|sqlite3|db|bak|old|orig|save|swp|swo|tmp|dist)$ - [F,NC]
RewriteRule ~$ - [F]
# A file that exists and is not a page: Apache serves it.
RewriteCond %{REQUEST_URI} !/cgi-bin/
RewriteCond %{REQUEST_FILENAME} -f
RewriteCond %{REQUEST_FILENAME} !\.(dovy|dhtml|php)$
RewriteRule ^ - [L]
# Everything else is a page.
RewriteCond %{REQUEST_URI} !/cgi-bin/
RewriteRule ^ cgi-bin/dovy-serve [L]
```

`Options -MultiViews` stops Apache from looking for a `guestbook.*` file itself and answering 404, and `-Indexes` from listing a folder. In `cgi-bin/`, next to `dovy-serve`:

```text
Options +ExecCGI
SetHandler cgi-script
```

While a site moves from PHP page by page, `dovy serve --init-cgi site --keep-php` writes rules that send an address to `dovy-serve` only when its Dovy page exists (`/page`, `/page.php`, `/page.dhtml` for `page.dhtml` or `page.dovy`, `/` for `index.dhtml`), so every other PHP page keeps running in PHP; the deny-list is the same:

```text
# An address whose Dovy page exists runs in dovy-serve: /page, /page.php,
# /page.dhtml or /page.dovy for page.dhtml or page.dovy, / for index.dhtml.
# Anything else, PHP pages included, stays with Apache.
RewriteCond %{REQUEST_URI} !/cgi-bin/
RewriteRule \.(dovy|dhtml)$ cgi-bin/dovy-serve [L]
RewriteCond %{REQUEST_URI} !/cgi-bin/
RewriteCond %{REQUEST_FILENAME}.dhtml -f [OR]
RewriteCond %{REQUEST_FILENAME}.dovy -f [OR]
RewriteCond %{REQUEST_FILENAME}/index.dhtml -f [OR]
RewriteCond %{REQUEST_FILENAME}/index.dovy -f
RewriteRule ^ cgi-bin/dovy-serve [L]
RewriteCond %{REQUEST_URI} !/cgi-bin/
RewriteCond %{REQUEST_FILENAME} ^(.+)\.php$
RewriteCond %1.dhtml -f
RewriteRule ^ cgi-bin/dovy-serve [L]
RewriteCond %{REQUEST_URI} !/cgi-bin/
RewriteCond %{REQUEST_FILENAME} ^(.+)\.php$
RewriteCond %1.dovy -f
RewriteRule ^ cgi-bin/dovy-serve [L]
```

Requests for `.php` addresses go to `dovy-serve` too: it runs the Dovy page of the same name, so a site moved from PHP ([Moving from PHP](../docs/27-moving-from-php.md)) keeps its links, and it never sends a PHP file's source.

The site may also be a subfolder of the web space (`www/demo/` with its own `cgi-bin/`): `dovy-serve` takes as its site the folder that holds its `cgi-bin/`, sees paths from there, and turns a page's redirect to `/guestbook` into `/demo/guestbook`, so links between pages are best written relative (`guestbook`, `css/site.css`).

Every request can be written to an access log in Apache's format, which hosting dashboards already read, and every error, with the lines pages write with `page.log("...")`, to an error log: name the files in `site.toml` (`[log]` with `access = "logs/access.log"` and `error = "logs/error.log"`) or, for every site of a server, with `--access-log` and `--error-log`.

One server can also host many sites: `dovy serve --sites /srv/sites` serves `/srv/sites/example.com` for requests to `example.com` and `www.example.com`. Before publishing, `dovy serve site --check` checks every page and exits with an error if one would fail.

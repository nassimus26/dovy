# Moving from PHP

A PHP site on shared hosting can become a Dovy site on the same hosting, page by page: Dovy pages sit in the same folder, answer the same addresses, keep their visitors' sessions in files, send mail and query the same MySQL database. What changes is what can go wrong: a Dovy page runs in a sandbox, cannot be tricked into running a visitor's SQL, never has its source sent to a browser, and is checked before it runs. [Dovy instead of PHP](https://dovy.cc/dovy-vs-php.html) explains why; this page is how.

## Convert the site

Migrating an existing PHP site to Dovy is simple and straightforward: **you only need one command**:

```bash
$ dovy-serve --from-php site
```

This runs cleanly in a single step with the following result:

```text
wrote inc/_header.dhtml
wrote inc/lib.dovy
wrote index.dhtml
wrote login.dhtml
index.php:47: PHP's `/` of two integers can give a float; Dovy's gives an Int: write `f64(a) / b` where a fraction is meant
4 files converted, 1 places to check (marked TODO(php) in the files)
```

`--from-php` takes a folder or one file and writes, next to each PHP file:

- for a page, a [template](26-scripting-and-hosting.md#template-pages-dhtml) `name.dhtml`: the page's HTML as it was, with `{{ value }}` where PHP echoed a value and `{% %}` around its code, loops and conditions;
- for an included file that writes HTML (a header, a footer), a template part `_name.dhtml`, which the page includes in place, seeing its variables as PHP's include did;
- for an included file of functions, `name.dovy`, which the page imports.

It never replaces a file that exists unless you add `--force`. Everything it could not translate is listed with its file and line, and marked in the page with a `TODO(php)` comment just above. Read each page, test it with `dovy serve site --check` and in a browser, and remove the TODO lines as you go. The PHP files can stay where they are: the server never sends them, and a request for `index.php` runs `index.dhtml`, so links and bookmarks keep working.

A page such as this one, with its header:

```text
<?php
session_start();
$title = 'Messages';
include 'inc/header.php';
$name = isset($_GET['name']) ? trim($_GET['name']) : 'visitor';
$_SESSION['visits'] = ($_SESSION['visits'] ?? 0) + 1;
$stmt = $pdo->prepare('SELECT author, body FROM messages ORDER BY id DESC LIMIT 20');
$stmt->execute();
?>
<h1>Hello <?= htmlspecialchars($name) ?></h1>
<?php foreach ($stmt->fetchAll() as $row): ?>
  <p><b><?= htmlspecialchars($row['author']) ?></b>: <?= htmlspecialchars($row['body']) ?></p>
<?php endforeach; ?>
```

```text
<!DOCTYPE html>
<html>
<head><title><?= htmlspecialchars($title) ?></title></head>
<body>
```

becomes `index.dhtml`:

```html
{# Converted from index.php by `dovy-serve --from-php`: read it, test it, then #}
{# remove the TODO(php) lines once each is handled. #}
{% import db %}
{%
// session_start(): sessions start by themselves (page.session)
var title = "Messages"
%}
{% include "inc/_header.dhtml" %}
{%
var name = if page.query("name") != null then page.query("name").trim() else "visitor"
page.setSession("visits", page.session("visits") ?? 0 + 1)
// stmt: the statement prepared here runs at its `execute`
var stmt_rows = db.query("SELECT author, body FROM messages ORDER BY id DESC LIMIT 20", [])
%}
<h1>Hello {{ name }}</h1>
{% for row in stmt_rows %}
  <p><b>{{ row["author"] }}</b>: {{ row["body"] }}</p>
{% end %}
```

and `inc/_header.dhtml`:

```html
{# Converted from inc/header.php by `dovy-serve --from-php`: read it, test it, then #}
{# remove the TODO(php) lines once each is handled. #}
<!DOCTYPE html>
<html>
<head><title>{{ title }}</title></head>
<body>
```

Every `{{ }}` escapes, so `htmlspecialchars` disappears, and so does every place it was forgotten: a PHP `<?= $x ?>` without it becomes `{{ x }}` too. Where a page really echoed HTML it built itself, the converted page shows the tags as text; write `{{{ x }}}` there.

<details class="vs-more">
<summary>What it translates</summary>

| PHP | Dovy page |
|---|---|
| HTML around `<?php ?>`, `<?= $x ?>`, `echo`, `print`, `printf` | The HTML as it is, `{{ x }}` (escaped), and `page.write(...)` inside code |
| `$_GET['x']`, `$_POST['x']`, `$_REQUEST['x']`, `$_COOKIE['x']` | `page.query("x")`, `page.form("x")`, `page.param("x")`, `page.cookie("x")` |
| `$_SESSION['x']`, `$_SESSION['x'] = v`, `unset($_SESSION['x'])` | `page.session("x")`, `page.setSession("x", v)`, `page.removeSession("x")` |
| `session_start()`, `session_regenerate_id()`, `session_destroy()` | nothing (sessions start by themselves), `page.renewSession()`, `page.endSession()` |
| `$_SERVER['REQUEST_METHOD']`, `['REQUEST_URI']`, `['HTTP_HOST']`, `['REMOTE_ADDR']`, `['HTTP_USER_AGENT']` | `page.method()`, `page.path()`, `page.host()`, `page.remoteAddress()`, `page.header("User-Agent")` |
| `$_FILES['f']`, `move_uploaded_file` | `page.upload("f")`, `page.saveUpload("f", path)` |
| `header('Location: x')`, `header('A: b')`, `http_response_code(n)`, `setcookie` | `page.redirect("x")`, `page.setHeader("A", "b")`, `page.status(n)`, `page.setCookie(name, value, maxAge)` |
| `include`, `require`, `include_once`, `require_once` of a `.php` file | `{% include "_file.dhtml" %}` for a file that writes HTML; `import "file.dovy"` and a call of `include_file()` for one that declares functions |
| `function f(int $a, $b = 1): string` | `fun f(a: Int, b: Any? = 1): String` |
| `if`, `elseif`, `else`, `while`, `do`, `for`, `foreach`, `switch`, and `endif`, `endforeach`... | `if`, `else if`, `while`, `for i in a..<b`, `for (k, v) in m`, `match` |
| `.`, `.=`, `"Hi $name"`, `"{$a['b']}"`, `===`, `!==`, `&&`, `\|\|`, `!` | string templates, `+=`, `==`, `!=`, `and`, `or`, `not` |
| `htmlspecialchars`, `strlen`, `strtolower`, `trim`, `str_replace`, `strpos(...) !== false`, `substr`, `explode`, `implode`, `str_repeat`, `ucfirst`, `nl2br`, `strip_tags` | `page.escape`, `byteCount`, `lower()`, `trim()`, `replace`, `indexOf(...) != null`, `drop`/`take`, `split`, `join`, `repeat`, `text.newlinesToBr`, `text.stripTags` |
| `sprintf`, `number_format`, `date('d/m/Y H:i')`, `time()` | `text.format`, `text.formatNumber`, `time.format(time.nowMillis(), "dd/MM/yyyy HH:mm")`, `time.nowMillis() / 1000` |
| `preg_match`, `preg_replace`, `preg_split`, `preg_match_all` | `text.search(...) != null`, `text.replacePattern`, `text.splitPattern`, `text.searchAll` |
| `md5`, `sha1`, `hash('sha256', ...)`, `hash_hmac('sha256', ...)`, `base64_encode`, `bin2hex(random_bytes(n))` | `text.md5`, `text.sha1`, `text.sha256`, `text.hmacSha256`, `text.base64Encode`, `text.randomToken(n)` |
| `password_hash`, `password_verify`, `password_needs_rehash`, `mail` | `page.hashPassword`, `page.verifyPassword` (which checks the `$2y$` hashes already in your user table, so nobody has to reset a password), `page.passwordNeedsRehash`, `page.mail` |
| `count`, `in_array`, `array_keys`, `array_values`, `array_key_exists`, `array_sum`, `array_slice`, `array_push`, `sort`, `range`, `json_encode`, `json_decode` | `count`, `contains`, `keys`, `values`, `containsKey`, `sum()`, `drop`/`take`, `add`, `sorted()`, `(a..b).toList()`, `json.encode`, `json.parse` |
| `new PDO(...)`, `mysqli_connect` | nothing: the connection is `[database]` in site.toml |
| `$pdo->prepare($sql)` then `$stmt->execute([...])`, `fetchAll`, `fetch` | `db.query(sql, [...])` (or `db.execute` for a change), its rows, `.first` |
| `mysqli_query($c, $sql)`, `while ($row = mysqli_fetch_assoc($r))`, `mysqli_insert_id` | `db.query(sql, [])`, `for row in rows`, `db.lastInsertId()` |
| SQL built from values: `"... WHERE id = $id"`, `"... name = '" . $n . "'"`, `"... LIKE '%$q%'"` | `"... WHERE id = ?"`, `"... name = ?"`, `"... LIKE ?"` with the values as parameters |
| `class`, `abstract`, `extends`, `implements`, `new`, `parent::`, `self::`, constants, constructor promotion | `class` (`open` where another extends it), `trait` for an interface, the constructor's parameters in the class's header, `super.` |
| A PHP `trait` and `use` | its members, written in each class that uses it |
| `enum Status: string`, `cases()`, `from`, `tryFrom`, `->value` | `enum Status: String`, `Status.all`, `Status.fromRaw(...)`, `.raw` |
| `fn($x) => ...`, `function ($x) use ($y) { ... }`, `array_map`, `array_filter`, `usort`, `match`, `instanceof`, `?->` | lambdas, `map`, `filter`, `sortedBy`, `match`, `is`, `?.` |
| `beginTransaction`, `commit`, `rollBack` | `db.begin()`, `db.commit()`, `db.rollback()` |

PHP is looser than Dovy in a few places, and the converter writes small helpers into a page that needs them: `truthy(v)` where a condition is not a comparison (PHP counts `null`, `0`, `""`, `"0"` and an empty array as false), `valuesOf` and `entriesOf` for a `foreach` over an array the converter cannot tell is a list or a map. A whole number that computed amounts are added to (`$total = 0; $total += $price;`) starts as `0.0`, and whole numbers in an array next to fractions become fractions, because Dovy adds an `Int` to an `f64` only when told to; a whole `f64` still prints as `3`. The files of a site share these helpers in `php-helpers.dovy`.

</details>

## What needs you

- **Variables shared with an included file of functions.** A template part sees the page's variables as PHP's include did. An included file that declares functions becomes a function instead, which takes the variables it reads as named parameters (`include_inc_lib(title = title)`); a variable it changes stays changed only inside it: return what the page needs instead.
- **Types PHP does not write.** Dovy's classes have typed properties. The converter takes each type from PHP's own, from `@var`, `@param` and `@return` comments, from the default value or from what the class puts in the property; where nothing tells, it writes `String` and lists the place.
- **Magic methods** (`__get`, `__call`...), static properties that hold objects, and interfaces of PHP itself (`ArrayAccess`, `IteratorAggregate`): give the method a name and call it, make the object in the page and pass it on.
- **References** (`&$x`), `global`, `$$name`, `eval`, `extract`, `compact`, a computed `include`: rewrite them; Dovy has none of these.
- **SQL whose structure comes from values**, such as a table or column name in a variable: the converter leaves it and says so. Choose the name from a fixed list in the page.
- **Exceptions.** `throw` becomes `fail`, which stops the page. `try`/`catch` has no Dovy equivalent: a function whose failure the page handles gives a `Result`, and so does `db.tryExecute` for a query that may fail (a duplicate email); other failures stop the page with a `500` and a line in the error log.
- **Numbers.** PHP's `/` of two integers can give a fraction, Dovy's gives an integer; write `f64(a) / b` where a fraction is meant.

## Settings

The database, mail and limits go in the site's `site.toml`, which is never served:

```toml
[site]
debug = true                       # errors on the page while you test; false in production

[database]
url = "mysql://shop@localhost:3306/shop"
password_env = "SHOP_DB_PASSWORD"  # or password = "..."

[mail]
host = "ssl0.ovh.net"
security = "tls"
username = "contact@example.com"
password = "..."
from = "contact@example.com"

[allow]
write = ["data", "uploads"]        # folders pages may write
```

## Put it online

On hosting that runs CGI programs, such as OVH's, upload `dovy-serve` into `cgi-bin/` with the `.htaccess` files `dovy serve --init-cgi site` writes (the [tutorial](../tutorials/16-scripting-and-web-pages.md#putting-a-site-online) shows them). Apache serves the files that exist itself, so these rules also refuse everything that is not for visitors: hidden files (`.env`, `.git`, the template cache), `data/`, settings, databases, logs and backups; `dovy serve site --check` warns when the `.htaccess` is missing or is not this deny-list. Two ways to switch:

- **All at once**: `dovy serve --init-cgi site` sends `.php` addresses to `dovy-serve` as well, so the PHP pages stop running the moment the `.htaccess` is in place, and each address runs its Dovy page. Convert and test everything before uploading it.
- **Page by page**: `dovy serve --init-cgi site --keep-php` sends an address to `dovy-serve` only when its Dovy page exists (`page.php` and `/page` once `page.dhtml` or `page.dovy` is there), and leaves every other request, PHP pages included, to Apache and PHP. Convert a page, upload it, and its address switches. Behind nginx or Apache with FastCGI, `dovy serve site --fastcgi 127.0.0.1:9000` takes the place of PHP-FPM. [Scripting and shared hosting](26-scripting-and-hosting.md) has the rest: the page API, the sandbox, logs and limits.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

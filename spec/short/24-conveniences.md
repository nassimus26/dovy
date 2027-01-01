# 24. Short versions

## Intro

What you usually add a framework for comes with Dovy: checking input, reading JSON, configuration, HTTP, databases, caching and security.

## 24.1

Write the rules on the fields. A value that breaks one of them cannot be made:

{example}

{table}

## Inside lists, maps and nested values

A rule can be written on what a list, a set or a map holds:

{example}

## Your own constraints

Group several rules under one name, or write a rule of your own:

{example}

## Groups

The same type may serve to create and to update. A group says which rules apply to each action:

{example}

## Function parameters and results

Rules also work on the parameters of a function. They are checked before its body runs:

{example}

## Rules that need the outside world

"This user name is free" needs a database, so it is a `Check`, not a rule on the type. An HTTP controller runs the checks after the other rules have passed:

{example}

## Messages, translations and errors

- All the mistakes are reported together, each with its path, a code and a message.
- Messages can be translated.
- An HTTP request that breaks a rule gets a 400 answer with the list.
- A field marked `@Hidden`, such as a password, never appears in a message.

## The rules outside the program

The same rules appear in the JSON Schema and the OpenAPI document of your service, and they also run in the browser.

## In the language, and in a package

The usual rules need no import. Those that depend on a country, such as `@Phone`, `@Iban` or `@PostalCode`, are in the `validators` package.

## 24.2

Name the formats in `@Derive`, and the type can be written and read in each of them:

```kotlin dovy
import dovy.format.json

@Derive(Json)
@Naming(Snake)
value Order(id: Int, @Name("customer") customerId: Int, paidInFull: Bool)

fun main(): Result<Unit> {
    let text = json.encode(Order(1, 7, true))
    print(text)
    print(json.decode<Order>(text)?)
    Ok(Unit)
}
```

```text
{"id":1,"customer":7,"paid_in_full":true}
Order(id=1, customerId=7, paidInFull=true)
```

{table}

## Compact formats

Between programs and on disk, a binary format is smaller and faster than JSON. Only the name in `@Derive` changes:

{example}

{table}

## Your own encoding

When a type should not be written field by field, for example `"12.50 EUR"`, give it a codec:

{example}

If the type already has `show()` and `parse`, `@EncodedAs(String)` is enough.

## Partial updates

`json.Partial<T>` receives a request that changes only some fields. Fields that are not in the request stay as they are.

## 24.3

Settings are an ordinary typed value. The compiler checks your configuration files against it:

{example}

{example}

## Sources and their order

The last one that gives a setting wins:

1. The default written in the type.
2. The files in `config/`: `app.toml`, then `app.prod.toml` for the profile `prod`.
3. The `.env` file, in development only.
4. The secrets directory.
5. Environment variables, such as `APP_PORT`.
6. Command-line options, such as `--port 9090`.

## Files and formats

Use TOML, YAML, JSON or Java properties. A file can import others, and each profile (`dev`, `prod`) can have its own file.

## Keys

`maxSize`, `max-size` and `MAX_SIZE` are the same key. In an environment variable, `pool.maxSize` is `APP_POOL_MAX_SIZE`.

## Values

- Each value is read as the type of its field: `90s` is a `Duration`, `10MiB` a size, `2026-12-09` a date.
- A field with no default and no `?` is required.
- `${env:NAME}` and `${file:/path}` take a value from elsewhere.

## Secrets

Mark a secret with `@Hidden`: it is shown as `****` everywhere, and never written to the logs. Kubernetes and Docker secrets are read directly.

## Checked at build time and in the editor

A wrong key or a value of the wrong type in a configuration file is an error in `dovy check` and in your editor.

## Loading, failures and changes at run time

- At start-up, all the problems are listed together, each with the file or the variable it comes from.
- `dovy run -- --config-explain` prints every setting and where it came from.
- `config.watch` follows the changes while the program runs.

## Feature flags

Turn a feature on for some users, or for a share of them, from the configuration:

{example}

{example}

A flag is off unless the configuration turns it on, and a user always gets the same answer.

## 24.4

Each component says what it needs. The compiler puts them together:

{example}

- `@Component` registers a type; `@Provides` registers what a function returns.
- `wire<T>()` builds `T` with everything it needs.
- If something is missing, the program does not compile, and the error shows what needs it.

## Profiles, conditions, scopes and lifecycle

{example}

- A component can exist only in one profile, or only when a feature is on.
- It is made once and shared, unless you ask for one per use, per request or per fiber.
- `@Init` runs after it is built, and it is closed at the end.

## Controllers

A class with `@Controller` answers HTTP requests:

{example}

- The parameters are taken from the path, the query or the body, and checked first.
- A value becomes a 200 answer, `null` a 404.
- The OpenAPI document is made for you.

## Middleware

{table}

## Typed clients

Describe a remote service as a trait, and call it like any object:

{example}

## An API gateway

The `gateway` package puts one address in front of several services, with sign-in and limits for each caller:

{example}

## Links in responses

The `hypermedia` package adds links to a response, so that the client knows what it can do next:

{example}

## Tools for AI agents

The `mcp` package lets an AI agent call the methods of a service marked `@Tool`:

{example}

## What a service speaks

One program can offer REST, GraphQL, gRPC and WebSocket at the same time, from the same components.

## GraphQL

The schema comes from your types:

{example}

With `@Batch`, a list of 50 todos needs one query for their authors, not 50.

## gRPC

Import the `.proto` file, then implement the service as a trait:

{example}

## Checked queries

Your SQL is checked when you build, against your migration files: tables, columns and types.

{example}

{example}

## Migrations

Put your changes in `migrations/`, as `0001_create_todos.sql`, `0002_add_due_date.sql`. Each is applied once, in order:

- `dovy db new NAME` creates the next file.
- `dovy db migrate` applies those that are waiting.
- `dovy db status` shows where you are.

## Repositories

Write a trait, and the compiler writes the code that reads and saves:

{example}

- `Crud` brings `find`, `all`, `insert`, `update` and `delete`.
- `@Query` runs the SQL you wrote.
- Nothing is read or written without a call that says so.

## Repository kinds

Extend the trait that has what you need: `Crud` for the usual operations, `Paging` for pages, `SqlRepository` for everything SQL offers.

## Queries from method names

The name of the method can be the query. The compiler checks it against your fields:

{example}

## Relations and object mapping

A field `Rel<T>` holds the related rows. You say when to load them, so no query is hidden:

{example}

## Versions, timestamps and lifecycle

{example}

With `@Version`, saving a row that somebody else changed in the meantime gives an error, instead of losing their change.

## Soft deletes, tenants and filters

| Annotation | Effect |
|---|---|
| `@SoftDelete` | Deleting marks the row, and keeps it |
| `@TenantId` | Each customer sees only their own rows |
| `@Filter` | Adds a condition to every read |

## Bulk writes, aggregates and keyset pages

Change or delete many rows with one statement, compute a sum or an average in the database, and read page after page quickly in a large table.

## Converters, encrypted columns, history and caching

- A converter stores a type that the database does not know.
- `@Encrypted` stores a field encrypted: the database never holds the clear text.

{example}

## Writing your own data layer

The data layer is an ordinary package, made with annotations that any package can use. You can write your own in the same way.

## Transactions

`db.transaction { tx -> ... }` saves everything when the block succeeds, and nothing when it fails.

## `@Transactional`

The same, written on a function:

{example}

`isolation` asks for a level, such as `Isolation.Serializable`. If the database cannot give it, the function returns an error and nothing runs.

`timeout` stops the function when it takes too long, and undoes its changes.

When a function called inside another's transaction fails, everything is undone, even if the caller ignores the error. With `Propagation.Nested`, only the part that failed is undone.

With `Propagation.RequiresNew`, the function has a transaction of its own, on a second connection: what it saves stays, even if the caller is undone.

## Replicating between databases

Keep the result of a query up to date in another service's database:

{example}

Each change arrives once and in order, even after a crash.

## 24.7

{example}

| Annotation | Effect |
|---|---|
| `@Cached` | Keeps the results |
| `@Every`, `@Cron` | Runs on a schedule |
| `@Retry` | Tries again after a passing error |
| `@Timeout` | Gives up after a time |
| `@CircuitBreaker` | Stops calling a service that keeps failing |
| `@RateLimit` | Limits the calls per period |

## Background jobs

A job is work to do later, which survives a crash:

{example}

A job is done at least once, so write it so that doing it twice does no harm.

## Batch jobs

The `batch` package goes through many items in groups. After a crash, it continues where it stopped:

{example}

## The transactional outbox

Send a message to another system only if your change was really saved:

{example}

## Keys and values in a SQL database

The `kv` package keeps values by key, with an expiry, in the database you already have:

{example}

## Vectors, places, graphs and time series in a SQL database

| Package | For |
|---|---|
| `vector` | Finding what is most similar |
| `geo` | Finding what is near a place |
| `graph` | Following links, shortest paths |
| `timeseries` | Measures over time |

They work with any SQL database, with no extension to install.

## 24.8

| Annotation | Effect |
|---|---|
| `@Timed` | Measures the time of each call |
| `@Counted` | Counts the calls, and those that failed |
| `@Traced` | Follows the call across your services |

`Server(metrics = true)` publishes the numbers at `/metrics`, for Prometheus.

## 24.9

Publish an event, and each function marked `@On` for it runs:

{example}

Inside a transaction, the event leaves only if the transaction is saved.

## 24.10

- `TestClient` calls your controllers with no network.
- `test.database()` gives an empty database with your migrations applied.
- `test.clock` moves the time, so that no test has to wait.

## 24.11

`@Mapper` copies one type into another, such as a row into an API answer. A field you forget is a compile error:

{example}

## 24.12

Say who can call what, on the code itself:

{example}

{example}

A route with no rule does not compile, so nothing is public by accident.

## Who is calling

| Way in | For |
|---|---|
| Sessions | A web site with a login form |
| Bearer tokens (JWT) | An API |
| OpenID Connect | Signing in with Google and others |
| API keys | Other programs |
| Passkeys | Signing in without a password |

## What they may do

- `@Auth`: someone signed in. `@Auth(role = "admin")`: with this role.
- `@Public`: everyone.
- `@Allow(...)`: a rule of your own, checked by the compiler.
- `@Owned(by = "customerId")`: each person reads only their own rows.

## The web's defences

They are on from the start: requests from other sites are refused, HTTPS is required, safe headers are sent, and sizes are limited.

## Testing

`asUser("ana", roles = ["support"]) { ... }` signs in inside a test. `everyRoute` tries each route without rights, and fails if one lets it in.

## In the language, and in packages

`security` is in the standard library, with sessions, tokens, OpenID Connect, API keys, passkeys and mutual TLS.

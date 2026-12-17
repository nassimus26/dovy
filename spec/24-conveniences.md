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
- **Structural constraints hold for the value's whole life.** `@Range`, `@Length`, `@NotBlank`, `@Pattern`, `@Email`, `@Url` and `init` rules depend only on the value, so they can be kept true: assigning a constrained field runs its constraint, like a field guard ([4.4](04-type-members.md#44-properties)), and fails like `require`, before the field changes, so the old value stays.
- **`inout` is copy-in, copy-out for a constrained type.** The callee works on its own copy of the argument; when it returns normally, the copy is validated and only then written back to the caller's storage. If the validation fails, or the callee fails, is cancelled or returns through `?`, the caller's storage keeps the value it had before the call. The caller can never observe an invalid value, and neither can anything else, because the `inout` argument is exclusive for the call ([3.4](03-bindings-and-functions.md#inout-parameters)). Inside the callee, the copy may be invalid between two writes; it is checked once, at the end. A type without constraints is passed by reference as before, and the optimizer passes a constrained one by reference too when it proves every path validates before returning.
- **Rules over several fields.** A field named by an `init` rule cannot be assigned on its own anywhere, including through a helper, an alias or `inout`: the compiler finds the fields a rule reads by following the rule's calls, and a rule that calls something it cannot follow (a function value, `any Trait`) makes every field of the type participate. Such fields change through `copy(...)`, which runs every constraint and rule once on the new value. So `signUp.age = 200` fails, `signUp.password = "x"` does not compile, and `signUp.copy(username = u, password = p)` checks both together.
- **Time-relative constraints are checked when the value is made or written, not kept.** `@Past` and `@Future` compare with the clock in context at that moment; a booking that was in the future when it was validated stays valid as a value after its date passes. To re-check, call `x.validate()`, which every constrained type has and which returns `Result<Unit, ValidationErrors>`.
- A rule that a whole program relies on deserves a type: `value Email(@Email raw: String)` is validated once, and every function that takes an `Email` can trust it.

- Status: the constraints `@Range`, `@Length`, `@NotBlank`, `@Pattern`, `@Email` and `@Url` are declared in the prelude, and the `validation` package checks them: `validation.validate(x)` returns `Result<Unit, ValidationErrors>` with every violation and its path, looking inside nested values, classes, nullable values and lists, and `validation.violations(x)` lists them. The decoders of `json`, `toml`, `yaml`, `csv` and `xml` validate what they read. `@Range` takes `Int` bounds, also for floating-point fields. Not yet: constraints checked by the constructor and by assignment, `T.checked(...)`, `check(..., field = )` in `init`, copy-in, copy-out for `inout`, the compile-time checks of constant arguments and of `@Pattern`'s expression, `@Past` and `@Future`, and bounds on `Decimal` and `Duration`.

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
| `@AsObject` on a value of one field | Written as an object of that field, not as the field itself |

- A missing field takes its default from the header, and a missing `T?` field is null. Anything else missing is a `DecodeError` naming the path.
- An enum without fields is written as its variant name. A one-field `value` is written as its field, so `OrderId(7)` is `7`.
- Defaults that need no annotation: `Instant` and dates as ISO 8601, `Duration` as ISO 8601, `Decimal` as a string so no precision is lost, bytes as Base64, `Map<String, V>` as an object.
- `json.parse(text)` returns a `JsonValue` tree for data with no fixed shape. It can be used as `dyn`.
- Encoders and decoders are generated per type and stream: a large array is read element by element, never through an intermediate tree.
- Status: the `json` package is implemented: `json.encode` (with `pretty`), `json.decode<T>`, `json.parse`, `json.fromJson`, `json.toJson` and `JsonValue`, for numbers, `Bool`, `String`, `Char`, nullable types, `List`, `Set`, `Map`, values and classes, one-field values and enums without fields, with `@Name`, `@Skip`, `@Naming` and `@Strict`. Not yet: `@Flatten`, `@Tagged` and enum variants with fields, `Instant`, `Duration`, `Decimal` and bytes, validation while decoding (24.1), and streaming: a document is parsed into a `JsonValue` first. The `toml`, `yaml`, `csv` and `xml` packages are implemented too, each with `parse`, `decode<T>` and `encode`: TOML and YAML read into a `JsonValue` and decode through the same reflective reader, so a type reads alike in all three; CSV reads and writes a `List<T>` with a header row (`separator` chooses the separator); XML reads into `XmlElement`s, writes a field as an element of its name and reads it from an element or an attribute. Not yet in YAML: anchors, aliases, tags and several documents; in TOML, dates and times are read as strings.

### Partial updates

`json.Partial<T>` is a request body that changes only part of a `T`. It reads any JSON: an object is a JSON Merge Patch (RFC 7396), where each member replaces the field it names, `null` removes an optional field and a nested object is merged member by member; an array is a JSON Patch (RFC 6902), whose `add`, `remove`, `replace`, `move`, `copy` and `test` operations address fields and elements by JSON Pointers (RFC 6901).

```kotlin dovy
@Patch("/{id}")
fun edit(id: Int, @Body changes: Partial<Todo>): Result<Todo> = sql.patch(todos, id, changes)
```

- `json.applyPatch(x, p)` writes `x` as JSON, applies the patch and reads a `T` back, checking the constraints of 24.1. A patch can never leave a value that a whole body would have been refused for. A JSON Patch applies all of its operations or none, and a failed `test` refuses the patch.
- `data.patch(repo, id, p)` (also `sql.patch`) reads the row, applies the patch, checks it and updates the row. A patch that names the `@Id` field is refused.
- `p.fields()` lists the top-level fields a patch may change, for authorization checks before it is applied. `json.mergePatch`, `json.jsonPatch` and `json.pointer` work on `JsonValue` trees directly.
- OpenAPI (24.5) describes a `Partial<T>` body under `application/merge-patch+json` (the schema of `T` with every field optional) and `application/json-patch+json` (an array of operations).
- The type is `Partial`, not `Patch`, because `@Patch` already names the route annotation.

Status: implemented as described (`run/json_patch.dovy` runs the examples of both RFCs; `run/patch_routes.dovy` serves a `@Patch` route, its OpenAPI and a repository row). Not yet: patches of formats other than JSON, and a typed builder of patches for clients.

## 24.3 Configuration

A program's settings are an ordinary typed value. The compiler knows every configuration type of the program, so it checks the configuration files against them at build time, gives editors completion and errors inside those files, and turns every setting into a typed field the program reads without parsing anything.

```kotlin dovy
/// Settings of the shop service.
@Derive(Config)
value AppConfig(
    /// The port the HTTP server listens on.
    @Range(1..65535) port: Int = 8080,
    @Name("database_url") db: String,
    @Hidden apiKey: String,
    mode: Mode = Mode.Normal,
    pool: PoolConfig = PoolConfig(),
)

/// The connection pool.
@Derive(Config)
@ConfigRoot("pool")
value PoolConfig(
    /// Connections kept open at most.
    @Range(1..500) maxSize: Int = 20,
    idleTimeout: Duration = 5min,
    @Renamed("pool.max-idle") minIdle: Int = 2,
)

enum Mode {
    Normal
    ReadOnly
    Maintenance
}

let config = Config.load<AppConfig>()?
```

```toml
# config/app.toml
port = 9000
database_url = "postgres://db/shop"
api-key = "${env:SHOP_API_KEY}"
mode = "ReadOnly"

[pool]
max-size = 50
idle-timeout = "90s"
```

### Sources and their order

`Config.load` reads these sources. Each one overrides the ones above it:

1. The defaults written in the type.
2. The configuration files: `config/app.<ext>`, then `config/app.<profile>.<ext>` for each active profile in order, then the files named by `DOVY_CONFIG` or `--config` (a comma-separated list; a name starting with `?` may be missing). Each file is read with what it imports (below).
3. A `.env` file in the project directory, in the `dev` profile only.
4. The secrets directory, when one is given: one file per setting (below).
5. Environment variables: `APP_PORT`, `APP_DATABASE_URL`, `APP_POOL_MAX_SIZE`. The prefix is the package name, or the one given by `@Prefix("SHOP")`. A list can also be given element by element, `APP_HOSTS_0`, `APP_HOSTS_1`.
6. Command-line options: `--port 9090`, `--pool.max-size 50`, `--pool.max-size=50`.
7. Overrides given in code, for tests: `Sources(overrides = ["port": "0"])`.

Every value remembers where it came from, so every message, `Config.explain` and the editor name the file and line, the variable or the option that set it.

### Files and formats

- A configuration file is TOML (`.toml`), YAML (`.yaml` or `.yml`), JSON (`.json`) or Java properties (`.properties`). The format comes from the extension. A team migrating from Spring Boot keeps its `application.yml` by naming it: `Sources(name = "application")`.
- One name in two formats in the same place (`app.toml` and `app.yaml`) is an error, not a precedence rule to remember.
- **Imports.** A file lists other files in `dovy.import`, relative to itself: `dovy.import = ["shared.toml", "?local.toml"]`. An imported file overrides the file that imports it, as in Spring Boot; a name starting with `?` may be missing, and a cycle of imports is an error.
- **Profiles.** The active profiles come from `--profile`, then `DOVY_PROFILE`, as a comma-separated list read in order (`prod,eu`): each later profile overrides the earlier ones. The default is `dev` under `dovy run` and `dovy test`, and `prod` otherwise. `dovy.profiles.groups` in `app.<ext>` expands one profile into several (`prod = ["prod-db", "metrics"]`), and `dovy.profiles.include` adds profiles to every run. `Config.profiles()` gives the active list, and dependency injection reads the same one ([24.4](#244-dependency-injection)).
- The table `dovy` is reserved for these keys; a configuration type cannot have a field of that name.

### Keys

- A setting's key is the field's name, or its `@Name`, under the field names of the values that hold it: `pool.maxSize`. `@ConfigRoot("pool")` binds a type to the table under that key, so a library's settings type can be loaded on its own, `Config.load<PoolConfig>()`, from the same files as the application's.
- **Relaxed keys.** A key matches its field whatever its case and separators: `maxSize`, `max-size`, `max_size` and `MAX_SIZE` are the same key in files and options; kebab case is the recommended spelling in files. An environment variable is the key in screaming snake case after the prefix.
- **Renamed keys.** `@Renamed("pool.max-idle")` keeps reading an old key: the value is used, and a warning at start-up and in the editor names the new key, with a quick fix that renames it in the file. `@Deprecated("...")` on a field warns the same way wherever the key is set.
- **Unknown keys.** A key that no configuration type of the program reads is an error at build time and in the editor, with the nearest known key suggested (`did you mean max-size?`). A file meant for something else can opt out with `dovy.ignore = ["legacy.*"]`. At run time `Config.load<T>()` cannot know the other types, so it reports only the unknown keys under its own root.

### Values

- A value is read as the type of its field: `Bool` (`true`, `false`, and in variables and options also `yes`, `no`, `on`, `off`, `1`, `0`), integers and floats, `String`, enums by the name of a variant (relaxed like keys), `Duration` (`90s`, `5min`, `1h30min`, `250ms`, or a number of milliseconds), `ByteSize` (`512KB`, `10MiB`), `Url`, `Path`, `Regex`, `Date` and `Instant`, a list or set (an array in a file; JSON or comma-separated parts in a variable or option), `Map<String, T>` (a table, whose keys are kept as written), a nested value (a table), and any type with a `parse(String)` static function.
- A nullable field may be left out; a field with neither default nor `?` is required.
- **Placeholders.** A string may refer to other settings and sources: `${pool.max-size}`, `${name:default}`, `${env:NAME}`, `${env:NAME:default}`, `${file:/run/secrets/db}` (the file's contents, without the final line break), and `${random.uuid}`, `${random.int}`, `${random.int(1,100)}`, computed once per load. `$${` writes `${`. Placeholders are resolved after every source is merged, so a later source changes what an earlier file refers to; a cycle is an error naming its keys.

### Secrets

- `@Hidden` marks a setting as a secret: masked as `****` by `show()`, `Config.explain` and the observability endpoints (24.8), and never written to logs.
- `Sources(secrets = "/run/secrets")` or `DOVY_CONFIG_SECRETS` reads a directory of one file per setting, named by its key (`database-url`, `pool.max-size`) or by its environment variable name: the layout of Kubernetes secrets and Docker secrets. Every value read from it is hidden as well.
- Writing a `@Hidden` setting in plain text in a configuration file kept in the repository is a warning in the build and the editor, which suggests `${env:...}` or `${file:...}`.

### Checked at build time and in the editor

- `dovy check`, `dovy build` and `dovy test` check every file of the project's `config/` directory against the program's configuration types: unknown keys, values of the wrong type, enum names that do not exist, bounds of `@Range` and `@Length`, `@Pattern`, required settings that no committed file and no default provide for a profile (a warning, since an environment variable may provide them), placeholders that name nothing, renamed and deprecated keys, and plain-text secrets. A mistake in a committed configuration file stops the build, with the file, line and column, as a type error does.
- The language server (18.5) gives the same problems as you type in a configuration file, and in it:
  - completion of keys, for the table the cursor is in, each with its type, default and documentation, and of values: enum variants, `true` and `false`, the default, and the profiles for `dovy.profiles`;
  - hover on a key: its documentation (the field's `///` comment), type, default, bounds, environment variable and command-line option, and the value it has in each profile with where that value comes from;
  - go to definition from a key to its field, find references from a field to every file and line that sets it, and renaming a field renames its key in every configuration file;
  - quick fixes: the suggested key for an unknown one, the new key for a renamed one, and a missing required key added with a placeholder value.
  The VS Code extension and the IntelliJ plugin send `config/*.toml`, `.yaml`, `.yml`, `.json` and `.properties` files to `dovy lsp` for this.
- **Metadata for other tools.** `dovy config schema` writes a JSON Schema per configuration file (`target/config/app.schema.json`), so editors without the plugin (Taplo for TOML, the YAML language server) check and complete the files too; `dovy config metadata` writes every key with its type, default, documentation, environment variable and option as JSON.
- Spring Boot learns this from an annotation processor that runs on one module at a time, and its editors only warn. In Dovy the compiler sees every configuration type of the program and its dependencies, so a key read by a library is known, and a mistake is an error before the program runs.

### Loading, failures and changes at run time

- Values are validated as in 24.1. Every problem of every source is reported together, at start-up, each with its source: `pool.maxSize: must be at most 500 (from env APP_POOL_MAX_SIZE)`.
- `Config.explain<AppConfig>()` prints every setting, its value and where it came from, with `@Hidden` values masked. `dovy run -- --config-explain` prints it and exits, for any program that loads its configuration through `Config.load`.
- **Reloading.** `Config.watch<T>()` gives a `Live<T>`: `live.current` is the last good configuration, `live.onChange { old, new -> ... }` runs after each change, `live.reload()` reads every source again now, `live.reloadIfChanged()` only when a file's time or size changed or a file appeared or went away, and `live.follow(scope, every = 2s)` does that in a task of the scope. The files and the secrets directory are watched; a new configuration that fails to load or validate is reported and the last good one stays. A field marked `@Fixed` (a port, a pool size) keeps the value it had at start-up, and a change to it is reported as needing a restart.
- **Injection.** A type with `@Derive(Config)` is provided to `wire` without a `@Provides` function: `Config.load<T>()` builds it, so the wiring returns `Result` and fails with the configuration's problems. A component that takes `Live<T>` receives the watched configuration. `@Component(whenConfig = "search.enabled")` registers a component only when that setting is `true` (Spring Boot's `@ConditionalOnProperty`); since configuration is read at run time, the graph is checked with and without it.
- **The data layer.** `sql.DataSourceConfig` (`url`, `user`, `@Hidden password`, `pool`, `migrate`) is a configuration type with the root `datasource`, and a program that wires a `Pool` without providing one gets it from `[datasource]`, as `spring.datasource` does. The database drivers, Dovy-DB's client, the cache and the broker clients ship configuration types of their own, so their keys are completed and checked like the program's.
- **Tests.** A configuration type is an ordinary value, so a test builds one directly. `Sources(dir = ..., profile = "test", env = [...], args = [...], overrides = [...])` loads from given sources, and `test.env` (19) sets variables for one test.

### Compared with Spring Boot

| Spring Boot | Dovy |
|---|---|
| `@ConfigurationProperties(prefix = "pool")` | `@Derive(Config) @ConfigRoot("pool")` on a value type; immutable, built through its constructor, so `init` checks run |
| `application.properties`, `application.yml`, `application-{profile}` | `config/app.toml`, `.yaml`, `.json` or `.properties`, and `app.<profile>.<ext>`; two formats of one name are an error |
| `spring.profiles.active`, profile groups, `spring.config.activate.on-profile` | `--profile`, `DOVY_PROFILE`, `dovy.profiles.groups`; one file per profile |
| `spring.config.import`, `optional:`, `configtree:` | `dovy.import` with `?`, and the secrets directory |
| Relaxed binding | The same, in files, variables and options |
| `${...}` placeholders, `${random.*}` | The same, plus `${env:}` and `${file:}`, with cycles reported |
| `@Validated` with Bean Validation | Validation is always on (24.1), every problem reported at once, with its source |
| Configuration metadata from an annotation processor, warnings in the IDE | Metadata from the compiler for the whole program; unknown keys and bad values are build errors; hover shows the value in each profile |
| `/actuator/env`, `/actuator/configprops` with sanitizing | `Config.explain`, and the same over the observability endpoint, `@Hidden` masked |
| `spring-boot-properties-migrator` | `@Renamed`, with a warning and a quick fix |
| `@RefreshScope` (Spring Cloud) | `Config.watch<T>()` and `Live<T>`, validated before it replaces the last good value, `@Fixed` for settings that need a restart |
| `@ConditionalOnProperty` | `@Component(whenConfig = ...)`, both graphs checked |

Status: the `config` package implements this as `config.load<T>()`, `config.explain<T>()`, `config.profiles()` and `config.watch<T>()`, spelled with the package's name until compile-time reflection works in static methods; `config.Sources` chooses the directory, file name, profiles, prefix, extra files, secrets directory and overrides, and gives tests their own environment and options. Implemented in the package: files in TOML, YAML, JSON and properties, one name in two formats refused, `dovy.import` with `?` and cycles reported, several profiles in order from `--profile` or `DOVY_PROFILE`, with `dovy.profiles.groups` and `dovy.profiles.include`, extra files from `Sources.files`, `DOVY_CONFIG` and `--config`, relaxed keys in files, options and overrides, `@Renamed` keys read with a warning in `explain`, enum variants by relaxed name, `Duration` settings, lists by index in variables, placeholders (`${key}`, `${key:default}`, `${env:...}`, `${file:...}`, `$${`) with cycles reported, the secrets directory (`Sources.secrets`, `DOVY_CONFIG_SECRETS`) masked in `explain`, `@ConfigRoot`, `${random.uuid}`, `${random.value}`, `${random.int}`, `${random.long}` and bounded `int(...)` and `long(...)` from the system's secure source, `--config-explain`, which prints `explain` and stops the program before it starts, and `Live<T>` with `current`, `reload()`, `reloadIfChanged()`, `follow(scope, every)`, `onChange` and `@Fixed` settings listed in `needsRestart`, the reading done outside the lock that guards the current value (`run/config.dovy`, `run/config_sources.dovy`, `run/config_live.dovy`). `@Prefix`, `@ConfigRoot`, `@Renamed` and `@Fixed` are declared in the prelude, and `dovy run` sets `DOVY_PROFILE=dev` when it is not set. `dovy check`, `dovy build` and `dovy test` check the files of `config/` against every `@Derive(Config)` type of the program and its dependencies: syntax, unknown keys with the nearest known one suggested, `dovy.ignore`, the reserved `dovy` table, value types, enum names, durations, `@Range`, placeholders that name nothing, renamed and deprecated keys, plain-text secrets and two formats of one name. `dovy lsp` reports the same in open configuration files, with the required settings that no file of a profile sets (a warning), and completes keys (by table, with documentation, type and default) and values (enum variants, `true` and `false`, durations, the default, `${env:...}` for secrets), with hover (the setting's documentation, the value each file and profile gives it, its environment variable) and go to definition from a key to its field; find references from a field to every key that sets it and from a key to its field and the other files; renaming a field, from the program or from a key, renames its key in every file in the style each file writes it; quick fixes rename an unknown key to the suggested one or a renamed key to its new name, move a plain-text secret to `${env:...}` and add a missing required setting; and hover on a field in the program lists where it is set (the `lsp` tests `configuration_files_are_checked_and_completed` and `configuration_keys_have_usages_renames_fixes_and_profiles`); the VS Code extension and the IntelliJ plugin send `config/` files to it. `dovy config metadata` and `dovy config schema` write the metadata and the JSON Schema. Not yet: unknown keys under its root reported by `load` at run time, `@Length` and `@Pattern` in the files, files imported from outside the configuration directory in `reloadIfChanged`'s look, `ByteSize`, `Url`, `Path`, `Regex`, `Date`, `Instant` and `parse` types as settings, the package name as the default prefix (it is `APP`), the provider `wire` adds for configuration types and `Live<T>` injection, `whenConfig`, and `sql.DataSourceConfig`. `dovyc lsp` and `dovyc build` give the same answers and problems as `dovy` (the `selfhost_lsp` and `selfhost_test` comparisons).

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
- A missing binding, two bindings for the same type with neither marked `@Primary`, or a cycle not broken by `Lazy<T>` is a compile error that shows the chain of dependencies. When two things of one type are needed, the recommended way is to give each its own one-field `value` type, such as `value ReadPool(pool: Pool)`; `@Named` is there for traits with several implementations (below).
- By default `wire` creates one instance of each component and shares it. `@Component(scope = Each)` creates a new instance for every dependent. A component with the default scope is shared by every fiber that uses it, so `@Component` and `@Controller` make a class a `shared class` ([11.6](11-concurrency.md#116-shared-class)): its fields must be shareable, which the compiler checks, and a component with no `var` fields takes no lock, so this costs nothing. A `@Component(scope = Each)` class stays a plain class. Per-request data travels in context values, not in components.
- Components that implement `Closeable` are closed in reverse order of creation when the value returned by `wire` is released.
- Tests replace bindings: `wire<OrderService>(with = [mock<Mailer>(), fake<Clock>()])`. Each instance passed replaces the binding of its type.
- Injection is optional. `OrderService(repo, mailer, clock)` still works.

### Profiles, conditions, scopes and lifecycle

```kotlin dovy
@Component(profile = "dev")
shared class ConsoleMailer : Mailer

@Component(profile = "prod")
shared class SmtpMailer(config: AppConfig) : Mailer

@Component(when = Feature.enabled("search"))
shared class SearchIndex(pool: Pool)

@Component(scope = Request)
class RequestContext(user: User, traceId: TraceId)

@Component
shared class Warmup(cache: Cache, index: SearchIndex?) {
    @Init
    fun start(): Result<Unit> = cache.load()

    @Destroy
    fun stop() { cache.flush() }
}

@Component
class ReportJob(builder: Lazy<ReportBuilder>, exporters: List<any Exporter>)
```

- **Profiles.** `profile = "dev"` registers a component only in that profile; `!prod` means every profile but `prod`. The profile is chosen at build time with `dovy build --profile prod` or `[inject] profile` in `dovy.toml`, so a program built for `prod` contains none of the `dev` components, and every profile's graph is checked at once: a binding missing in one profile is a compile error that names the profile. `wire<T>(profile = env("APP_PROFILE"))` chooses among the checked graphs at run time instead, keeping every profile's components in the binary.
- **Conditions.** `when = ...` takes a compile-time condition (13.4): a feature from `[features]`, the target, or a constant. A component whose condition is false does not exist, and what needs it must take it as `T?` (`index: SearchIndex?` above) or the build fails with the reason.
- **Scopes.** `Shared` (the default) makes one instance per `wire`; `Each` makes one per dependent; `Request` makes one per HTTP request or message handled, held in the request's context and released with it, and `Fiber` one per fiber. A longer-lived component that depends on a shorter-lived one is a compile error (a shared component cannot hold a `Request` one); it asks for `Provider<T>` instead, whose `get()` returns the current one.
- **Lifecycle.** `@Init` runs after the component and its dependencies are built, in dependency order; returning `Err` makes `wire` fail and closes what was already built. `@Destroy` runs in reverse order when the wired graph is released, like `Closeable`. There are no `@PostConstruct` surprises: what runs at startup is visible in the generated code.
- **Optional, lazy and many.** `T?` is `null` when nothing provides `T`. `Lazy<T>` builds `T` at its first `get()`, which also breaks a dependency cycle the compiler would otherwise refuse. `List<any T>` and `Map<String, any T>` receive every component implementing `T`, in declaration order or by name; `@Order(n)` sets the order.
- **Choosing among several.** Where two components implement one trait, `@Primary` marks the one injected by default, and a parameter can name the other with `@Named("smtp")`; this complements one-field `value` types, which remain the recommended way for values such as pools.
- **Seeing the graph.** `dovy inject graph` prints the graph of each profile, and the editor shows, on a parameter, which component it receives.

Status: `@Component` (with `scope = Shared` or `Each`), `@Provides`, `@Primary` and `wire<T>()` are implemented: each `wire<T>()` becomes a generated function of plain constructor and provider calls in dependency order, returning `Result<T>` when a provider can fail; a component is bound under its type and every trait it implements, a parameter with a default that nothing provides keeps its default, `T?` is `null` when nothing provides `T`, and a missing binding, an ambiguous one and a cycle are compile errors with the chain of dependencies. Profiles are implemented for components and providers (`profile = "dev"`, `"!prod"`, `"dev, test"`), with the profile chosen by `--profile` or `[inject] profile` in dovy.toml, and the graph of every other profile named checked as well, so a binding missing or ambiguous in one is an error naming it (`errors/inject_profiles.dovy`); `@Init` methods run once their component is built, and one returning a `Result` makes the wiring fallible; `List<any T>` receives every component implementing `T`, ordered by `@Order`, and `Map<String, any T>` each under its `@Named` name or else its type's name; `@Named("name")` names a component and, on a parameter, picks it; a `Lazy<T>` parameter receives a `Lazy` whose first `get()` builds `T` and what it needs that is not built yet ; `wire<T>(with = [...])` replaces the binding of each replacement's type and of every trait it implements, each written so its type shows, as a constructor call or a call with its type argument (`mock<Mailer>()`); and `wireClosing<T>()` gives a `Wired<T>`, `Closeable`, whose `value` is the `T` and whose `close()` runs the `@Destroy` methods of the components built and closes the `Closeable` components and provided values, in reverse order of creation, once, so `use wired = wireClosing<App>()` releases the graph (`run/inject_profiles.dovy`). A plain `wire` closes nothing: the language has no release hook for it to run on. The components, providers and `@Init` methods must be visible where `wire` is called. Conditions are implemented: `when` takes a `Bool` that the compiler computes while wiring, made of literals, the program's constants, `Feature.enabled("name")` (the features of `[features]` with their defaults, `--features` and `--no-default-features`, 12.7), `Target.os()`, `Target.arch()`, `not`, `and`, `or`, `==` and `!=`; a component whose condition is false is left out, a `T?` that wanted it gets `null`, and a `T` that needed it fails the build naming the condition (`run/inject_conditions.dovy`, `errors/inject_conditions.dovy`). `Feature` and `Target` exist only at compile time: in a constant, an annotation's argument or a `comptime` block. The `Request` and `Fiber` scopes are implemented: each such component gets, per wired graph, a slot of instances by scope and a function giving the current scope's instance, built at its first use with what it needs and closed (its `@Destroy` methods, then `close()`) when its scope ends. A request is what `inRequest { ... }` runs, which the HTTP server does around each request (HTTP/1.1, HTTP/2, WebSocket and server-sent events) and the events package around each handler; tasks started inside it belong to it. A fiber's scope is created at its first `Fiber` component and closed when the fiber ends. A component may hold directly only what lives at least as long: `Shared` and `Each` anywhere, `Request` only in `Request`, `Fiber` only in `Fiber`; anything else is a compile error that suggests `Provider<T>`, a value safe to share whose `get()` gives the current instance (`run/inject_scopes.dovy`, `errors/inject_scopes.dovy`). `Lazy<T>` breaks a cycle: a lazy value reaching back to a component still being built gets it once it is built. Not yet: replacements in `with` held in variables, `wire<T>(profile = ...)`, closing what was built when an `@Init` fails, `Lazy<T>` building from a provider that can fail, making a component a `shared class`, and `dovy inject graph`.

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

Status: controllers are implemented with the `web` package, which a file declaring one imports. A `shared class` marked `@Controller("/path")` gets a generated `router()` method that returns an `http.Router`, so `Server(...).serve(api.router())` serves it. Routes come from `@Get`, `@Post`, `@Put`, `@Patch` and `@Delete`. Path parameters bind by name, `@Query` and `@Body` bind as written, and a header binds with `@RequestHeader("name")`, since `Header` is already the name of `http`'s type. Results become responses as listed above, an `Err` of `web.HttpStatus` uses its status, and two routes answering the same requests are a compile error. A controller is a shared component, so `wire<TodoApi>()` builds it with its dependencies, and `Server.serve` and `Listening.serve` take a controller as they take a `Router` (`run/controllers_wire.dovy`). Every controller also gets `openApi()`, an OpenAPI 3.1 document of its routes, served at `/openapi.json` (`run/openapi.dovy`), and `dovy doc --openapi [--out file] [--title t]` writes one document of every controller of the project, with the manifest's version and operation ids made unique. Not yet: `@Cookie`, the constraints of 24.1 on parameters (a body is validated) and middleware.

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

Status: a trait marked `@HttpClient` gets a generated class `<Trait>Client(base, headers)` that implements it, so `let github: any GitHub = GitHubClient("https://api.github.com", headers)` stands for `HttpClient.create`. Each method must return a `Result`. A status of 400 or more is an `Err` with the status and body, and a 404 is `null` for a nullable result. Not yet: `HttpClient.create<T>`, `auth`, retries and timeouts.

The implementation is generated at compile time. Clients honour `@Timeout`, `@Retry` and `@CircuitBreaker` (24.7), and propagate trace context.

### What a service speaks

| Style | How it is declared | Wire format |
|---|---|---|
| REST | `@Controller` classes and `@HttpClient` traits (above) | JSON by default; any format with a derive (24.2): CBOR, MessagePack, XML, form data, chosen by `Content-Type` and `Accept` |
| OpenAPI | Generated from controllers; `import openapi` turns a document into client traits or controller traits to implement (18.8) | OpenAPI 3.1 |
| GraphQL | `@GraphQL` classes and `@GraphQLClient` traits (below) | GraphQL over HTTP, subscriptions over WebSocket |
| gRPC | `import proto`: messages become values, services become traits (below) | Protocol Buffers over HTTP/2, gRPC-Web for browsers |
| Streams | `WebSocket` and server-sent events in `http` (17.5) | As written |

One service may serve all of them from the same components: `Server(...).serve(todos, todoGraph, orderService)`.

### GraphQL

```kotlin dovy
@Derive(GraphQL)
value Todo(id: Int, title: String, done: Bool, authorId: Int)

@GraphQL
@Component
class TodoGraph(repo: any TodoRepo, users: any UserRepo) {
    /// All todos, newest first.
    @Query
    fun todos(done: Bool? = null, @Range(1..200) first: Int = 50): Result<List<Todo>> =
        repo.all(done, first)

    @Mutation
    @Auth(role = "editor")
    fun addTodo(input: NewTodo): Result<Todo> = repo.add(input)

    @Subscription
    fun todoAdded(): Seq<Todo> = repo.added()

    /// A field of `Todo` computed here; the calls of one request are batched.
    @Field(of = Todo)
    @Batch
    fun author(todos: List<Todo>): Result<Map<Int, User>> =
        users.byIds(todos.map { it.authorId })
}

fun main(): Result<Unit> = Server(port = 8080, graphql = "/graphql").serve(wire<TodoGraph>()?)
```

- **The schema comes from the types.** A type with `@Derive(GraphQL)` is an object type, its fields are fields, `T?` is nullable and `T` is non-null, an enum is an enum, a sum type is a union, and a trait implemented by such types is an interface. Inputs are the parameters' types. Documentation comments become descriptions, `@Deprecated` becomes `@deprecated`. The schema is built at compile time; nothing is read by reflection while serving.
- **Root fields** are the methods marked `@Query`, `@Mutation` and `@Subscription`. On a method of a `@GraphQL` class `@Query` declares a query field; on a parameter of a controller it binds a query parameter, as above. A subscription returns a `Seq<T>` and is served over WebSocket (the `graphql-transport-ws` protocol) or server-sent events; the stream ends when the client unsubscribes or the request scope closes.
- **Arguments are validated** by the constraints of 24.1 before the method runs; violations are GraphQL errors with their paths and an `extensions.code`.
- **No N+1 queries.** `@Field(of = T)` adds a computed field to `T`. With `@Batch`, the method receives every parent of one request at that level in one call and returns a map by key, so a list of 50 todos costs one query for their authors.
- **Queries are bounded.** `Server(graphql = ...)` rejects queries deeper or costlier than its limits (`maxDepth`, `maxCost`, each field costing 1 unless `@Cost(n)` says otherwise), supports persisted queries by hash, and turns off introspection in production profiles unless asked.
- **Errors.** An `Err` becomes an entry of `errors` with the field's path, its value `null`; an `Err` of an error implementing `GraphQLError` sets its message and extensions. Other errors are logged and reported as an internal error, without their text.
- **The schema as a file.** `dovy doc --graphql` writes the SDL, and a test can compare it with the committed one, so a breaking change to the schema fails the build.
- **Typed clients.** A trait marked `@GraphQLClient(schema = "api/shop.graphql")` declares operations as methods, each with its query as an annotation; the compiler checks every query against the schema, and the result types against the selected fields:

```kotlin dovy
@GraphQLClient(schema = "api/shop.graphql")
trait Shop {
    @Operation(r"query($id: ID!) { order(id: $id) { id total lines { sku quantity } } }")
    fun order(id: String): Result<Order?>
}
```

Status: a `shared class` marked `@GraphQL` (which imports `graphql`, `json` and `http`) gets `execute(query, variables, operationName)`, `graphqlRouter(path = "/graphql")` serving POST and GET requests, `subscribe(query, ...)` giving a `Seq` of responses (one per event of a subscription, the one response of a query or mutation), and a static `graphqlSchema()`; `graphqlRouter` also serves subscriptions over WebSocket at the same path (`graphql-transport-ws`: `connection_init` and `connection_ack`, `ping` and `pong`, `subscribe` and `complete` by id, `next` per event, close codes 4400, 4401, 4409 and 4429) and over server-sent events at `path/stream` (`next` events, then `complete`). `dovy doc --graphql` writes the schema of every such class (`run/graphql.dovy`). Its `@Query`, `@Mutation` and `@Subscription` methods are the root fields; arguments are read from the query by their types, with the methods' defaults; documents are read with operations, aliases, variables and their defaults, fragments, inline fragments, `@skip` and `@include`; results are written with only the selected fields by compile-time reflection, `__typename` included; a field whose type is `any Trait` is an interface, implemented by every type of the program that implements the trait (reflection's `T.implementations`, 13.5), with the fields they all have; its value is written as the type it is, and `... on` selects in it; an `Err` of `graphql.GraphQLFailure` gives its message and path, any other error "internal error". The schema comes from the types: values and classes are object types (input types `<Name>Input` as arguments), enums are enums, `T?` is nullable, lists are lists, maps are a `JSON` scalar, and an enum whose variants hold one object each is a union (`... on Todo` selects in it). Before anything runs, the operation is checked against the schema: a field the type does not have, an argument the field does not declare or a required one left out, a selection on a leaf or none on an object, and a fragment on a type that can never be there are errors with their paths. Queries deeper than `maxDepth` (15) or selecting more than `maxCost` fields (1000) are refused before running, both arguments of `execute` and `graphqlRouter`. Not yet: `@Derive(GraphQL)` as the only way in (any type is accepted), `of = T` on `@Field` (the parent type is the method's first parameter: `@Field fun shout(todo: Todo, times: Int = 1)`, or with `@Batch` a `List<Todo>` answered by a `Map` from each parent's `@Key` field or `id`, one call per level of a response), constraints on arguments, `@Cost`, persisted queries, descriptions from comments, turning introspection off in production profiles (`__schema` and `__type` are answered from the schema, with `@skip` and `@include` as its directives), and a fragment on an interface inside a field whose type is one of its implementations (it is accepted and selects nothing). A subscription returns a `Seq<T, E>`; an `Err` of its sequence ends it with that error. It only starts the sequence, so in a class with a `var` field it counts as `@ParksLocked` (11.6), as do the generated members that serve it. A trait marked `@GraphQLClient(schema = "file.graphql")` gets a generated class `<Trait>Client(url, headers)`; each method marked `@Operation("...")` posts its operation with the method's parameters as its variables and reads its one root field as the method's result (`run/graphql_client.dovy`). While the program is compiled, `graphql.checkOperation` reads the schema file (any SDL: descriptions, directives, `schema` blocks, interfaces, unions, enums and input types; `extend` is not read yet) and checks each operation: its fields and arguments against the schema, its variables against the method's parameters, and its selection against the result type, which must select every field the type needs, not be null where the schema allows null, and be a list where the schema's field is one (`errors/graphql_client.dovy`).

### gRPC

```kotlin dovy
import proto "proto/orders.proto"

@Component
class Orders(repo: any OrderRepo) : orders.OrderService {
    override fun place(request: orders.PlaceOrder): Result<orders.OrderPlaced> = repo.place(request)
    override fun watch(request: orders.Watch): Seq<orders.OrderEvent> = repo.events(request.customer)
}
```

- `import proto` compiles the `.proto` file at build time: each message is a value type with its binary encoding and its JSON mapping, each enum an enum, each `oneof` a sum type, and each service a trait with one method per call. Unary, server-streaming, client-streaming (`Seq<T>` as a parameter) and bidirectional calls are supported.
- `Server(...).serve(orders)` serves the service over HTTP/2 with deadlines, cancellation, metadata, compression and status codes; gRPC-Web is served on the same port for browsers, and reflection and health checking are on by default.
- `grpc.client<orders.OrderService>(target)` gives a typed client with deadlines, retries (24.7), load balancing over the addresses DNS returns, and trace context.

Status: `import proto` reads proto3 files (and proto2's `optional` and `required`), with the files they import: each message is a value (a class when it contains itself, nested ones named `OuterInner`) with `encode(): Bytes` and `static decode(data)`, written by the `grpc` package's `ProtoWriter` and read by its `ProtoReader` (varints, zigzag, fixed widths, packed and unpacked lists, maps, unknown fields passed over); each enum is an `enum X: Int` with prefixes like `STATUS_` dropped from its variants (`run/proto_messages.dovy`); each oneof is an enum held as `T?`; each service is a trait with its calls, a stream being a `Seq<T, any Error>` in both directions (over HTTP/2 each message is sent as soon as it is pulled and read as soon as it arrives: a server stream may go on without end and stops when the client cancels, and a request of a both-way call may wait for the answer to the one before, the client pulling its requests on a task of their own; over HTTP/1.1, for gRPC-Web, a streaming call is answered whole), a class `<Service>Client(target, metadata, timeout)` calling them on one kept HTTP/2 connection (`close()` closes it; `http.Client(priorKnowledge = true)` speaks HTTP/2 to `http` URLs), and `<service>Router(service)` serving an implementation through `http.Server.serve`, over HTTP/2 in the clear (prior knowledge) or over TLS, with `grpc-status` and `grpc-message` trailers, `grpc-timeout`, and `grpc.GrpcStatus` as the error that carries a status (any other error is `UNKNOWN`; `run/grpc_unary.dovy`). The same routes answer gRPC-Web (`application/grpc-web+proto`, the status in a last frame of the body) over HTTP/1.1, and `grpc.health.v1.Health/Check` answers `SERVING`. Reflection is served by every generated router (`grpc.reflection.v1.ServerReflection` and its `v1alpha` name): `import proto` writes each file's `FileDescriptorProto`, as `protoc` would, into the package's `descriptors()`, so grpcurl lists, describes and calls a Dovy server without its `.proto` files. HTTP/2 responses now carry `trailers`, and `http.sendHttp2` sends a request over HTTP/2 with prior knowledge for `http` URLs. Not yet: compression, the JSON mapping's enum names, the well-known types, gRPC-Web's text encoding, and extensions in reflection.

## 24.6 Databases

### Checked queries

```toml
[sql]
dialect = "postgres"
schema = "migrations/"
```

With a schema declared, every SQL literal passed to `sql` is checked at compile time against the schema built from the migration files: table and column names, the number and types of parameters, and the columns returned against the row type. No database is needed for the check.

Status: in a project with a `migrations/` directory, the schema is built from its `.sql` files in name order (`create table`, `drop table`, and `alter table` adding, dropping or renaming a column or renaming the table), and repositories are checked against it at compile time: each row type's `@Table` must be a table the migrations create and each of its fields a column of it, and each `@Query` may name only tables that exist and their columns (through aliases and `table.column`), with the nearest name suggested. Not yet: SQL literals passed to `sql` functions outside repositories, the types of parameters and columns, and the columns a query returns against its result type. A single file has no migrations and is not checked against a schema.

### Migrations

Migration files live in `migrations/`, named `0001_create_todos.sql`, `0002_add_due_date.sql`, and so on. `db.migrate()?` applies the pending ones, each in a transaction, and records them in the database. `dovy db new <name>`, `dovy db migrate` and `dovy db status` do the same from the command line.

Status: `db.migrate(dir)` and `db.apply(migrations)` are implemented in the `sql` package, recording what they applied in `dovy_migrations`. `dovy db new <name>` writes the next numbered file, `dovy db migrate` checks that the migrations build a schema and applies the pending ones, and `dovy db status` lists each as applied, pending or changed since applied, then the schema's tables; `dovy db queries` lists every repository method with the SQL it runs. Until a driver reaches a database outside the program, the database these commands apply to is a development ledger in `target/db/applied`, holding each applied migration's name and hash, so an applied migration edited afterwards is refused. `dovy db diff [name]` compares the `@Table` types with the schema the migrations build and writes the next migration: a table for a type or `@ManyToMany` link that has none, the columns added, a column renamed when the field says `@Renamed("old")`, and a column no longer mapped as a commented `drop column`, since dropping data is written by hand. Not yet: indexes for relation keys.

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
- A method without `@Query` whose name reads as a query gets its SQL from its name and signature (below).
- Every query can be read before it runs: written in `@Query`, derived from a name, or built from relations (below), and shown by the tools. Nothing is loaded lazily and nothing is written without a call that says so.

Status: implemented in the `sql` package, with a driver trait (`sql.Driver`: `execute` and `query` over SQL text and `SqlValue` parameters) and a driver that holds the database in memory, `sql.memory()`. A `@Repository` trait that extends `sql.Crud<T, K>` or `sql.Repository<T, K>` gets a generated class `<Trait>Impl(db)` that implements it, so `let todos: any TodoRepo = TodoRepoImpl(db)` stands for injection until `wire` is given it. `Crud` adds `find`, `get`, `all`, `insert`, `update`, `save`, `delete`, `count`, `exists`, `insertAll` and `deleteAll`; `@Id(generated = true)` leaves the key to the database and reads the row back after an insert. A column holds a number, `Bool`, `String`, an enum without fields (by its name), a one-field value of one of those, or a nullable of one, and is named like its field. `@Query` shares its name with the query parameter of a route (24.5): one annotation for both. `@Derive(Row)` is not needed: rows are read through reflection over the type's fields. Since the prelude's `@Repository` is an annotation, the trait is written `sql.Repository` rather than imported by name. Not yet: `Paging`, `SqlRepository` and the other kinds, `stream`, `Page`, `Slice` and `Sort`, `@Embedded`,. The drivers are packages of the `db-drivers` group, outside the standard library (17.2): a program depends on the one it uses. `sqlite.open(path)` (or `":memory:"`) calls the system's SQLite through C interop, linked only into programs that import it. `mysql.connect(Config(...))` speaks the MySQL protocol, for MySQL and MariaDB: `caching_sha2_password` (its full exchange over TLS, or without TLS by RSA with the server's key pinned in `serverPublicKey` or fetched when `fetchPublicKey` allows it) and `mysql_native_password`, TLS, statements prepared once and run with the binary protocol, and a `Pool`. The PostgreSQL driver is the `postgres` package: `postgres.connect(Config(...))` or `Config.url("postgres://...")` gives a `sql.Database` over one connection, and `Pool(config, size)` one per fiber through `pool.database()`; `?` parameters are numbered `$1`, `$2`..., a list parameter stands for its items, integers and booleans are sent in the binary format, `db.pipeline([Statement(...), ...])` sends many statements in one write that the server runs as one implicit transaction, and `sql.Driver.returnsKeys` tells `insert` to ask for the key with `returning`. The `mongo` package is the MongoDB driver the document kind will run on: BSON (`Bson`, `Document`, Extended JSON), `Client.connect(Config(...))` or a `Pool`, collections with `insert`, `find<T>`, cursors, updates, deletes, indexes and `aggregate`, sessions with `transaction`, and `watch` for change streams; values map to documents through `json`'s reflection, with the `@Id` field as `_id`. `DocumentRepository` and `@Document` are not generated yet.

### Repository kinds

Repositories form one family, as in Spring Data, with a base every store shares and a kind for each data model. A repository trait extends the kind that matches where its type lives, and gets that store's operations on top of the shared ones:

| Trait | Package | For | Adds |
|---|---|---|---|
| `Repository<T, K>` | `data` | any store | nothing: a marker that allows derived queries and `@Query` |
| `Crud<T, K>` | `data` | any store | `find(id)`, `get(id)`, `all()`, `insert`, `update`, `save`, `delete`, `count()`, `exists(id)`, and their list forms (`insertAll`, `saveAll`, `deleteAll(ids)`) |
| `Paging<T, K>` | `data` | any store | `all(page)`, `all(sort)`, `all(page, sort)` |
| `SqlRepository<T, K>` | `sql` | tables, `@Table` | everything above, plus `upsert`, `lock(id, mode)` (`for update`, `for share`, `skip locked`), batched writes, `refresh`, relations and typed queries (below), and `@Query` in SQL |
| `DocumentRepository<T, K>` | `mongo.docs` (in `db-drivers`) | collections, `@Document` | `patch(id, changes)` for partial updates (`set`, `unset`, `increment`, `push`, `pull` on paths), `findByExample`, typed aggregation pipelines, text search, and `@Query` as a document filter checked against `T` |
| `KeyValueRepository<T, K>` | `kv` | key spaces, `@KeySpace` | `put`, `putIfAbsent`, `compareAndSet`, `expire(id, ttl)`, `scan(prefix)`, and derived queries on the key and declared secondary indexes only |
| `VectorRepository<T, K>` | `vector` | `@Vector(dims, metric)` fields | `nearest(v, k, filter)` and the `Near` operator in names, `findTop10ByEmbeddingNear(v)`, with the distance in the result when asked for |
| `GraphRepository<T, K>` | `graph` | `@Node` and `@Edge` types | `neighbors(id, edge, direction)`, `paths(from, to, edges, maxDepth)`, and `@Query` as a graph pattern checked against the node and edge types |
| `TimeSeriesRepository<T, K>` | `timeseries` | `@Series` types | `append`, `range(from, until)`, `aggregate(window, by)` with downsampling, `latest`, and retention from `@Series(retention = 90.days)` |

```kotlin dovy
@Derive(Row)
@Document("articles")
value Article(@Id id: String, title: String, tags: List<String>, author: Author, views: Int)

@Repository
trait ArticleRepo : DocumentRepository<Article, String> {
    fun findByTagsContaining(tag: String): Result<List<Article>>
    fun findByAuthorNameOrderByViewsDesc(name: String): Result<List<Article>>
}

@Derive(Row)
@Table("places")
value Place(@Id id: Int, name: String, @Vector(dims = 384, metric = Cosine) embedding: List<f32>, location: geo.Point)

@Repository
trait PlaceRepo : SqlRepository<Place, Int>, VectorRepository<Place, Int> {
    fun findTop5ByEmbeddingNear(query: List<f32>): Result<List<Place>>
    fun findByLocationWithin(center: geo.Point, radius: Distance): Result<List<Place>>
}

fun popular(articles: ArticleRepo, id: String): Result<Unit> {
    articles.patch(id, Changes<Article>().increment { it.views })?
    return Ok(())
}
```

- **The type says where it lives.** `@Table`, `@Document`, `@KeySpace`, `@Node`, `@Edge` and `@Series` place a type in a data model, and a repository's kind must match it: a `DocumentRepository` of a `@Table` type is a compile error. A type can carry a vector or geographic field in any model that supports one, so one repository may extend a model's kind and `VectorRepository` together, as `PlaceRepo` does.
- **One name parser, each store's operators.** Derived names are parsed once by `data` into a query that names no store; each kind translates it to its own language and declares the operators it can run. On top of the operators above, documents add paths into nested values and lists (`findByTagsContaining`, `findByAuthorName`), vectors add `Near`, geography adds `Near`, `Within` and `Intersects` on `geo` fields in any model that indexes them, and time series add `Since` and `InLast`. A name the store cannot run is a compile error that names the store and the part: *`findByTitleLike`: a key-value store has no `Like`; declare a secondary index on `title` with `@Indexed`, or use a document collection*.
- **The same results everywhere.** The result types, `NotFound` and `NotUnique`, projections, `Page`, `Sort`, streams, `@Transactional` and the tools (`dovy db queries`, hover) behave alike in every kind. Code written against `Crud<T, K>` runs unchanged on any store; code that needs a store's own operations names its kind, so the dependency shows in the signature.
- **One database, several models.** Dovy's own database (Phase 5) holds every model in one transaction, so repositories of different kinds over it join the same `@Transactional` transaction: an order row, its document and its embedding commit together. Over separate stores, a transaction spans one store, and a call that would span two is a compile error when it is visible, as for `readOnly` below.
- **One trait for Dovy's database.** Over a multi-model database, listing kinds by hand is noise, so the database's package offers `dovydb.Repository<T, K>`: the compiler reads the type's annotations and fields and gives the repository the operations of every model the type uses. A `@Table` type with a `@Vector` field and a `geo.Point` gets the SQL operations, `nearest` and the geographic operators; a `@Document` type gets the document ones. Each type still has its own repository, since a repository is the access path to one aggregate; what it can do follows the type, and changing the type (adding an embedding) adds the operations without touching the trait. The specific kinds remain for other stores, and for code that wants its signature to say exactly which operations it depends on.

```kotlin dovy
@Repository
trait PlaceStore : dovydb.Repository<Place, Int> {
    fun findTop5ByEmbeddingNearAndNameContaining(query: List<f32>, part: String): Result<List<Place>>
}
```
- **Open to other stores.** A store is supported by implementing `data.Store` and the kind's trait for its driver; a third-party package (Cassandra, Elasticsearch, Redis) adds its own kind the same way, reusing `data`'s name parser, results and checks.

### Queries from method names

A method of a `@Repository` trait with no `@Query` is a query when its name reads as one. The compiler parses the name against the fields of the row type, writes the SQL for the project's dialect, and checks it against the schema like any other query (above).

```kotlin dovy
@Derive(Row)
@Table("products")
value Product(@Id id: Int, code: String, name: String, price: Decimal, stock: Int,
              category: String, active: Bool, createdAt: Instant)

@Repository
trait ProductRepo : Crud<Product, Int> {
    fun findById(id: Int): Result<Product?>                    // null when there is no row
    fun getById(id: Int): Result<Product>                      // Err(NotFound) when there is no row
    fun findOneByCode(code: String): Result<Product?>          // Err(NotUnique) when two rows match
    fun findByCode(code: String): Result<Product?>
    fun findByCategoryAndActiveTrue(category: String): Result<List<Product>>
    fun findByPriceBetweenOrderByPriceDesc(lo: Decimal, hi: Decimal): Result<List<Product>>
    fun findTop10ByCategoryOrderByCreatedAtDesc(category: String): Result<List<Product>>
    fun findByNameContainingIgnoreCase(part: String, page: Page): Result<Slice<Product>>
    fun streamByActiveTrue(): Seq<Product, DbError>
    fun countByStockLessThan(n: Int): Result<Int>
    fun existsByCode(code: String): Result<Bool>
    fun deleteByActiveFalseAndCreatedAtBefore(time: Instant): Result<Int>
    fun findByCategoryIn(categories: List<String>): Result<List<ProductSummary>>   // a projection
}

@Derive(Row)
value ProductSummary(id: Int, name: String, price: Decimal)
```

**The name.** A name is a verb, an optional limit, `By`, conditions, and an optional order:

| Part | Forms |
|---|---|
| Verb | `find`, `get`, `read`, `query`, `stream`, `count`, `exists`, `delete` (also `remove`) |
| Limit | `One`, `First`, `FirstN`, `TopN` (N a number), `Distinct`; none means every matching row |
| Condition | a field in UpperCamelCase, then an operator; conditions are joined by `And` and `Or`, and `And` binds tighter |
| Order | `OrderBy` then fields, each with `Asc` (the default) or `Desc`: `OrderByCategoryAscPriceDesc` |

`findAll()`, `countAll()` and `deleteAll()` take no condition. A field of a nested `@Embedded` value is reached with its path, `findByAddressCity` for `address.city`; joins across tables are written with `@Query`.

**Operators.** Each takes the parameters shown, in order, with the field's type unless said otherwise:

| Operator | SQL | Parameters |
|---|---|---|
| none, `Is`, `Equals` | `= ?` | 1 |
| `Not` | `<> ?` | 1 |
| `LessThan`, `LessThanEqual`, `GreaterThan`, `GreaterThanEqual` | `<`, `<=`, `>`, `>=` | 1 |
| `Before`, `After` | `<`, `>` on a time | 1 |
| `Between` | `between ? and ?` | 2 |
| `In`, `NotIn` | `in (...)`, `not in (...)` | 1, a `List` or `Set` of the field's type |
| `Like`, `NotLike` | `like ?`, `not like ?`, the pattern as given | 1 `String` |
| `StartingWith`, `EndingWith`, `Containing`, `NotContaining` | `like` with `%` added and the argument's `%` and `_` escaped | 1 `String` |
| `IsNull`, `IsNotNull` | `is null`, `is not null` | 0, on a nullable field |
| `True`, `False` | `= true`, `= false` | 0, on a `Bool` field |
| `IgnoreCase` after another operator, or `AllIgnoreCase` at the end | compares with `lower(...)` on both sides | none added |

Parameters bind by position to the operators that take them. A parameter may also be named after the field it binds, in any order, when every parameter is named that way.

**The result type** says how many rows are wanted, and is checked against the verb:

| Result | Meaning |
|---|---|
| `Result<T?>` | `find`, `read`, `query`, `findOne`: at most one row; two or more is `Err(NotUnique)`, never a silent first row. `findFirst` takes the first by the order given and never fails for more |
| `Result<T>` | `get`: exactly one row; none is `Err(NotFound)`, two or more `Err(NotUnique)` |
| `Result<List<T>>`, `Result<Set<T>>` | every matching row, limited by `TopN`/`FirstN` |
| `Seq<T, DbError>` | `stream`: rows read as they are consumed, inside the caller's transaction or a read-only one of its own; the one stream type of [28.6](28-collections-and-streams.md#286-sequences-lazy-pull-based-streams), with the database error in its type |
| `Result<Slice<T>>`, `Result<PageOf<T>>` | with a trailing `page: Page` parameter: `Slice` knows whether more follow, `PageOf` also runs the count |
| `Result<Int>` | `count`, and `delete`, which returns the number of rows removed |
| `Result<Bool>` | `exists` |

`T` is the row type, or a projection: any `@Derive(Row)` value whose fields are fields of the row type, by name and type. A projection selects only its columns. A trailing `sort: Sort` parameter adds an order at run time, checked against the row type's fields when the `Sort` is built from field references (`Sort.by(Product::price.desc())`).

**Errors at compile time.** A name that does not parse, a field the row type does not have, a parameter missing or of the wrong type, a result the verb cannot produce, or a `delete` outside a mutating repository is an error that names the part at fault and suggests the nearest field: *`findByCdoe`: `Product` has no field `cdoe`; did you mean `code`?*. When a field's name ends like another (`createdAt` and `createdAtDay`), the longest field that matches wins, and the method can be renamed with `@Query` if neither reading is meant. A name that does not start with a verb is not a query, and a method without `@Query` and without a query name is an error, so a repository never has a method the compiler cannot implement.

**Seeing the SQL.** The derived SQL is part of the program's interface, not hidden: hovering the method in the editor shows it (18.5), `dovy db queries` lists every repository method with its SQL and the plan's indexes when a database is reachable, and `@Query` can always replace a derived method without changing its callers. Derived queries are written at compile time and prepared once per connection, so they cost the same as a written `@Query`.

Status: the name parser and the relational kind are implemented in the `sql` package, for every verb, limit, operator and order above; the parameters are checked against the fields' types, the result type against the verb, a projection's fields against the row type, and a field the row type lacks is reported with the nearest one. `findAll`, `countAll` and `deleteAll` take no condition. `Paging<T, K>` adds `page(page)`, `pageSorted(page, sort)` and `allSorted(sort)`, named apart since Dovy has no overloading; a derived query takes a trailing `page: Page` for a `Slice<T>` or `PageOf<T>` result, and a trailing `sort: Sort` (`Sort.by("price").desc().thenBy("id")`), whose fields are checked against the row type's when the query runs; `stream` returns a `sql.RowStream<T>` whose `next()` gives a `Result<T?, DbError>`, reading rows in batches of 100, until `Seq` arrives. The document kind's `@Query` takes a MongoDB filter in JSON, `:name` standing for the method's parameter `name` (`@Query("{ \"views\": { \"\$gte\": :min } }")`, with `\$` since `$` starts an interpolation in a string): at compile time every field path is checked against the document type, nested values and lists included, every operator against MongoDB's (`$eq` to `$lte`, `$in`, `$nin`, `$all`, `$exists`, `$type`, `$regex`, `$size`, `$not`, `$elemMatch`, `$mod`, and `$and`, `$or`, `$nor` between filters), every parameter against the field it is compared with (a list for `$in`), and every parameter must be used; the filter becomes code that builds the document, values going in as BSON, and the result type says whether the method lists, finds one, counts or tests existence (`errors/document_queries.dovy`). The shared `data` package holds `Repository`, `Crud` and `Paging`, `Page`, `Slice`, `PageOf`, `SortOrder` and `Sort`, which `sql` exports as its own (`sql.Crud` is `data.Crud`), and the compiler reads derived names with one parser for every kind (verbs, `Distinct`, `First`/`Top`, conditions with their operators, `IgnoreCase`, `And`/`Or`, `OrderBy`), each kind then writing its own query and refusing the operators its store has not. Not yet: parameters named after fields in any order, and `data.Store` for the kinds over other stores. The document, key-value, vector, graph and time-series kinds come with the data-model modules of Dovy's database in Phase 5, each over that database first and over other stores through `data.Store`.

### Relations and object mapping

Dovy's object mapping maps rows to values, relations to fields and changes to updates, like an ORM. It keeps an ORM's convenience and removes its three classic surprises: a query hidden behind a field read, N+1 queries, and writes nobody asked for.

```kotlin dovy
@Derive(Row)
@Table("customers")
value Customer(
    @Id id: Int,
    name: String,
    @Embedded address: Address,
    @HasMany(by = "customerId") orders: Rel<List<Order>>,
    @HasOne(by = "customerId") profile: Rel<Profile?>,
)

@Derive(Row)
@Table("orders")
value Order(
    @Id id: Int,
    customerId: Int,
    total: Decimal,
    placedAt: Instant,
    @Version version: Int,
    @BelongsTo(by = "customerId") customer: Rel<Customer>,
    @HasMany(by = "orderId", owned = true) lines: Rel<List<OrderLine>>,
)

@Repository
trait CustomerRepo : Crud<Customer, Int> {
    @Load("orders.lines", "profile")
    fun getWithOrdersById(id: Int): Result<Customer>
}

fun invoiceTotal(@Loaded("orders") c: Customer): Decimal =
    c.orders.sumOf { it.total }
```

**Relations.** `@HasMany`, `@HasOne`, `@BelongsTo` and `@ManyToMany(through = "table")` declare a relation by its foreign key; the compiler checks the key against the schema (24.6) and the related type's `@Table`. A relation field has the type `Rel<T>`: the related rows, or nothing loaded yet. `@Embedded` maps a value's fields to columns of the same table, prefixed by the field's name.

**Loading is in the type.** Whether a relation is loaded is known at compile time, as a fact on the value's type (13.6). A value read by a method with `@Load("orders.lines")`, by `repo.load(c, "orders")`, or by a query that names the relation, has a type that records the loaded paths (shown as `Customer[orders.lines, profile]` in messages and the editor). Reading a loaded relation gives the value itself: `c.orders` is a `List<Order>`. Reading one that is not loaded is a compile error, never a hidden query: *`orders` is not loaded here: add `@Load("orders")` to `findById`, or call `customers.load(c, "orders")`*. A parameter asks for what it reads with `@Loaded("orders")`, so the requirement shows in the signature and is checked at each call. Loading never runs one query per row: each level of a path is one query with `where key in (...)`, so `orders.lines` for 500 customers is three queries, whatever the data. The loaded paths flow through `let`, `if`, `match` and collections like a narrowed nullable type does (2.9), and `copy` keeps them.

**Writing.** Values are immutable, so a change is a new value: `customers.save(c.copy(name = "Ada"))`. A value read from the database carries a snapshot of the columns it was read with, and `save` updates only the columns that differ, and only when something differs; a value never read (no snapshot) is inserted. A `@Version` field makes the update optimistic: it adds `where version = ?`, increments the field, and returns `Err(Conflict)` when another writer got there first. A relation with `owned = true` is part of its parent's aggregate: `save` inserts, updates and deletes its rows to match the list, and `delete` removes them first. A relation without `owned` is never written through its parent; it is saved by its own repository. Nothing is flushed at the end of a transaction: what is written is exactly what `save`, `insert`, `update` and `delete` were called with.

**Typed queries.** For queries that a name cannot express, `query<T>()` builds one from lambdas, checked like the rest:

```kotlin dovy
let big = customers.query()
    .filter { it.address.city == city and it.orders.any { o -> o.total > limit } }
    .orderBy { it.name }
    .load("orders")
    .limit(50)
    .list()?
```

The lambdas are not run: the compiler reads them at compile time (13.5) and writes the SQL, turning a relation into a join or an `exists`, so `it.orders.any { ... }` becomes `exists (select 1 from orders ...)`. Only fields, relations, comparisons, `and`, `or`, `not`, arithmetic, string matching, `in`, `any`, `all`, `count` and the values captured from the surrounding code are allowed inside; calling another function is a compile error that names it. Captured values become parameters, never text in the SQL.

**Alternatives.** A closed set of row kinds is an enum (5.8), as in the rest of Dovy: `@Table("payments") @Discriminator("kind") enum Payment { Card(...), Transfer(...), Cash }` maps to one table, with a discriminator column holding the variant's name (or its `@DiscriminatorValue`) and the columns of every variant, nullable where a variant lacks them. A `match` over the loaded rows is exhaustive as usual. A class hierarchy with `@Table` on each class maps to one table per class, joined by the parent's key.

**The schema follows the model.** `dovy db diff` compares the mapped types with the schema built from `migrations/` and writes the next migration file for what changed (a new field, a new relation's key and index, a renamed field when `@Renamed("old")` says so); the build reports a model that the migrations do not match. The SQL of every relation load, `save` and typed query is listed by `dovy db queries` and shown on hover, like derived queries.

Status: relations are implemented for the relational kind: `@HasMany`, `@HasOne` and `@BelongsTo` on `sql.Rel<T>` fields, checked at compile time (the field's type against the kind, the related type's `@Table`, the key named by `by` against the side that holds it, and the `@Id` the key points at); `@Load` paths on repository methods, checked against the relations with the known ones listed, and `repo.load(x, path)` on `Crud` repositories; each level of a path is one `where key in (?)` query. `@Version` makes `update` compare and bump the version, returning `Conflict` when the row changed. Loading is a fact on the type where the compiler follows the value: the result of a repository method carries its `@Load` paths, `repo.load(x, "orders")` adds one to `x`'s, a parameter marked `@Loaded("orders")` has its paths, and `let`, `?` and `for` over the rows keep them, `orders.lines` giving each order its `lines`; there a loaded relation reads as its rows (`c.orders` is a `List<Order>`, `c.profile` a `Profile?`), reading the rows of one that is not loaded is a compile error, and `.value` on a loaded one is an error that says to drop it (`errors/loaded_relations.dovy`). A value whose loading is not followed (a lambda's parameter, an element read by index, a field, another function's result) keeps `Rel<T>`, read with `.value`, which fails at run time naming `@Load` when it was not loaded; `@Loaded("orders")` on a parameter is required, at compile time, of a function that reads `p.orders.value`. `@ManyToMany(through = "links")` reads the link table's `by` and `to` columns (by default `<row>Id` and `<related>Id`) in one query and the related rows in a second, both ways and nested in paths; `@Embedded` stores a value's fields as columns named after the field then the value's field (`address.city` is `addressCity`), read, written and queried by that name (`findByAddressCity`) (`run/object_mapping.dovy`). `owned = true` on `@HasMany` and `@HasOne` makes the related rows part of the aggregate: `insert`, `update` and `save` write the rows of each loaded owned relation under the parent's key (whatever key the rows were given), insert the new ones, update the others and delete the rows no longer listed, nested owned relations first; a relation that was not loaded is left as it is; `delete` and `deleteAll` delete the owned rows, deepest first, before the parent; owned rows need an `@Id`, and `owned` on `@BelongsTo` or `@ManyToMany` is an error (`run/owned_aggregates.dovy`). Typed queries: `repo.query()` gives a `sql.Query<T>` with `filter`, `orderBy`, `orderByDescending`, `load`, `limit`, `offset`, `list`, `first`, `count` and `exists`; a lambda written where `sql.Where<T>` or `sql.Column<T>` is expected is checked over a `T`, never run, and read by the compiler into SQL: fields and `@Embedded` paths become columns, comparisons, `and`, `or`, `not`, arithmetic, `== null`, `contains`, `startsWith` and `endsWith` (as `like` with the text escaped), `lower`, `upper` and `list.contains(it.x)` (as `in`) their SQL, `it.orders.value.any { o -> ... }` and `all` on a `@HasMany` or `@HasOne` relation an `exists` (or `not exists`) over the related rows joined by the relation's key, columns qualified by their table, and every part that does not read the row a parameter evaluated where the query is built; anything else is an error naming it (`run/typed_queries.dovy`, the same output against PostgreSQL 16). The in-memory driver reads `exists (select ...)` with the enclosing row in scope, and `table.column`. Not yet: snapshots for partial updates, alternatives, `count` of a relation inside a typed query, and `@BelongsTo` there.

### Versions, timestamps and lifecycle

The object mapping takes the features that every major ORM converged on, each in the form that fits immutable values and code that can be read: nothing happens behind the program's back, and what a write does is written in the type.

```kotlin dovy
@Table("accounts")
@SoftDelete                                       // delete marks the row; reads skip it
value Account(
    @Id(generated = true) id: Int,
    @TenantId tenant: String,                     // every query is scoped to the current tenant
    owner: String,
    balance: Decimal,
    @Version version: Int = 0,                    // optimistic locking
    @CreatedAt createdAt: Instant = Instant(0),   // set once, by `insert`
    @UpdatedAt updatedAt: Instant = Instant(0),   // set by every write
    @CreatedBy createdBy: String? = null,         // the auditor in context
    @UpdatedBy updatedBy: String? = null,
    @DeletedAt deletedAt: Instant? = null,        // when `delete` marked it
) {
    @BeforeWrite
    internal fun normalized(): Account = self.copy(owner = owner.trim())
}
```

**`@Version`: optimistic locking.** A field `@Version` of type `Int` makes every write of the row conditional on the version it was read with, as JPA's `@Version`, Entity Framework's concurrency tokens, Rails' `lock_version`, Ecto's `optimistic_lock` and GORM's `optimisticlock` do:

- `insert` writes the version given (0 by default). `update(x)` adds `where version = ?` with `x`'s version and sets it one higher; when no row matches, it returns `Err(Conflict)` if the row still exists (another writer changed it since it was read) and `Err(NotFound)` if it does not. `save(x)` does the same for a row that exists, and returns the row as written, with its new version, so a value saved twice in a row needs no read in between.
- `remove(x)` deletes the row `x` was read as: `where id = ? and version = ?`, `Err(Conflict)` when it changed since. `delete(id)` stays unconditional, since it has no version to compare.
- Owned rows (`owned = true`) are part of their parent's aggregate, so writing an aggregate bumps the parent's version whatever changed inside it: two writers changing different lines of one order conflict, as an aggregate requires.
- Bulk writes through a typed query (`query().filter { ... }.set { ... }.update()`, below) bump the version of every row they change, so a value read before them is refused afterwards.
- At most one field is `@Version`; it is an `Int`, not the `@Id`, and not inside an `@Embedded` value. Anything else is a compile error naming the field.
- A conflict is an ordinary error value: `@Transactional @Retry(on = ["Conflict"])` retries the whole transaction, re-reading the row, and `test.conflict(db)` in tests (24.10) makes the next writes through the database conflict, so the handling code is tested.

**Timestamps and auditing.** `@CreatedAt` and `@UpdatedAt` on `Instant` fields, as in Spring Data's auditing, Hibernate's `@CreationTimestamp`, Django's `auto_now_add` and `auto_now`, Rails' and Ecto's timestamps and GORM's `CreatedAt`/`UpdatedAt`: `insert` sets both, every update sets `@UpdatedAt` and never writes `@CreatedAt`, and the row returned by `insert` and `save` carries the values written. `@CreatedBy` and `@UpdatedBy` (a `String`, or nullable) take the auditor of the database (`db.asAuditor(user) { ... }`, a context value set for a request, for instance from its authenticated user, 24.5, and seen by the tasks it starts). The time is the clock in context (a `TestClock` in tests), so a test can assert the exact stamps.

**Lifecycle hooks.** An `internal` (or `pub`) method of the row type marked `@BeforeInsert`, `@BeforeUpdate` or `@BeforeWrite` (both) takes no parameter and returns the row to write, `T` or `Result<T>`: the repository writes what it returns, and an `Err` stops the write. They replace JPA's `@PrePersist`/`@PreUpdate`, Rails' `before_save`, GORM's `BeforeSave` and Django's `pre_save` signal, without their mutation: the hook gives a new value, so the caller's value never changes under it. Since values check their constraints when they are made (24.1), a row that breaks one never reaches the database, which is what Ecto's changesets and Rails' validations add to those ORMs. After a write, events are the hook (24.9): a repository whose type is marked `@Events` publishes `Inserted<T>`, `Updated<T>` and `Deleted<T>` after the transaction commits, as Spring Data's `@DomainEvents` and Django's `post_save` do, never inside it.

### Soft deletes, tenants and filters

**Soft delete.** `@SoftDelete` on a type, with one field marked `@DeletedAt` (an `Instant?`), makes `delete`, `deleteAll`, `remove` and derived `delete...By` queries set that field to the current time instead of removing the row, and every read the repository generates (`find`, `get`, `all`, `count`, `exists`, derived queries, relation loads and typed queries) skips the rows that have it, as Hibernate's `@SoftDelete`, GORM's `DeletedAt`, Rails' `discard` and Entity Framework's query filters do. A soft-deleted type's repository also gets `restore(id)`, which clears the mark, `purge(id)`, which removes the row for good, and `allDeleted()`. A relation load skips soft-deleted children, while a parent named by `@BelongsTo` is loaded even once deleted, since the child's row still names it. An `@Query` runs exactly the SQL written, so it sees deleted rows unless its SQL says otherwise.

**Tenants.** A field marked `@TenantId` holds the tenant a row belongs to, as Hibernate's `@TenantId` and Entity Framework's tenant filters do. The tenant comes from the database's context, `db.forTenant(t) { ... }`: `insert` writes it into the row (whatever the value held), and every read, update and delete the repository generates is limited to it, so code cannot read or change another tenant's rows by mistake. A write or read of a tenant-scoped type with no tenant in context is `Err(Driver)` naming `forTenant`, never every tenant's rows. Like soft deletes, the filter applies to generated SQL; an `@Query` must name the tenant itself, and `dovy db queries` marks the `@Query` methods of a tenant-scoped type that do not.

**Named filters.** `@Filter("active", "status <> 'closed'")` on a type declares a condition every generated read adds, as Entity Framework 10's named query filters and Hibernate's `@Filter`; `db.without("active") { ... }` reads without it, in its fiber and the tasks it starts; typed queries add the condition too, and writes never do. A type has one named filter while annotations do not repeat. The condition is written into the SQL as it is, so checking it against the schema like an `@Query` is still to come.

### Bulk writes, aggregates and keyset pages

**Bulk writes.** A typed query writes every row it selects in one statement, as Entity Framework's `ExecuteUpdate`/`ExecuteDelete`, Django's `update()` and jOOQ's `update` do: `query().filter { it.stock == 0 }.delete()` and `query().filter { it.price > limit }.set { it.price }.to { it.price * 2 }.set { it.active }.to { false }.update()` give the number of rows changed. The column and the value are read by the compiler like `filter`'s: `set` names a field, and `to` gives an expression over the row or a value from outside, a parameter. The filters of the type apply (soft deletes, tenants), `@Version` is bumped and `@UpdatedAt` set, and `delete` on a soft-deleted type marks the rows.

**Aggregates.** `count()` and `exists()` are joined by `sum`, `avg`, `min` and `max` over a column, as Django's `aggregate`, Prisma's `aggregate` and SQLAlchemy's `func` do: `orders.query().filter { it.customerId == id }.sum { it.total }` is `select sum(total) ...`, giving a `Result<f64?>` (null over no rows; `sumInt` and `minInt`/`maxInt` give an `Int?` for whole numbers). Grouping is `groupBy { it.category }.count()` giving `Result<Map<K, Int>>`, and `groupBy { ... }.sum { ... }` a `Map<K, f64>`.

**Keyset pages.** `Page` reads by offset, which grows slower with each page and shifts when rows are added. A typed query ordered by a unique key reads by position instead, as Spring Data's `ScrollPosition`, Prisma's cursors and jOOQ's `seek` do: `query().orderBy { it.id }.after { lastId }.limit(50).list()` adds `where id > ?`, and a `Window<T>` (`scroll(size, after)`) gives the rows with the position of the next window.

### Converters, encrypted columns, history and caching

**Converters.** A field of a type the drivers do not know is stored through a converter, as JPA's `AttributeConverter`, Entity Framework's value converters, SQLAlchemy's `TypeDecorator`, Exposed's column types and Diesel's `ToSql`/`FromSql` do: a type that implements `sql.ColumnType` (`toColumn(): SqlValue` and `static fromColumn(v: SqlValue): Result<Self, DbError>`) is stored as the column `toColumn` gives, and read back by `fromColumn`, wherever the type appears: in a row, in a derived query's parameter, in a typed query. `@AsJson` on a field stores any value `json` can write as JSON text, and `@Separated(",")` a `List<String>` as one text, its items joined. A converter is chosen at compile time from the field's type and annotations, so it costs one call per value.

```kotlin dovy
value Money(cents: Int, currency: String) : sql.ColumnType {
    fun toColumn(): SqlValue = SqlValue.Text("$cents $currency")
    static fun fromColumn(v: SqlValue): Result<Money, DbError> {
        let text: String = sql.fromValue(v, "price")?
        let parts = text.split(" ")
        let cents = parts[0].toInt() ?? return Err(DbError(DbErrorKind.Mapping, "not an amount: $text"))
        return Ok(Money(cents, parts[1]))
    }
}

@Table("people")
value Person(@Id id: Int, price: Money, @AsJson prefs: Prefs, @Separated(";") tags: List<String>)
```

**Encrypted columns.** `@Encrypted` on a `String` field stores it encrypted with AES-256-GCM, as Rails' `encrypts` does: writes seal, reads open, and the column never holds the clear text. The key is given once, at start-up, with `sql.encryptWith(key, previous)` (32 bytes, typically the secret `sql.encryption.key` of the configuration, 24.3); the first key seals, and every key opens, so keys rotate by putting the new one first and the old ones in `previous`. A sealed value is the text `enc:` and the nonce and ciphertext in base64; text not sealed is read as it is, so a column can be encrypted row by row. By default the nonce is random, so two equal values are stored differently, and a derived query on the field is a compile error that says to make it deterministic. `@Encrypted(deterministic = true)` derives the nonce from the value with HMAC-SHA256 under a key of its own, as Rails derives its deterministic IV, so equal values are stored equal, and derived queries compare the field for equality (`findByEmail`, `Not`, `In`), their parameters sealed by the generated code; any other comparison (`Containing`, `IgnoreCase`, an order) is a compile error, since the ciphertext cannot answer it. Typed queries follow the same rule: `it.email == x`, `!=`, `equals` and `list.contains(it.email)` compare the sealed value, the parameter sealed by the generated code, and any other use of the field in a lambda, or any use of a randomly sealed one, is a compile error.

**History.** `@History` on a type keeps every version of its rows, as Hibernate Envers' `@Audited` and SQL:2011 system-versioned tables in Entity Framework do: the table `<table>_history` (made by a migration like any table) has the row's columns and `validFrom`, `validTo` and `changedBy`. Every write to the table through the database, whichever method made it (`insert`, `save`, `delete`, derived deletes, typed `update()` and `delete()`, `restore`), closes the open version of each row it touches and, unless the row was deleted, writes its new version with the auditor (`db.asAuditor`), in the same transaction (one of its own outside a transaction). The repository gets `history(id)`, every version of one row as `sql.Version<T>` (`row`, `validFrom`, `validTo`, null while it holds, `changedBy`), and `asOf(time)`, a typed query over the rows as they were at that time, which takes `filter`, `orderBy` and the rest, and refuses `update` and `delete`.

On a database that keeps row versions itself (Dovy-DB, whose driver says so with `keepsVersions()`), `@History` writes no copies and needs no `<table>_history`: the first write or read of the table runs `alter table <table> set history = on`, which makes the engine keep every version of the table's rows through flushes and merges, with each commit's wall-clock time (Dovy-DB's history, db/docs/history.md), and `history(id)` and `asOf(time)` read them with `for system_time all`, so they are exact to the commit, and no write the database sees can skip them, even one made by another program. The auditor (`db.asAuditor`) goes with the commit: the repository sets `dovy.changed_by` in the transaction that writes, and the engine keeps it beside the commit's time, so `changedBy` reads as on any database; a write by a program that names no writer has a null `changedBy`.

**Caching.** `@CachedRows(ttl = 5min)` on a type keeps the rows `find`, `get` and `exists` read by key in the database's cache for `ttl`, as Hibernate's second-level cache does, and `@CachedRows(queries = true)` every read of the table alone (Hibernate's query cache). Any write to the table through the database drops what the cache holds of it, and again when the transaction it ran in ends; a read inside a transaction is never cached, so a rolled-back write is never served. A write the database does not see (another program) is seen once `ttl` has passed. `@CachedRows(store = "name")` keeps the rows in the `cache.CacheStore` registered under that name (`cache.useStore`, a Dovy-Cache cluster through `dovycache.cacheStore(client)`), shared by every process of the service: a write moves the table to a new generation in the store, so every process stops reading the rows kept under the old one, which expire. Until a store is registered under the name, the database's own cache is used.

**Read replicas.** `sql.routed(primary, replicas, stickiness = 1s)` is a `Database` that sends reads outside a transaction to a replica, in turn, and `readOnly` transactions (24.6) to one replica from `begin` to `commit`, and everything else to the primary, as Django's database routers, Rails' `connects_to` and Prisma's read replicas do. A read within `stickiness` of a write through the database reads the primary, so a client sees its own writes.

**Composite and natural keys.** `@Id` on an `@Embedded` value makes the key composite, as JPA's `@EmbeddedId` and Diesel's composite keys do: `Crud<T, K>`'s `K` is that value. A relation to or from such a row names, in `by`, an `@Embedded` field of the key's type on the side holding the other's key: `@HasMany(by = "line") notes: Rel<List<LineNote>>` on the line, `@Embedded line: LineKey` on the note. `@NaturalId` marks a unique business key besides the generated one, as Hibernate's `@NaturalId`: the repository gets `getByNaturalId` and `findByNaturalId`, cached with the row when the type is `@CachedRows`.

**Compared with the ORMs it learns from.**

| Feature | Where it comes from | In Dovy |
|---|---|---|
| Optimistic locking | JPA `@Version`, EF concurrency tokens, Rails `lock_version`, Ecto, GORM | `@Version`, `Conflict`, `remove(x)` |
| Pessimistic locking | JPA `LockModeType`, `select for update` | `lock(id, mode)` on `SqlRepository` |
| Auditing | Spring Data `@CreatedDate`..., Hibernate timestamps, Django `auto_now`, Rails timestamps | `@CreatedAt`, `@UpdatedAt`, `@CreatedBy`, `@UpdatedBy` |
| Lifecycle callbacks | JPA `@PrePersist`, Rails callbacks, GORM hooks, Django signals | `@BeforeInsert`, `@BeforeUpdate`, `@BeforeWrite`, events after commit |
| Validation before writing | Ecto changesets, Rails validations, Django `full_clean` | constraints checked when a value is made (24.1) |
| Soft delete | Hibernate `@SoftDelete`, GORM `DeletedAt`, Rails `discard` | `@SoftDelete`, `restore`, `purge` |
| Multi-tenancy | Hibernate `@TenantId`, EF query filters | `@TenantId`, `db.forTenant` |
| Global filters | EF named query filters, Hibernate `@Filter`, Rails `default_scope` | `@Filter`, `without` |
| Bulk update and delete | EF `ExecuteUpdate`, Django `update()`, jOOQ | `query()...set { }.to { }.update()`, `delete()` |
| Aggregates and grouping | Django `aggregate`/`annotate`, Prisma `groupBy` | `sum`, `avg`, `min`, `max`, `groupBy` |
| Keyset pagination | Spring Data `ScrollPosition`, Prisma cursors, jOOQ `seek` | `after`, `scroll`, `Window<T>` |
| Typed query builder | jOOQ, Exposed DSL, SQLAlchemy Core, Diesel, LINQ | lambdas compiled to SQL (`query()`) |
| Compile-time checked SQL | Diesel, sqlx, jOOQ codegen | `@Query` checked against `migrations/` |
| Derived queries | Spring Data | method names, one parser for every store |
| Loading plans, no N+1 | JPA entity graphs, Prisma `include`, Ecto `preload` | `@Load`, `load`, loading in the type |
| Cascades, orphan removal | JPA `cascade`/`orphanRemoval`, Prisma nested writes | `owned = true` |
| Embedded values | JPA `@Embeddable`, EF complex types | `@Embedded` |
| Inheritance | JPA single table / joined | enums with `@Discriminator`, classes |
| Converters | JPA `AttributeConverter`, EF value converters | `sql.ColumnType`, `@AsJson`, `@Separated` |
| Encrypted columns | Rails `encrypts` | `@Encrypted`, deterministic or not |
| History | Hibernate Envers, EF temporal tables | `@History`, `history`, `asOf` |
| Second-level cache | Hibernate L2 cache and query cache | `@CachedRows` on a type |
| Read replicas | Django routers, Rails `connects_to`, Prisma replicas | `sql.routed` |
| Migrations from the model | Django `makemigrations`, EF migrations, Prisma migrate | `dovy db diff` |
| Projections, DTOs | Spring Data projections, MapStruct | projections (above), `@Mapper` (24.11) |
| Lazy loading | Hibernate proxies, EF lazy loading, Django | left out on purpose: a hidden query behind a field read |

Status (2026-12-16): implemented for the relational kind, in both compilers: `@Version` (checked: one field, an `Int`, not the key, not embedded; `save` returns the row with its new version; `remove(x)` refuses a stale row with `Conflict`), `@CreatedAt`, `@UpdatedAt`, `@CreatedBy` and `@UpdatedBy` (from the clock in context and `db.asAuditor`), `@BeforeInsert`, `@BeforeUpdate` and `@BeforeWrite`, `@SoftDelete` with `@DeletedAt` (`delete`, `deleteAll`, `remove` and derived deletes mark the row; `find`, `get`, `all`, `count`, `exists`, derived queries and typed queries skip it; `restore`, `purge`, `allDeleted`), `@TenantId` with `db.forTenant`, and in typed queries `delete()`, `set { ... }.to { ... }` with `update()` (bumping `@Version`, setting `@UpdatedAt`, marking soft-deleted rows), `sum`, `avg`, `min`, `max` and `after` (`run/orm_features.dovy`, `errors/orm_features.dovy`); converters (`sql.ColumnType`, `@AsJson`, `@Separated`) and `@Encrypted`, random or deterministic, with derived queries sealing their parameters and refusing what the ciphertext cannot answer (`run/orm_storage.dovy`, `errors/orm_features.dovy`); `@History` with `history` and `asOf` (`run/orm_history.dovy`); `@CachedRows` and `sql.routed` (`run/orm_cache.dovy`). Typed queries compare `@Encrypted` fields sealed (`run/orm_storage.dovy`); `@History` reads Dovy-DB's own row versions (`alter table ... set history = on`, `for system_time`; db/stress `ormversions_test.dovy`); `@CachedRows(store = ...)` keeps rows in a shared `cache.CacheStore` such as Dovy-Cache (`run/orm_cache.dovy`). Relation loads skip soft-deleted children (`@HasMany`, `@HasOne`, `@ManyToMany`) and load a soft-deleted parent named by `@BelongsTo` (`run/orm_soft_relations.dovy`). `scroll(size, after)` gives a `Window<T>` (`rows`, `next`, `hasNext`), ascending or descending (`run/orm_scroll.dovy`). `@Filter` with `db.without` (`run/orm_filters.dovy`). Events published inside a transaction wait for its commit (24.9, `run/transactional_events.dovy`). Composite keys: `@Id @Embedded key: LineKey` makes every method that takes a key read and write by all the value's columns, with `@Version`, soft deletes and `@History` (`run/orm_composite_key.dovy`; a generated composite key is an error; a relation to or from a row with a composite key names in `by` an `@Embedded` field of the key's type on the side that holds it, `@HasMany(by = "line")`, and loads by every column of the key in one query, `run/orm_composite_relations.dovy`; owned and `@ManyToMany` relations with a composite key are refused); `@NaturalId` gives `findByNaturalId` and `getByNaturalId` (`run/orm_natural_id.dovy`). `@Retry(on = ["Conflict"])` on a `@Transactional` method retries the kinds of error named, by their `kindName`, and only those (`run/transactional_retry.dovy`). `groupBy { ... }` with `count`, `sum`, `avg`, `min` and `max`, keyed by the text of each group's key until reflection works in methods of generic types (`run/orm_group.dovy`). With migrations, the condition of `@Filter` is checked against the row's table like a `@Query` (`db.rs`, `selfhost_unit`). Not yet: keys of `groupBy` typed as `K` (it needs `fromValue<K>` inside a method of a generic type, and the key's type inferred from a typed query's lambda), owned and `@ManyToMany` relations with a composite key, a composite key under `@CachedRows`, `@NaturalId` cached with the row under `@CachedRows`. `test.conflict(db)` makes the next writes through a database conflict (19.7).

### Writing your own data layer

Repositories, derived queries and object mapping live in the first-party `sql` package (17.1): released with the toolchain, versioned on its own, and compiled into a program only when it uses them (23.7). They use nothing a third-party package cannot:

- **The same building blocks.** `@Repository`, `@Table`, `@Query` and the name parser are ordinary annotations and compile-time code (chapter 13): reflection over a trait's methods and a type's fields, implementing a trait's bodiless methods, facts for loaded relations (13.6), and compile errors with suggestions. The `sql` package is written with these public features only, and its test suite checks that it uses nothing else. Another ORM, a jOOQ-style query builder or a document mapper is written the same way and is as fast.
- **The same checks.** `sql.schema` is the schema model built from `migrations/` and `sql.check(dialect, schema, text)` the compile-time SQL checker, both callable from compile-time code, so another layer checks its queries against the migrations at build time without its own SQL parser. `sql.Dialect` writes SQL for each database, and drivers implement the public `sql.Driver` trait, so a new database works with every layer.
- **The same tools.** The editor's generated-code view, hover and `dovy db queries` read what any annotation generates; a package lists its queries by implementing `sql.QuerySource`.
- **Layers mix.** The driver, the connection pool and transactions, row mapping, and repositories with object mapping are separate modules: a third-party ORM can use `sql`'s pool and transactions (so `@Transactional` and `db.transaction` cover it) and replace the rest.
- **Names do not clash.** An explicit import hides the prelude's annotation in that file (12.2): after `import myorm.Repository`, `@Repository` is `myorm`'s.

### Transactions

`db.transaction { tx -> ... }` commits when the block returns `Ok` and rolls back on `Err`, on a failure and on cancellation. A transaction is a `Finish` ([9.7](09-errors.md#97-deterministic-cleanup)), so `use tx = db.begin()?` does the same for the rest of a block: `finish()` commits and reports a failed commit as an error, `close()` rolls back. `@Transactional` on a function does the same, and nested calls join the outer transaction. The transaction travels as a context value, so repositories called inside it use it automatically.

Status: `db.transaction { ... }` is implemented in the `sql` package without the `tx` parameter: it commits on `Ok` and rolls back on `Err`, and a transaction inside another joins it. `begin`, rollback on a failure or cancellation, and the transaction as a context value are not yet.

### `@Transactional`

```kotlin dovy
@Component
class Checkout(orders: OrderRepo, stock: StockRepo, audit: AuditRepo, events: Events) {
    @Transactional(isolation = Isolation.Serializable, timeout = 5s)
    @Retry(times = 3)                                    // retries the whole transaction on a serialization failure
    fun place(cart: Cart): Result<Order> {
        stock.reserve(cart.items)?
        let order = orders.insert(Order.from(cart))?
        record(order)?                                   // its own transaction: kept even if `place` rolls back
        afterCommit { events.publish(OrderPlaced(order.id)) }
        return Ok(order)
    }

    @Transactional(propagation = Propagation.RequiresNew)
    fun record(order: Order): Result<Unit> = audit.insert(AuditEntry.placed(order))

    @Transactional(readOnly = true)
    fun history(customer: Int): Result<List<Order>> = orders.findByCustomerIdOrderByPlacedAtDesc(customer)
}
```

| Parameter | Values | Default |
|---|---|---|
| `propagation` | `Required`: join the current transaction or start one. `RequiresNew`: suspend the current one and run in a new one, committed or rolled back on its own. `Nested`: a savepoint inside the current one, rolled back alone on `Err` (a new transaction when there is none). `Mandatory`: there must be one. `Supports`: join one if there is one. `NotSupported`: run outside, suspending the current one. `Never`: there must be none | `Required` |
| `isolation` | `Default` (the database's), `ReadCommitted`, `RepeatableRead`, `Serializable`; `ReadUncommitted` where the database has it | `Default` |
| `readOnly` | `true` starts a read-only transaction; a write inside it is an error from the database, and a repository method that writes, called inside it, is a compile error when the call is visible | `false` |
| `timeout` | a `Duration`: past it the transaction is cancelled and rolled back, and the call returns `Err(TimedOut)` | none |
| `db` | which database, when the program has more than one (24.4) | the only one |

- **The result decides.** A function returning `Result` commits on `Ok` and rolls back on `Err`, on a failure and on cancellation, so there is no list of exceptions that roll back. A function that does not return `Result` commits unless it fails. `Err` from a `Nested` call rolls back only its savepoint, so the caller can handle the error and go on.
- **No proxies, so no self-call trap.** The annotation wraps the function itself (13.6), not a proxy around its class, so it applies to every call: from another component, from the same class (`record(order)` above opens its own transaction), from a lambda, and on a `private` function. In Spring, a call within the same class bypasses the proxy and silently gets no transaction; here that cannot happen.
- **Checked at compile time.** The compiler knows which functions run inside a transaction, the way it tracks parking under a lock (11.6). A call to a `Mandatory` function from code that cannot be inside a transaction is an error, and so is a call to a `Never` function from code that always is. Calling an `@Http` client, sending a message or sleeping inside a transaction is a warning that suggests `afterCommit`, since the transaction holds a connection and locks while it waits. A transaction cannot be passed to another fiber: a `spawn` inside one runs outside it, and a `Mandatory` function called there is an error.
- **Retries are whole.** `@Retry` on a `@Transactional` function retries the whole transaction, a new one each time, when the error `isTransient` (a serialization failure, a deadlock, a lost connection before commit). `@Retry` inside a transaction, on a function it calls, is a compile error, since retrying part of a transaction repeats work the transaction already holds.
- **After the outcome.** `afterCommit { }` and `afterRollback { }` register code to run once the outermost transaction ends that way, outside it; with no transaction, `afterCommit` runs at once. Events (24.9) published inside a transaction are delivered after commit, unless the listener says `@On(phase = Phase.BeforeCommit)`.
- **Tests.** `test.rollback { }` runs a block in a transaction that is always rolled back, so a test leaves the database as it found it (24.10).

Status: `@Transactional` is implemented on methods of a class with a `sql.Database` field: the method's body moves to a private `__tx_<name>` and the method runs it through `Database.run`, so calls from inside the class go through the transaction too. `Required`, `Nested` (a savepoint), `Mandatory`, `Supports`, `NotSupported` and `Never` are honoured, and `readOnly` refuses writes with an error. A function that is not a method, a class with no database and a method not returning `Result<T>` are compile errors. `db.afterCommit { }` and `db.afterRollback { }` run once the outermost transaction ends that way, outside it (`run/transactional_after.dovy`). Not yet: `RequiresNew` (it needs a second connection, a compile error for now), `isolation` and `timeout` (accepted, not applied). `@Retry` on a `@Transactional` method retries the whole transaction, a new one each time, when the error `isTransient` (`sql.DbError` is for a conflict, 40001 and 40P01), and joins an outer transaction without retrying (`run/transactional_retry.dovy`); its `maxDelay` is not applied yet.

### Replicating between databases

With one database per service, a table owned by one service is often needed, whole or in part, in the databases of others. Dovy-DB keeps such copies itself: a replication keeps a table of another database equal to the result of a query over this one, whatever that query does (a whole table, some columns, computed columns, a filter, joins of several tables, groups with aggregates), from a backfill at one commit and then after every commit, exactly once and in commit order ([Replicating between databases](../db/docs/cross-database-replication.md), under CC BY-NC-SA 4.0 like this chapter).

```sql
create replication customers_for_billing
  to 'postgresql://sync@billing-db:5432/billing'
  into customers (key id)
  as select c.id, c.name, lower(c.email) as email, a.city
     from customers c left join addresses a on a.id = c.address_id
     where c.active
```

- **Results, not events.** For each source commit the replication finds the keys of the result the commit can change (the query restricted to each changed row, before and after the commit), computes those rows at the commit, and writes them, with the deletions of the keys that left the result, to the target. The target receives rows, never increments, so writing a batch twice gives the same table.
- **Exactly once, in order.** The source commit token is written to the target (its `dovy_replication` table) in the same transaction as the rows, and the replication goes on from the target's token after any crash; a slot on the source keeps the log and the row versions after it. After each target commit the target holds the query's result at one source commit, and those commits only move forward.
- **Schema changes** of the tables the query reads stop the replication at their commit, plan the query again, and resync the target (only the rows that differ are written); a result that gains columns adds them to the target (`on_schema_change = 'evolve'`), and a query that no longer runs stops it with state `failed` until `alter replication ... as select ...`.
- **Failures** never lose a row silently: a failure that may pass (a target or link down, a partition) is retried with backoff while the source's slot keeps the commits, up to retention limits after which the replication is `lost` and refreshed; one that cannot pass (a row the target refuses, a computation that fails, a key given twice, a schema change that breaks the query) stops it at that commit (`failed`) until it is fixed and resumed, or, with `on_row_error = 'quarantine'`, sets the row aside in `dovy_replication_rejects` in the same target transaction while the other keys go on. A publication's columns cannot change within a version. A restore of either side heals itself: a target restored from an old backup replays from its token when the source still holds it (slots keep a `restore_margin`) and reconciles otherwise (the whole result at the current commit, rows that differ written, keys it lacks deleted, in one transaction); a source restored from a backup is recognised by its history id, which every restore makes anew, and the copy is reconciled with it, so it never keeps rows its source no longer has.
- **Lag** is a view, `dovy_replications` (state, applied and newest source tokens, commits behind, `lag_ms`, rows written, the slot's retained bytes, the last error), and `Replications.status()` in a program.
- **In a program**, `dovydb_replicate.Replications.start(db)` runs the replications defined in a database's catalog; `Replication(...)` runs one without SQL and takes a `transform` function from each result row to the row written. Targets implement the trait `ReplicationTarget` (read the token held for a replication; write rows, deletions and the token at once): `DatabaseTarget` for a Dovy-DB database in the same program, `SqlTarget` for a Dovy-DB or PostgreSQL server through the `postgres` driver (24.6).

- **Between services, through contracts.** A consumer knows nothing of the owner's schema. The owner publishes a named, versioned, keyed result (`create or replace publication customers version 1 (key id) to billing, shipping as select ...`: `to` names the roles, one per consuming database, that may subscribe to that version); its columns and types are the contract, and the query behind it may change while they stay the same. The consumer lists what it may subscribe to (`dovy_publications`) and subscribes from its own database (`create subscription ... from 'url' publication customers version 1 into t as select ... from customers where ...`), over the publication's columns only. The source composes the two queries and runs them as a replication; the subscriber keeps the token in its own database, in the transaction of each batch. A subscription may list several publications of one source (`publication a version 1, b version 2`) and join them: each is followed into a hidden table of the subscriber (`dovy_sub_<subscription>_<publication>`) and the join is kept by a replication inside the subscriber. `create or replace subscription` does nothing for the same definition and otherwise replaces it (a new `select` refills the target, a new publication or target rebuilds it); `alter subscription s as select ...` changes the `select`. The consumer can write the owner's contracts package from a running source: `dovy db contracts pull NAME --url URL` writes `contracts/NAME`, one `@Published` type per publication version granted to the role, and `dovy db contracts check NAME` fails when the source no longer offers one.
- **Who decides what.** The owner decides who may copy; each consumer decides where its copy goes ([Sharing a table between services](../db/docs/sharing-tables-between-services.md)). (1) The owner's configuration lists the databases it shares with, `[subscribers.<name>]` with the password each authenticates with (`dovydb_replicate.Subscriber`; `subscriberUsers(map)` makes them the server's users). (2) `to` of `@Published` names some of them: each name must be listed there (in the project's own `@Published` types, and in a dependency's whose `<type>Publication()` the project calls, such as its contracts package), is lower case letters, digits and `_`, is given once and is never `public`; otherwise the build fails at the `to`, naming the nearest listed name. `<type>Publication()` writes `create or replace publication ... to ...`, which sets exactly those roles for that version, and `<type>Subscribers()` gives the list. (3) The consumer's `@Replicated(from = ...)` names the source and its `@Table` the local table, which the owner never sees; it connects as the name the owner gave it. A publication granted to roles is served only on a connection that authenticated as one of them (SCRAM-SHA-256); a server with no users serves only what is granted to `public`. The grant is checked again before each batch and at least once a second while idle: a removed role's stream ends with SQLSTATE 42501, its subscription becomes `failed` with the reason, its copy stays as it was, and its slot on the owner is dropped. `create publication ... to`, `alter publication ... to`, `grant subscribe on publication p [version n] to r, ...` and `revoke ... from r, ...` are the SQL forms; without `to`, a version keeps the roles it has. `dovy doc --data [--with PATH]...` writes one HTML page, zoomable, of each project's tables, publications with their `to`, and copies with their source, with the copies an owner does not publish to marked.
- **On the wire**, subscriptions use PostgreSQL's logical replication protocol (`START_REPLICATION ... LOGICAL`, `pgoutput` messages, standby status updates carrying the flushed token), so PostgreSQL's own `CREATE SUBSCRIPTION` and Debezium's PostgreSQL connector read Dovy-DB publications: the server answers the catalog queries they send (by their shape, from the publications the role may read; any other query runs as usual), a publication version being the PostgreSQL publication and the relation `public.<name>_v<version>`; a slot exports a snapshot (`dovy-<token>`) that `SET TRANSACTION SNAPSHOT` reads at, and serves the table copy of a subscriber at the slot's snapshot; a commit token is the LSN, and keepalives never claim a position the stream has not reached. For fan-out and replay, a replication can also write a compacted Dovy-Stream topic, one record per changed key, transactionally with its token.
- **Declared on types.** On the owner's side, `@Published("customers", version = 1, to = ["billing", "shipping"])` on a value makes its fields the publication's columns and `@Id` its key, the rows being those of its `query`, or of its `@Table` (then checked against the migrations), and `to` the databases that may copy it. The owner ships these types as its contracts package. On the consumer's side, `@Replicated(from = "accounts", publication = "customers", version = 1, filter = "...", maxLag = 5s)` on a `@Table` type makes its fields the kept columns, `@Id` the key and `@Computed("expr")` a computed column. The compiler finds the `@Published` type of that publication and version in the program or its packages and checks the `@Replicated` type against it: every field, `@Computed` and `filter` column is one of its columns (`placedAt` and `placed_at` naming the same column), types agree (a nullable column needs a nullable field), and the key is the publication's. A repository of a `@Replicated` type extends `sql.Repository` (reads), never `Crud`, and an `@Query` that writes is refused, since only the subscription writes those rows. Each type gets functions writing its SQL, `<type>Publication()` and `<type>Subscription(url, options)` (`create or replace subscription ...`, so a changed type replaces its subscription at the next start), which the program runs at startup, and `<type>Replication()`, a `ReplicatedTable` (subscription, table, `maxLag`) that `dovydb_replicate.replicationHealth(db, r)` turns into an error while the subscription is not streaming or its lag passes `maxLag`.
- **Into a topic.** `to 'dovy-stream://host:9092' into topic t` (or `kafka://`) writes the result to a compacted topic, one record per key (the key's columns as JSON, the row as a JSON object, a tombstone for a key that left), each batch one Kafka transaction with the replication's state, kept in the compacted topic `dovy_replication_state`. The target is the package `dovydb_replicate_stream`, given to `Replications.start(db, kinds = streamTargets())`.

Status: replications, restores, quarantine, retention limits, publications to named and authenticated databases with revocation (2026-12-17), `dovy doc --data`, publications and subscriptions over `pgoutput` (Dovy-DB subscribers, joins of publications, PostgreSQL 16's own `CREATE SUBSCRIPTION`, Debezium's PostgreSQL connector), the Dovy-Stream target, `@Replicated`/`@Published` with their compile-time checks, replaced subscriptions and health, and `dovy db contracts pull` run (2026-12-16).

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
| `@Cached(ttl, size, store)` | Keeps results per argument tuple. The arguments must implement `Hash`. Only `Ok` results of a `Result` are kept. Safe from every fiber. `cache.invalidate(exchangeRate)` clears it, in the process and in every shared store registered, for every process that uses it. With `store`, the results go to the external store registered under that name (`cache.useStore`), such as a Dovy-Cache cluster shared by every instance |
| `@Every(d)`, `@Cron(expr, zone)` | Runs a function of a component on a schedule, under the application's supervisor. A run that would overlap the previous one is skipped and logged |
| `@Retry(times, delay, backoff, on)` | Retries a function returning `Result` when the error reports `isTransient`, or with `on = ["Conflict", ...]` when its `kindName` is one of those named (an error type names its kinds by overriding `kindName`; the standard library's errors name the variant of their `kind` field); other errors return at once (`run/retry_on.dovy`). A retry repeats the call, so the function must be idempotent: a timeout does not mean the first attempt failed. Calls that change state elsewhere pass an idempotency key, as `charge` does above. |
| `@Timeout(d)` | Cancels the call after `d` and returns `Err(TimedOut)` |
| `@CircuitBreaker(failures, reset)` | After `failures` consecutive errors, returns `Err(CircuitOpen)` without calling, until `reset` has passed |
| `@RateLimit(n, per)` | Waits, or returns `Err(RateLimited)`, past `n` calls per period |

Each annotation is also a function in the `resilience`, `cache` and `schedule` modules, for use inside a body: `retry(times = 3) { gateway.charge(p) }`.

**Status:** the `resilience` package is written in Dovy under `std/resilience/`: `retry`, `withTimeout` (the function form of `@Timeout`), the circuit `Breaker`, `RateLimiter` and `Bulkhead`, each safe to share between fibers, with `ResilienceError` for the calls they stop (`run/resilience.dovy`). The `schedule` package has `CronExpression` and a `Scheduler` that runs `every`, `after` and `cron` jobs on fibers until they are done or stopped, skipping and logging overlapped runs and logging failures (`run/schedule.dovy`), and the `cache` package has `Cache` with a size bound and a time to live, `getOrLoad` and `getOrTry` loading each key once at a time, and `memoize` (`run/cache.dovy`). The annotations are written in the same packages over 13.6 (`run/wrapping.dovy`): `@Cached`, `@Retry`, `@Timeout`, `@CircuitBreaker` and `@RateLimit` wrap free functions and methods, each with a cache, breaker or limiter of the function's own, which on a method every instance shares, as on a service; `@Every` and `@Cron` register their functions, which `schedule.scheduled()` gathers into a `Scheduler` to run, or to `start` in the background in a task scope. Several wrapping annotations nest in the order written, the first outermost. `@Cached(store = "name")` keeps its results in the `cache.CacheStore` registered under that name with `cache.useStore`, three functions safe to share (`get`, `put`, `remove`), keyed by the function's qualified name, its generation in the store and its arguments in the binary encoding of 29.3, only `Ok` values of a `Result`; Dovy-Cache's `CacheClient` is one (`cacheStore(client)`), and the function keeps its results in the process until a store is registered (`run/cache_store.dovy`). `cache.invalidate(f)` names the function (`@FunctionName`, 13.2): it clears the cache the function has in the process and writes a new generation for it into every store registered, so every process sharing the store stops reading the results kept before, which expire or are evicted; a load already running when it is called may return the old value but never keeps it where a later call reads it; `cache.invalidateNamed("pkg.f")` does the same by name (`run/cache_invalidate.dovy`, `errors/cache_invalidate.dovy`). Not yet: `@Every` and `@Cron` on methods, stores named in `dovy.toml`, and running `@Every` and `@Cron` under the application's supervisor without being asked.

## 24.8 Observability

| Annotation | Effect |
|---|---|
| `@Timed` | Records the duration of each call in a histogram named after the function |
| `@Counted` | Counts calls, split by `Ok` and `Err` |
| `@Traced` | Opens a span per call. `@Traced(fields = ["id"])` records chosen arguments. `@Hidden` arguments are never recorded |

- Each package logs under its own name. Levels are set by `DOVY_LOG`, such as `DOVY_LOG=info,orders=debug`, or in configuration, and can be changed at run time through the diagnostics endpoint ([chapter 20](20-debugging.md)).
- The message parameter of the logging functions is `lazy` ([chapter 3](03-bindings-and-functions.md#lazy-parameters)), so `log.debug("state: ${expensive()}")` costs nothing when debug logging is off.
- `Server(metrics = true)` serves metrics at `/metrics` in the Prometheus format. Traces and metrics export through OpenTelemetry.

**Status:** the `log`, `metrics` and `trace` packages are written in Dovy under `std/` (`run/observability.dovy`): loggers with levels from `DOVY_LOG`, fields, lazy messages and text or JSON lines; counters, gauges and histograms rendered in the Prometheus format, with `timed` and `counted`; spans with fields, children and `traceparent`, a span opened inside another, in the same fiber or a task started there, being its child; fields added to every record logged inside `log.withFields`, in that fiber and its tasks; and `@Timed`, `@Counted` and `@Traced` (with `fields`, never recording a `@Hidden` parameter) on free functions and methods (`run/wrapping.dovy`, `run/wrapping_methods.dovy`). Not yet: the diagnostics endpoint, `Server(metrics = true)` and OpenTelemetry export.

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

**Status:** the `events` package has `Topic<T>` with `subscribe`, `publish` and `publishAndWait`, each handler on its own fiber; `publish` starts them in `TaskScope.current` and returns at once (`run/events.dovy`). `@On` registers a function for the events of its one parameter's type, written `@On` without the type, which the parameter already names; `events.publish(event)` and `events.publishAndWait(event)` reach the topic of the event's type, which `events.topic<T>()` also gives for subscribing at run time (`run/events_on.dovy`). An event published inside a database transaction (24.6) waits for it: it is delivered once the outermost transaction commits, in the order published, and never if it rolls back, also when a call joined the transaction; `publishNow` delivers at once, and `publishAndWait`, which waits for its handlers, runs them at once too (`run/transactional_events.dovy`). `@On(phase = Phase.BeforeCommit)` runs the handler inside the transaction, after its body and before the commit, waiting for it, and its failure rolls the transaction back; `Phase.AfterRollback` runs only when it rolls back, `Phase.AfterCompletion` after either, and the default `Phase.AfterCommit` after a commit; outside a transaction every handler but those of `AfterRollback` runs at once (`Topic.subscribe(handler, phase)` too; `run/events_phases.dovy`). Not yet: handler parameters injected as in 24.4.

## 24.10 Testing these features

- `TestClient(wire<TodoApi>(with = [...]))` sends requests to controllers in process, with no network, and returns typed responses ([chapter 19](19-testing.md)).
- `test.database()` provides an empty database with the migrations applied, the test's own (an in-memory one for now).
- `test.conflict(db)` makes the next write through `db` fail with a conflict, so the handling code is tested.
- `test.clock` drives `@Every`, `@Cron`, `@Cached` expiry, `@Timeout` and `@Retry` delays, so none of them makes a test wait.

## 24.11 Mapping between types

Copying a row into the value an API returns, a form into a command, or one service's message into another's is code that nobody wants to write and everybody gets wrong when a field is added. Java has MapStruct for it; Dovy has `@Mapper`, written and checked at compile time like a repository, so a mapping costs what the hand-written copy costs and a field left unmapped is a compile error.

```kotlin dovy
@Mapper
trait OrderMapper {
    @Map("customerName = customer.name", "lineCount = countLines()")   // a path into the source; a method of the mapper
    @Ignore("note")                                                     // the target's default
    fun toDto(o: Order): OrderDto

    fun toLine(l: OrderLine): LineDto                    // used for every `OrderLine` met above

    fun countLines(o: Order): Int = o.lines.count

    @InverseOf("toDto")
    fun fromDto(d: OrderDto): OrderDraft

    fun applied(patch: OrderPatch, @Target o: Order): Order    // a copy of `o` with the fields of `patch`
}

let mapper = OrderMapperImpl()
let dto = mapper.toDto(order)
```

- **Each field of the target** (the result type, a value or class with a header) gets, in this order: the source path a rule of `@Map` names (`"customerName = customer.name"`); the result of the mapper's method a rule names (`"lineCount = countLines()"`), called with the method's sources; or the source's field of the same name. `@Map` takes up to eight rules, and `@Ignore` up to eight fields. With several source parameters, a path starts with the parameter's name (`"by = stamp.by"`), and a name found in two sources is an error that asks for a rule. A field none of these gives is a compile error naming it and the nearest source field, unless `@Ignore("field")` leaves it to its default (and `@Ignore` on a field without a default is an error).
- **Types are converted by the mapper's own methods.** When the source and target fields have the same type, or the target is the nullable of the source, the value is copied. Otherwise the mapper's method from the one to the other is called (a method of one parameter, of the source's type, returning the target's), and lists and sets (`List<OrderLine>` to `List<LineDto>`, `Set<Tag>` to `List<TagDto>` and back) and nullables (`Customer?` to `CustomerDto?`) are mapped element by element through it. Nested values are mapped this way, at any depth. An enum is mapped to another by variant name (`Status.Shipped` to `StatusDto.Shipped`), and every variant of the source must have one of the same name without fields in the target, or the mapping is a compile error naming it; an enum maps to a `String` by its name. Anything else is a compile error that says which method to add.
- **Updating.** A parameter marked `@Target` is the value to update: the result is its `copy(...)` with every field that the other sources give, and the fields they do not have are kept, so a partial form updates a row without writing the others (MapStruct's `@MappingTarget`, for immutable values).
- **Inverse.** `@InverseOf("toDto")` maps back with the renames of `toDto` turned around; a rule whose path goes into a nested value (`customerName = customer.name`) is not reversible, and is an error when the inverse's result has that field (`customer`), to fix with a rule of its own.
- **Strictness.** By default a source field no target field uses is allowed; `@Mapper(strict = true)` makes it an error too, unless `@IgnoreSource("field")` says it is left out on purpose, so a field added to an entity cannot be forgotten in its DTO.
- **No reflection at run time, no framework.** The generated class `OrderMapperImpl` is plain Dovy, shown in the editor's generated-code view, with one constructor call per mapped value. A mapper is a component (24.4): `wire` provides it, and its methods may be `@Transactional` or call repositories, since they are ordinary methods.

Status (2026-12-16): implemented in both compilers: `@Mapper` traits with `@Map` rules (paths and methods), `@Ignore`, fields by name, several sources, conversion through the mapper's methods for values, lists, sets and nullables, enums by variant name and to `String`, `@Target` updates, `@InverseOf` and `strict` with `@IgnoreSource`, with the errors above (`run/mappers.dovy`, `errors/mappers.dovy`). The generated `<Trait>Impl` is a `@Component`, so `wire` provides it wherever the trait is asked for (`run/mappers_wire.dovy`, 2026-12-17). It takes no constructor parameters: a repository a mapping needs is passed to the method that uses it.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.

# 13. Annotations and compile-time code

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**, including the names of the reflection API in 13.5.

Dovy has no runtime reflection. What other languages do at run time with reflection, annotation processors, decorators and metaclasses, Dovy does in the compiler, in ordinary Dovy code. The result is checked at compile time, costs nothing at run time and is visible to the debugger.

## 13.1 Using annotations

```kotlin dovy
@Derive(Json, Ord)
@Table("customers")
pub value Customer(
    @Id id: Int,
    @Column("full_name") name: String,
    @Deprecated("use contactEmail") email: String?,
)

@Route("GET", "/customers/:id")
@Cached(ttl = 30s)
fun getCustomer(id: Int): Customer? = repo.find(id)
```

- An annotation is written `@Name` or `@Name(arguments)` before a declaration.
- It may be attached to types, traits, enum variants, functions, methods, properties, fields, parameters, constants and imports.
- Arguments must be compile-time constants. They may be named.
- Several annotations may be attached. They are applied in the order written.

## 13.2 Built-in annotations

| Annotation | On | Effect |
|---|---|---|
| `@Derive(T, ...)` | Types | Generate implementations of the listed traits |
| `@Data` | Classes | Equality, hashing, `show()`, `copy` and destructuring by content; [chapter 4](04-type-members.md#data-classes-data) |
| `@Builder` | Types | Generate a builder; [chapter 4](04-type-members.md#builders-builder) |
| `@Hidden` | Fields | Leave the field out of the generated `show()` |
| `@Key` | Fields | The only fields used by derived `Eq` and `Hash`; [chapter 4](04-type-members.md#equality-and-hashing-for-identity-classes) |
| Validation, serialization, configuration, injection, HTTP, database, caching, scheduling, resilience, observability and event annotations | Various | [Chapter 24](24-conveniences.md) |
| `@Deprecated("message")` | Any declaration | Warn at every use |
| `@Experimental` | Any declaration | Use requires opting in |
| `@Suppress("lint-name")` | Any declaration | Silence a lint inside it |
| `@Inline`, `@NoInline` | Functions | Guide inlining |
| `@PluginInterface(version = n)`, `@Plugin` | Traits; classes and values | Declare a plugin interface and implement it in a plugin library; [chapter 23](23-targets-and-execution.md#plugins) |
| `@FastMath` | Functions | Allow floating-point reassociation inside the function; [chapter 25](25-semantics.md#259-floating-point) |
| `@Cold` | Functions | Mark as rarely called |
| `@MultiVersion` | Functions | Compile for several instruction sets and choose at startup; [chapter 23](23-targets-and-execution.md) |
| `@MustUse` | Functions, types | Make an ignored result an error |
| `@When(...)` | Declarations, imports | Conditional compilation; [chapter 12](12-modules-and-packages.md) |
| `@Layout(...)`, `@Align(n)` | Value types | Control memory layout; [chapter 10](10-memory.md) |
| `@Export`, `@Export("name")` | Functions, types | Expose to C or Python, optionally under another name; [chapter 15](15-interop.md) |
| `@Convention(C)` | Function types | Use the C calling convention |
| `@Serial`, `@Ignore("reason")` | Tests | Run alone; skip. [Chapter 19](19-testing.md) |
| `@Differentiable`, `@Derivative(of = f)`, `@Checkpoint` | Functions; calls | Automatic differentiation; [chapter 27](27-performance.md#278-automatic-differentiation) |
| `@Kernel` | Functions | Compile for GPUs; [chapter 27](27-performance.md#277-gpu-programming) |
| `@Hot` | Functions | Report every remaining check, count and allocation in its loops; [chapter 27](27-performance.md#274-checks-that-cost-nothing-in-hot-loops) |

## 13.3 Declaring an annotation

```kotlin dovy
annotation Table(name: String) on Type
annotation Column(name: String, nullable: Bool = false) on Field
annotation Id on Field
annotation Route(method: String, path: String) on Function
```

- An annotation is declared like a value type, with the `annotation` keyword. Its parameters are its data.
- `on` lists where it may be used: `Type`, `Function`, `Field`, `Parameter`, `Variant`, `Property`, `Constant`, `Import`. Several targets are separated by commas. Without `on`, it may be used anywhere.
- An annotation with nothing else is **metadata**: it does nothing by itself and can be read by compile-time code.
- Annotations have visibility and are imported like any other declaration.

## 13.4 Compile-time evaluation

```kotlin dovy
const TABLE_SIZE = nextPrime(1000)
const CRC_TABLE = buildCrcTable()                 // a List<u32> computed by the compiler
const SCHEMA = embed("schema.sql")                // file contents as a String
const BUILD = BuildInfo(version = env("VERSION") ?? "dev")
```

- The initializer of a `const`, the arguments of an annotation, and a `comptime { ... }` block are evaluated by the compiler.
- Any function may run at compile time provided it is deterministic: no I/O, no clock, no random source, no foreign calls, no fibers.
- The exceptions are `embed(path)`, which reads a file inside the project, and `env(name)`, which reads a build variable. Both are recorded as build inputs.
- Evaluation has a step limit, so a build cannot hang.
- `compileError("message")` reports an error at the place that triggered the evaluation.

## 13.5 Compile-time reflection

Inside a generic function, the properties of a type are available at compile time.

| Expression | Gives |
|---|---|
| `T.name` | The type's name |
| `T.kind` | `Value`, `Class`, `Enum`, `Trait`, `Primitive`, ... |
| `T.fields` | Name, type, visibility and annotations of each field |
| `T.variants` | The variants of an enum, each with its fields |
| `T.methods` | Name, parameters, return type and annotations |
| `T.implements<Show>()` | Whether a trait is implemented |
| `T.annotation<Table>()` | The annotation value, or null |
| `x.get(field)` / `x.set(field, v)` | Typed access to a field of an instance |

`comptime for` and `comptime if` are expanded by the compiler for each concrete type:

```kotlin dovy
fun toJson<T>(x: T): String {
    comptime if T.kind == Primitive then return x.show()

    var parts: List<String> = []
    comptime for field in T.fields {
        let key = field.annotation<Column>()?.name ?? field.name
        parts.add("\"$key\":${toJson(x.get(field))}")
    }
    "{" + parts.join(",") + "}"
}
```

For `Customer`, this compiles to straight-line code that reads three fields.

**Reflection respects visibility.** `T.fields`, `T.methods` and `x.get(field)` list and reach only the members visible where the generic function is instantiated, as ordinary code there would. The one exception is code the type's author attached: an annotation on the type, `@Derive`, `@Data` and `@Builder` see every member, private ones included ([6.2](06-visibility.md#62-rules)), because the author asked for them. So a type opts in to having its private fields serialized, and no generic function elsewhere can read or write a private field by reflection. There is no lookup by name at run time, and a field that cannot be serialized is a compile error at the call.

## 13.6 Annotations that act

An annotation may define `apply`, which the compiler runs for each use.

```kotlin dovy
annotation Route(method: String, path: String) on Function {
    comptime fun apply(target: FunctionDecl) {
        if target.returnType.implements<IntoResponse>() == false {
            compileError("a route must return something convertible to a Response")
        }
        routes.add(RouteEntry(method, path, target.reference))
    }
}

comptime let routes = Registry<RouteEntry>()

fun main() {
    Server(port = 8080).mount(routes.all()).run()        // the complete table, built by the compiler
}
```

`apply` may do four things:

| Action | Example |
|---|---|
| Check the declaration and report errors | A route's return type, a table's primary key |
| Add an entry to a compile-time registry | Routes, dependency-injection bindings, test lists, migrations |
| Wrap a function | `@Cached`, `@Transactional`, `@Timed`, `@Retry` |
| Add trait implementations to a type | `@Derive(Json)` |

Wrapping replaces the function with one that calls the original:

```kotlin dovy
annotation Timed on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call ->
        let start = Instant.now()
        let result = call.proceed()
        metrics.record(target.name, Instant.now() - start)
        result
    }
}
```

An annotation cannot rewrite the body of a function, add fields to a type, or change code it is not attached to. What a declaration does can always be found by reading it and its annotations.

## 13.7 `@Derive`

`@Derive(Json)` asks the package that declares `Json` to implement it for the type. That package provides the implementation once, generically, using compile-time reflection as in 13.5. Derivable traits in the standard library: `Eq`, `Hash`, `Ord`, `Show`, `Default`, `Json`, `Binary`, `Row` (database row mapping) and `Args` (command-line parsing).

`@Data` and `@Builder` are written the same way, with compile-time reflection, in the standard library. They are built in only in the sense that they need no import.

## 13.8 Migration mapping

| Source | In Dovy |
|---|---|
| Java reflection, `Class.forName`, proxies | Compile-time reflection |
| Lombok `@Getter`, `@Setter` | Nothing: fields are read and written directly; `pub(read) var` and field guards |
| Lombok `@Data`, `@Value` | `@Data` on a class, or a `value` |
| Lombok `@EqualsAndHashCode`, `.Include`, `.Exclude` | `@Derive(Eq, Hash)`, with `@Key` on the fields that count |
| Lombok `@ToString`, `@ToString.Exclude` | Generated `show()`, `@Hidden` |
| Lombok `@Builder` | `@Builder` |
| Lombok `@NoArgsConstructor`, `@AllArgsConstructor`, `@RequiredArgsConstructor` | The header, with defaults, or `@Derive(Default)` |
| Other annotation processors, MapStruct | `@Derive` and annotations with `apply` |
| Spring component scanning and dependency injection, `@Autowired`, `@Bean` | `@Component`, `@Provides`, `wire<T>()`; missing bindings are compile errors |
| Spring `@RestController`, `@GetMapping`, `@RequestParam`, `@RequestBody` | `@Controller`, `@Get`, `@Query`, `@Body` |
| Spring `@ConfigurationProperties`, `@Value` | `@Derive(Config)` |
| Bean Validation `@NotNull`, `@Size`, `@Min`, `@Max`, `@Pattern`, `@Email` | A non-nullable type, `@Length`, `@Range`, `@Pattern`, `@Email` |
| Spring `@Cacheable`, `@Scheduled`, `@Transactional`, `@EventListener` | `@Cached`, `@Every` or `@Cron`, `@Transactional`, `@On` |
| Spring Data repositories | `@Repository` with `@Query` and `Crud` |
| FastAPI routes, Pydantic models and settings | `@Controller` routes, validated values, `@Derive(Config)` |
| JPA and Jackson annotations | Metadata annotations read by generic code |
| Python decorators that wrap functions | Annotations with `wrap` |
| Python metaclasses, `__getattr__` | `dyn` for migrated code; compile-time reflection for new code |
| C preprocessor, Rust `cfg` | `@When` |
| Rust `macro_rules!` and procedural macros | Not provided. Annotations and compile-time functions cover code generation without new syntax |

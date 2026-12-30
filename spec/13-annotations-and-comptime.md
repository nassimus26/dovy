# 13. Annotations and compile-time code

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**, including the names of the reflection API in 13.5.

What other languages do at run time with reflection, annotation processors, decorators and metaclasses, Dovy does in the compiler, in ordinary Dovy code. The result is checked at compile time, costs nothing at run time and is visible to the debugger. Runtime reflection exists only for types that opt in with `@Derive(Reflect)` ([13.5](#135-reflection)).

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
| `@CallSite` | Parameters | An `Int` parameter with a default that a call leaving it out fills with the call's site: a number telling this call apart from every other call in the calling function, the same at every build. A call inside a loop has one site; user interfaces (30.2) mix it with keys and counts to give each call its identity |
| `@FunctionName` | Parameters | A `String` parameter with a default that a call leaving it out fills with the qualified name of the function its previous argument names, as a wrapping annotation sees it in `target.qualifiedName` (13.6). That argument must name a top-level function, not a lambda or a variable: `cache.invalidate(exchangeRate)` finds the cache `@Cached` made for `exchangeRate` (24.7) |
| `@ArgumentText` | Parameters | A `String` parameter with a default that a call leaving it out fills with what the call writes for its previous argument, on one line: `assertThat(order.lines)` names `order.lines` in its failures (19.3). It is empty when that argument is `it`, or starts with a number, a text, a list or a block, whose value already says it |
| `@Key` | Fields | The only fields used by derived `Eq` and `Hash`; [chapter 4](04-type-members.md#equality-and-hashing-for-identity-classes) |
| Validation, serialization, configuration, injection, HTTP, database, caching, scheduling, resilience, observability and event annotations | Various | [Chapter 24](24-conveniences.md) |
| `@Deprecated("message")` | Any declaration | Warn at every use |
| `@Experimental("feature")` | Any declaration | Use requires opting in: `[experimental] features = ["feature"]` in `dovy.toml`, or the same mark on what uses it ([26.5](26-evolution.md#265-changing-the-language)) |
| `@Suppress("lint-name")` | Any declaration | Silence a lint inside it |
| `@Inline`, `@NoInline` | Functions | Guide inlining |
| `@PluginInterface(version = n)`, `@Plugin` | Traits; classes and values | Declare a plugin interface and implement it in a plugin library; [chapter 23](23-targets-and-execution.md#plugins) |
| `@FastMath` | Functions | Allow floating-point reassociation inside the function; [chapter 25](25-semantics.md#259-floating-point) |
| `@Cold` | Functions | Mark as rarely called: a release build does not inline it, and compiles it for size, with every function that only such functions reach |
| `@MultiVersion` | Functions | Compile for several instruction sets and choose at startup; [chapter 23](23-targets-and-execution.md) |
| `@MustUse` | Functions, types | Make an ignored result an error |
| `@When(...)` | Declarations, imports | Conditional compilation; [chapter 12](12-modules-and-packages.md) |
| `@Layout(...)`, `@Align(n)` | Value types | Control memory layout; [chapter 10](10-memory.md) |
| `@Export`, `@Export("name")` | Functions, types | Expose to C or Python, optionally under another name; [chapter 15](15-interop.md) |
| `@Convention(C)` | Function types | Use the C calling convention |
| `@Serial`, `@Ignore("reason")` | Tests | Run alone; skip. [Chapter 19](19-testing.md) |
| `@Differentiable`, `@Derivative(of = f)`, `@Checkpoint`, `@MemoryBudget(bytes)` | Functions; calls | Automatic differentiation; [chapter 27](27-performance.md#278-automatic-differentiation) |
| `@Kernel` | Functions | Compile for GPUs; [chapter 27](27-performance.md#277-gpu-programming) |
| `@Hot` | Functions | Report every remaining check, count and allocation in its loops; [chapter 27](27-performance.md#274-checks-that-cost-nothing-in-hot-loops) |
| `@AsWritten` | Functions | Compile the function as written, never as an algorithm the compiler recognises in it; [27.5](27-performance.md) |
| `@NoSuspend`, `@NoAlloc`, `@NoFail` | Functions | Prove that the function never parks, never allocates, never fails, through every call it may make; [chapter 11](11-concurrency.md#116-shared-class). They can also be written before a function type; [chapter 34](34-effects.md) |
| `@NoCopy` | Functions | Refuse a copy of a buffer that the program did not write as `copy()`, through every call the function makes; [chapter 33](33-costs-states-compatibility.md#331-costs-made-visible) |
| `@NoCount` | Functions | Refuse to raise a reference count, through every call the function makes; [chapter 10](10-memory.md#1015-nocount-no-reference-counting-proved) |
| `@Interrupt(line)` | Functions | The function a microcontroller runs when the interrupt line asks; [chapter 23](23-targets-and-execution.md#238-embedded-and-freestanding-programs) |
| `@PanicHandler` | Functions | The function a microcontroller runs when its program stops by a failure; [chapter 23](23-targets-and-execution.md#238-embedded-and-freestanding-programs) |
| `@Allocate`, `@Deallocate` | Functions | The functions a microcontroller's program gives its own memory with, in place of the heap; [chapter 23](23-targets-and-execution.md#238-embedded-and-freestanding-programs) |

## 13.3 Declaring an annotation

```kotlin dovy
annotation Table(name: String) on Type
annotation Column(name: String, nullable: Bool = false) on Field
annotation Id on Field
annotation Route(method: String, path: String) on Function
```

- An annotation is declared like a value type, with the `annotation` keyword. Its parameters are its data.
- `on` lists where it may be used: `Type` (a class, a value, an enum or a trait), `Trait`, `Function`, `Field`, `Parameter`, `Variant`, `Property`, `Constant`, `Import`, `Fact`, and `TypeArgument` for validation constraints written on a type argument or a result type (`List<@Email String>`, 24.1). Several targets are separated by commas. Without `on`, it may be used anywhere.
- An annotation with nothing else is **metadata**: it does nothing by itself and can be read by compile-time code.
- Annotations have visibility and are imported like any other declaration. Their names are their own, read only after `@`, so an annotation may share a name with a type, a function or a constant: the prelude has both `@Range` (24.2) and `Range<T>` (7.8). `import pkg.{Name}` imports both when the package has both.
- Arguments are matched to parameters as in a call: positional first, then named. Each argument, and each default a use relies on, is computed by the compiler like a `const` ([13.4](#134-compile-time-evaluation)); one that cannot be computed is an error at the argument.
- The same annotation is written at most once on a declaration.
- The built-in annotations of [13.2](#132-built-in-annotations) are declared in the prelude like any other, with their targets, and the compiler gives them their meaning. `@MustUse` makes dropping the result in a statement an error; `let _ = f()` drops it on purpose. `@Deprecated` warns at every use in code outside the deprecated declaration itself; `@Suppress("deprecation")` on a function or type silences it inside. In release builds `@Inline` asks for the function to be inlined at every call that can be inlined, `@NoInline` keeps it a call, and `@Cold` keeps it a call and lays out the paths that call it last; `dovy build --explain` reports each (27.3). The reference backends ignore them.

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
- The limits are 100 million evaluation steps for one constant or block and 1,000 nested calls. Integer overflow, division by zero and an index out of range stop evaluation with the same message as at run time, as an error at the place they happened, naming the constant or block being computed. A constant that fails is reported once, not again at each constant that reads it.
- A `comptime` block sees constants, functions and its own variables, but no variable of the function around it: those exist only when the program runs.
- The value of a constant, an annotation argument or a `comptime` block must be data: numbers, characters, booleans, text, lists, maps, values, enums and nullable forms of them. A class instance has an identity and a function has code, so neither can be computed ahead of the program; both are errors at the declaration.
- **Code is a compile-time value of its own kind, never data.** Inside an annotation's `apply`, `quote { ... }` has type `Code<T>`, where `T` is the type of the quoted expression, checked when the quote is written against the names in scope there. A `Code` value can only be returned to the compiler by `implement`, `wrap` or a generated member; it cannot be stored in a constant or reach the running program. Inside a quote, `$x` splices a compile-time value as a literal or a `Code` value as an expression.

## 13.5 Reflection

Dovy has two kinds of reflection. **Compile-time reflection** is available to every generic function and is how serializers, mappers, validators, dependency injection and the derived traits are written: the compiler inspects the type and emits straight-line code for it. **Runtime reflection** exists only for types that opt in with `@Derive(Reflect)`, for the few programs that meet a type they did not know when they were compiled: plugin hosts, REPLs and notebooks, debuggers and inspectors, generic admin screens. There is no implicit runtime reflection, no lookup of a class by name in an ordinary program, and no proxy generated at run time.

Why compile time is the default:

- **It is checked.** A field that cannot be serialized, a missing annotation or a wrong type is a compile error at the call, not an exception in production.
- **It costs nothing.** `toJson` below compiles to the same code as a hand-written serializer for each type, with no name lookup, no boxing and no metadata in the binary.
- **It keeps binaries small and portable.** A program carries no type tables it does not use, so dead code is removed, WebAssembly modules stay small, and nothing needs a JIT or code generation at run time.
- **It respects encapsulation.** Reflection sees what ordinary code at the same place would see (below), so a private field cannot be read from outside its type just because a library walks every field.

### Compile-time reflection

Inside a generic function, the properties of a type are available at compile time.

| Expression | Gives |
|---|---|
| `T.name`, `T.qualifiedName` | The type's name, and its name with the package path |
| `T.kind` | `Value`, `Class`, `Enum`, `Trait`, `Primitive`, `Tuple`, `Function`, `Nullable` |
| `T.places` | Each place of a field that a validation constraint is written on (24.1): the field itself, then the type arguments inside its type, as in `List<@Email String>`. Each gives `index` (its field's place), `place` (its number, 0 for the field itself), `position` (which type argument it is), `type`, `inside` (the places right inside it) and `annotation<A>()` |
| `T.layers`, `place.layers` | What each composed constraint written on the type, or at that place, brings (24.1): `constraints`, `code` and `annotation<A>()` |
| `T.typeArgs` | The type arguments of a generic type: for `Page<User>`, `[User]` |
| `T.inner` | For `U?`, the type `U`; for `List<U>` and `Set<U>`, the element type; for `Map<K, V>`, `V` |
| `T.fields` | Each field: `name`, `type`, `index` (its place, from 0), `visibility`, `isVar`, `hasConstraint` (24.1), `default` (its default expression, if any) and `annotations` |
| `T.hasChecks` | Whether its `init` has a `check(...)` rule that `T.construct` can run again (24.1) |
| `T.derives(Format.Avro)` | Whether it names this format in `@Derive` (24.2) |
| `T.asText`, `T.fromText(text)` | Whether it is `@EncodedAs(String)`, and its value read from that text, a `Result<T, String>` (24.2) |
| `T.constructor` | The header's parameters, in order |
| `T.variants` | The variants of an enum, each with its fields |
| `T.methods` | Each method: `name`, `params`, `returnType`, `visibility`, `isMut`, `isStatic`, `isGeneric` and `annotations` |
| `T.traits`, `T.supertype` | The traits it implements, and its superclass if any |
| `T.implementations` | For a trait type `any Trait`: the types without type parameters of their own that implement it, in the order they are declared; `x as? impl` tells which one a value is |
| `T.implements<Show>()` | Whether a trait is implemented; a generic trait is named with its arguments, `T.implements<Source<Int>>()`, or without them, for any arguments |
| `T.annotation<Table>()` | The annotation value, or null |
| `T.annotations` | The annotations written on the type, in order, each with its `name`, `isRuntime` and `arguments`, a `Map<String, dyn>` |
| `T.isReflected` | Whether run-time reflection tells its members: it is marked `@Derive(Reflect)` |
| `x.get(field)` / `x.set(field, v)` | Typed access to a field of an instance |
| `x.call(method, args...)` | A typed call of a method found by reflection; `x.call(method) { param -> value }` gives each parameter the value of the block |
| `T.construct(args...)` | A typed call of the constructor, so `init` blocks and guards run |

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

For `Customer`, this compiles to straight-line code that reads three fields. There is no lookup by name at run time, and a field that cannot be serialized is a compile error at the call.

- A function that reflects on a type parameter is **expanded** for each set of types it is called with: its body is checked with `T` bound to those types, `comptime for` is unrolled over the real fields, and `x.get(field)` has that field's type. An error in an expansion is reported in the body, and the call says which types it failed for. A generic function that passes its own type parameter to a reflective one is expanded too.
- Its result type must be written, since the call is checked before any expansion is.
- `comptime if` checks only the branch it takes, so the other branch may use what this type does not have. Its condition is computed by the compiler, like a `comptime` block: it sees reflection, constants, functions and the build (`Feature.enabled(name)`, `Target.os()`, `Target.arch()`, `Target.cpuHas(name)`, 12.7 and 23.4), and no variable of the running program. Outside generic code it picks the code compiled for the build: `comptime if Feature.enabled("search") { ... }`.
- A meta-object (`T`, `T.fields`, the variable of `comptime for`) exists only during compilation: storing one in a variable or passing it as a value is an error. Use what it tells, such as `field.name`.
- Expansion stops at 1,000 expansions of one function and 48 nested inside one another, so a function that calls itself with ever larger types (`f<List<T>>` inside `f<T>`) is an error, not a hang.
- **Making a value.** `T.construct(args...)` calls the constructor with the arguments written. `T.construct { field -> value }` gives each parameter of the constructor the value of the block for its field: the block is unrolled like `comptime for`, so `?` and `return` in it leave the function, and each value is checked against its field's type. `field.skips(Format.Json, Direction.Encode)` tells whether the field's `@Skip` leaves it out there (24.2). `field.hasDefault` tells whether the header gives the field a default, and `field.default` computes it.
- **Numbers as type arguments.** `f.index` of a field, and `p.index`, `p.place` and `p.position` of a place, may be given to a size parameter: `check<T, p.index, p.place>(v)` for `fun check<T, N: Int, P: Int>`.
- **Naming the types reflection finds.** Inside an expansion, a type can be written `T.inner`, `f.type` for a field `f` of `comptime for`, `m.returnType` for a method, `T.supertype`, or `a` for a type of `T.typeArgs`: `let inner: T.inner = decode(v)?`, `sample<f.type>()`.
- **Annotations.** `x.annotation<A>()` is null when the declaration does not have `A`, so `!= null` asks whether it does; `x.annotation<A>()?.param` is the argument it was given, or its default, as a nullable. `T.fields.count` and `T.variants.count` are numbers known while compiling. `x.annotations`, on a type, field, variant, method, parameter or trait, is the list of those written on it, in order: `comptime for a in f.annotations` gives each one's `name`, whether its declaration is `@Runtime` (`isRuntime`) and its `arguments` by name, and `f.annotations.count` how many there are.
- **Enums.** `T.variants` lists the variants, each with `name`, `hasFields`, `fields` (each with `name` and `type`) and, for a variant without fields, `value`. `x.isVariant(v)` tells whether the enum value `x` is the variant `v`; `x.get(field)` reads a field of that variant, and fails when `x` is another variant; `v.construct { field -> value }` builds the variant from a value per field, unrolled like `comptime for`. A variant with fields has no `value`, since nothing says what its fields hold: reading it is an error that says to use `v.construct`. These work on recursive enums too (2.6).
- **Visibility.** `f.visibility` is a value of the enum `Visibility`: `Pub`, `PubRead` (`pub(read)`), `Internal`, `Protected` or `Private`.
- **`break` and `continue`.** In `comptime for` they do what they do in any loop, labels included: the turns not reached do not run. A turn that always leaves the loop ends the unrolling, so the later ones are not checked.
- `compileError("...")` in a branch `comptime if` takes is an error there, reported at the call of the expansion.
- **Methods, constructors, traits and superclasses.** `T.methods` lists the methods and static functions written in the type's body, in order, that are visible at the call (not those the compiler generates, such as `show`); one that an annotation wraps or that runs in a transaction is called with what is around it; each gives `name`, `params`, `returnType`, `visibility`, `isMut`, `isStatic`, `isGeneric` (it has type parameters of its own) and `annotation<A>()`. `T.constructor` (also written `T.constructor.params`) lists the header's parameters, and `method.params` a method's; each gives `name`, `type`, `index`, `hasDefault`, `isInout`, `isLazy`, `isVariadic` and `annotation<A>()`. `T.traits` lists the traits the type implements, each with `name`; `T.hasSupertype` tells whether it extends a class, and `T.supertype` is that class, as a type to reflect on. `x.set(field, v)` assigns a field with the checks of `x.field = v`, and `x.call(method, args...)` calls a method with the checks of `x.method(args...)`, a `mut fun` only on what can be changed. `x.call(method) { p -> value }` calls it with the value of the block for each parameter, unrolled like `T.construct { ... }`; a method with type parameters of its own, or with an `inout`, `lazy` or variadic parameter, takes its arguments written out.
- **Members of traits and of generic types.** A method of a generic type reflects on the type's parameters, and the default of a trait's member on `Self`, on the trait's parameters and on its own: `trait Named { fun names(): String { ... comptime for f in Self.fields { ... } } }`. A call that finds its method while the program runs, through a trait, a bound or an open class, runs the expansion of the value's own class: a `Dog` held as an `Animal` lists the fields of `Dog`. Such a member is expanded for every type the program uses it with, so an error in its body for one of them is reported there, with the type. Since the call does not say which method runs, it sees the members visible where the method is written, not where it is called.
- A default argument may read earlier parameters of a function that reflects, as in any other (`y: T = x`); reflecting in the default itself (`n: String = T.name`) is an error: do it in the body.
- Status: everything above is implemented in both compilers, in free functions, extensions, methods and static functions, those of generic types included, and the defaults of traits' members.

**Reflection respects visibility.** `T.fields`, `T.methods` and `x.get(field)` list and reach only the members visible where the generic function is instantiated, as ordinary code there would. The one exception is code the type's author attached: an annotation on the type, `@Derive`, `@Data` and `@Builder` see every member, private ones included ([6.2](06-visibility.md#62-rules)), because the author asked for them. So a type opts in to having its private fields serialized, and no generic function elsewhere can read or write a private field by reflection. Test code follows [19.2](19-testing.md#192-test-access-every-member-whatever-its-visibility): it sees every member of the project.

### Runtime reflection: `@Derive(Reflect)`

**Status.** Implemented in both compilers, and in releases after 0.5.2.

```kotlin dovy
@Derive(Reflect)
pub class Customer(pub id: Int, pub var name: String) {
    pub fun rename(to: String) { name = to }
}

let c = Customer(1, "Ada")
let r = reflect(c)                                    // a `Reflected` handle
for f in r.type.fields {
    print("${f.name}: ${f.type.name} = ${r.get(f.name)?}")
}
r.set("name", "Grace")?                               // checked at run time
r.invoke("rename", ["Ada"])?
let other = r.type.construct(["id": 2, "name": "Alan"])?   // runs init blocks and guards

let t = TypeInfo.find("shop.Customer")                // a marked type of the program by its qualified name, or null
```

- **Opt-in, per type.** Only a type marked `@Derive(Reflect)`, and the classes that extend it, tell their members. `reflect(x)` on any other type is a compile error that says to mark it. A class that extends a marked one without being marked itself is told as its nearest marked superclass, with the methods it replaces called as its own. For every other type nothing is generated and nothing is kept, so runtime reflection costs nothing to programs and types that do not use it. Annotations are kept at run time only when their declaration says so, `@Runtime annotation Column(name: String) on Field`, so the tables stay small.
- **What a `TypeInfo` holds.** The type's name, kind, type arguments, fields, constructor parameters, enum variants, methods, implemented traits and runtime annotations, each described by name, `TypeInfo` and visibility. It is immutable and shareable between fibers. The type of a field or a parameter need not be marked: its `TypeInfo` gives its name, kind and type arguments, `inner` for `U?`, and no members (`isReflectable` tells). A method with type parameters of its own is listed by its name alone, since its types are known only at a call.
- **Finding types.** `TypeInfo.all()` lists the marked types of the program that have no type parameters, in the order they are declared, and `TypeInfo.find(name)` finds one by its qualified name. `TypeInfo.of<T>()` describes a type written in the program, `Page<User>` included, and `r.type` the type of a value.
- **Dynamic access.** `reflect(x)` gives a `Reflected` handle. `get(name)` returns `Result<dyn, ReflectError>`, `set(name, v)` checks `v` against the field's type, `invoke(name, args)` checks the arguments and calls the method, and `type.construct(args)` builds an instance through the constructor. Every mismatch, unknown name, missing argument or assignment to a `let` field is an `Err(ReflectError)`, never undefined behaviour. Values cross as `dyn` ([2.15](02-types.md#215-the-dyn-type-locked-as-a-feature)), with its conversions: a number is not turned into one of another size unless `dyn` would. `invoke` takes every argument, and `construct` may leave out a field that has a default. `Reflected.of(d)` gives the handle of what a `dyn` holds, or null when its type is not marked.
- **What cannot be done by name.** `invoke` answers an `Err` for a method that has type parameters of its own, an `inout`, `lazy` or variadic parameter, or that is `unsafe`: call it as usual. `set` answers one for a `let` field of a class, for a `pub(read)` field unless the author chose `include = All`, and for a `var` field of a `shared class`, which changes under its lock, in its own methods. `construct` answers one for an enum, whose variants are built with `type.variant(name)?.construct(args)`, and for a `pub(read)` type unless the author chose `include = All`.
- **Values and classes.** For a class, the handle refers to the object, so `set` changes it. For a value, the handle holds its own copy, and `r.value()` returns the changed copy. The copy is the handle's, so any field of it may be set, `let` ones too.
- **Visibility is the author's choice.** By default a `TypeInfo` lists the `pub` members. `@Derive(Reflect(include = Internal))` adds `internal` members and `Reflect(include = All)` adds every member, for a type whose author wants a debugger, an inspector or a persistence layer to reach its private state. Code can never widen what the author chose. A member inherited from a superclass follows the choice of that class's author. In a test, `test.reflect(x)` sees every member of the types of the project under test, marked or not, following 19.2.
- **Generics.** A generic type marked `@Derive(Reflect)` gets one `TypeInfo` per instantiation the program uses, with its type arguments filled in: `Page<User>` and `Page<Order>` are distinct. It is reached from a value, a field's type or `TypeInfo.of<Page<User>>()`.
- **How it is built.** For each reflectable type the program reflects on, compile-time reflection writes the description and one small function per field accessor, method and constructor. `invoke` calls those functions; there is no code generation, interpreter or JIT at run time, so runtime reflection works the same on every native target and on WebAssembly. Members listed in a table are kept by dead-code elimination; the others are removed as usual.
- **Plugins.** A plugin loaded at run time ([23](23-targets-and-execution.md)) is a program of its own: `TypeInfo.all()` lists the types of the program that calls it.

Compile-time reflection is still the first choice: a serializer, a mapper or an injector written with it is checked and costs nothing. Runtime reflection is for the moment a program truly meets a type it does not know.

## 13.6 Annotations that act

An annotation may define `apply`, which the compiler runs for each use.

```kotlin dovy
annotation Route(method: String, path: String) on Function {
    comptime fun apply(target: FunctionDecl) {
        if target.returnType.implements<IntoResponse>() == false {
            target.error("a route must return something convertible to a Response")
        }
        routes.add(RouteEntry(method, path, target.reference))
    }
}

comptime let routes = Registry<RouteEntry>()

fun main() {
    Server(port = 8080).mount(routes.all()).run()        // the complete table, built by the compiler
}
```

`apply` may do six things:

| Action | Example |
|---|---|
| Check the declaration and report errors | A route's return type, a table's primary key |
| Add an entry to a compile-time registry | Routes, dependency-injection bindings, test lists, migrations |
| Wrap a function | `@Cached`, `@Transactional`, `@Timed`, `@Retry` |
| Add trait implementations to a type | `@Derive(Json)` |
| Implement the methods of a trait that have no body | `@Repository`, typed HTTP clients, RPC stubs |
| Declare facts that a type's values carry and members that need them | Loaded relations of the object mapping (24.6), a validated input, an open connection |

**Implementing a trait.** On a trait, `target.implement { method -> ... }` gives a body to each method that has none, from what its declaration says: its name, parameters, result and annotations. The block ends with the body as code (13.4), or reports what is wrong with that method. The compiler writes a class named after the trait, `BillingImpl` for `Billing`, with these methods. `fields = quote { ... }` gives the class its fields, and `component = true` registers it as a component (24.4), which receives those fields. This is what `@Repository` does when it turns `findByCode(code)` into a query, and any package can do the same for its own kind of interface.

```kotlin dovy
annotation Rpc(service: String) on Trait {
    comptime fun apply(target: TraitDecl) = target.implement(fields = quote { line: Line }, component = true) { method ->
        if not method.returnType.isResult {
            method.error("an RPC method must return a `Result`")
        }
        quote { return line.call($service, "${method.name}", [$(method.params.map { p -> quote { ${p.name}.show() } })]) }
    }
}

@Component
class Line() {
    pub fun call(service: String, method: String, args: List<String>): Result<String> =
        Ok("$service.$method(${args.join(", ")})")
}

@Rpc("billing")
trait Billing {
    fun invoice(id: Int, currency: String): Result<String>
}

@Component
class Shop(billing: any Billing) {
    pub fun checkout(): Result<String> = billing.invoice(7, "EUR")
}

fun main(): Result<Unit> {
    print(wire<Shop>().checkout()?)                    // billing.invoice(7, EUR)
    return Ok(())
}
```

- The class has the visibility and the type parameters of the trait. A method written with a body in the trait keeps it, and a class of the same name written by hand in the file replaces the generated one.
- `apply(target: TraitDecl)` runs before the types are known, on the declaration as written: `target.name`, `methods`, `visibility`, `annotation<A>()`, `error` and `warning`, and `target.addDeclaration(quote { ... })`. Its statements are `let`, `for` and `if`. A method has `name`, `params`, `returnType`, `visibility` and `annotation<A>()`, and a type `isResult`, `isNullable`, `inner` and `typeArgs`.
- What does not compile in the generated class is reported at the annotation, with its name and the trait's.

**Generated code.** A quoted body is checked twice: once as written, with each spliced `Code` at its declared type, and again where it is inserted, as if written there. Names are hygienic: a local introduced inside a quote never captures or shadows a name of the code around it, and a name the quote uses refers to what it meant where the quote was written, not at the insertion point. Errors in generated code point at the quote, with a note naming the annotation and the declaration it applied to. Annotations run in source order of their declarations, each annotation once per target, and an annotation cannot see the members another adds in the same pass: what one generates is visible to the next pass only, and a cycle between passes is an error.

**Facts.** A fact is a compile-time tag on a value's type, declared by a package. A function's result type names the facts it gives, a parameter's type names those it needs, and a call without them is a compile error:

```kotlin dovy
value Line(item: String, price: Int)

value Order(id: Int, note: String, lines: List<Line>) {
    pub fun total(): Int = lines.sumOf { it.price }
}

fact Paid on Order depends id, lines

@Gives
fun pay(o: Order, amount: Int): Result<Order[Paid], String> =
    if amount >= o.total() { Ok(o) } else { Err("$amount is not enough") }

fun ship(o: Order[Paid]): String = "shipped ${o.id}"

fun main(): Result<Unit, String> {
    let order = Order(1, "", [Line("lamp", 30)])
    // ship(order) is an error: `ship` needs `Paid` on `o`, which is not known here
    let paid = pay(order, 30)?
    print(ship(paid))
    print(ship(paid.copy(note = "ring twice")))
    return Ok(())
}
```

`fact` is followed by its name, what it is given if anything, the type or the trait its values have after `on` (left out, it is a fact of any type), and what it speaks of after `depends`. The compiler carries facts with the value through `let`, `if`, `match`, `?`, collections, lambdas and what they give, tasks and `copy`, the way it carries a narrowed nullable type. Facts cost nothing at run time: they exist only in the compiler. A fact declared this way is an opaque condition of [chapter 32](32-facts.md#327-opaque-conditions), which gives the rules every kind of fact follows, narrowing and conditions on numbers included.

The rules for facts:

- **A fact belongs to the static type of an expression**, written `T[f1, f2]`; `T[f1]` is a subtype of `T`, and `T[f1, f2]` of `T[f1]`. A function's receiver, parameter and result types can name facts, also inside other types, `Result<List<Order[Paid]>>`; nothing else can but a bound of a function's type parameter. What a fact is given is a constant or a parameter of the function: `fun checked(o: Order, field: String): Order[Checked(field)]`.
- **Introduction.** Only a function marked `@Gives`, in the package that declares the fact, introduces it, and the package is trusted for it, as a library is trusted for its `unsafe` code. A function whose result names a fact without `@Gives`, or a fact of another package, is held to it at each result. Whether a package's facts are trustworthy is a review question like any `unsafe`; `dovy audit` lists every fact a build trusts and who gives it.
- **Given by an annotation.** An annotation on functions of the package that declares a fact may give it too: `target.gives(Checked)` in its `apply`, alone or beside `target.wrap`. Each value of the result that the fact is about then has it, `Order?` and `Result<List<Order>>` included. What the annotation is given can be part of the fact, `target.gives(Under(max))`, and is then a constant where it is written. This is how a library's own `@Load("orders")` or `@Audited` says what a function returns.
- **Messages.** The error names the call, the value and the fact. The package that declares the fact writes what to do about it: `@WhenMissing("call `pay(order, amount)` first")` on the `fact`, where `{path}` stands for what the fact is given as `path`. Without it, the help names the functions that give the fact.
- **Joins.** Where two branches meet (`if`, `match`, `??`) the result keeps the facts both have. A collection's element type keeps the facts every element has: a list of loaded and unloaded rows is `List<Row>`.
- **Copies.** `copy(...)` keeps the facts that do not depend on the replaced fields. Each fact declares what it depends on, fields or a parameter that holds the name of one (`fact Loaded(path: String) depends path`); one that declares nothing depends on every field. A fact depends on every field that says which thing it is about: a payment is that of one order, so `Paid` depends on `id` as well as on `lines`, and `paid.copy(id = 2)` is not paid. `copy(orders = xs)` keeps `Loaded("orders")` only if `xs` itself has the facts the relation needs, otherwise it drops it.
- **Variables.** A `let` keeps the facts of its value; one that is given its value in the branches of an `if` or a `match` has those that every branch gives. A `var` has none, whatever it is assigned, as a null check does not narrow one: it can change. Keep the value in a `let`, and make a changed one with `copy`.
- **Members.** `@Requires(Paid)` on a method, a property or a member of a trait says that what it is called on has the fact: `order.invoice()` is an error on an order that is not known to be paid. A member that implements or replaces another needs no fact that one does not ask for, and gives those it promises.
- **Function values.** A function that needs a fact is called, not passed: `orders.map { o -> ship(o) }`.
- **Generics.** A bound may require facts: `fun total<R: Row[Loaded("orders")]>(rows: List<R>)` asks for them on each row it is given. Type arguments carry their facts.
- **Fields that change.** A fact cannot depend on a `var` field of a class: another holder of the object could change it unseen. A fact on a class that depends on nothing it names is the package's to keep.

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

An annotation cannot rewrite the body of a function that has one, add fields to a type, or change code it is not attached to. It may add new members and declarations beside its target (13.9). What a declaration does can always be found by reading it and its annotations, and `dovy expand` shows what they generated.

- Status: `apply` is compiled in two forms.
  - `target.wrap { call -> ... }` wraps a free function or a method. The block is checked again for each function it wraps, with `target.argsType` and `target.returnType` bound to its types.
  - Inside the block: `call.proceed()`, `call.args`, `call.argument(name)`, `call.site` (the call's site, as user interfaces need, 30.2), and `target.name`, `target.qualifiedName` and `target.params`.
  - A `lazy let` at the start of the block is made once per wrapped function: the state of `@Cached` or `@CircuitBreaker`.
  - Several wrapping annotations nest in the order written, the first outermost.
  - `registry.add(entry)` collects entries at compile time, such as `@On`'s event subscriptions. `registry.all()` lists them in source order.
  - A `mut fun` of a value is wrapped too, and each retry sees what the previous one changed.
  - Errors point into the block and say for which types it failed.
  - Facts, in both compilers: `fact`, `T[f]` in receivers, parameters, results and bounds, `@Gives`, `@Requires(Paid)`, `target.gives(...)`, `@WhenMissing`, `dovy audit`, and the rules above. Loaded relations (24.6) are the fact `Loaded` of the `sql` package.
  - `target.implement { method -> ... }` implements a trait, in both compilers (`run/annotation_implement`, `errors/annotation_implement`).

### Aspects: wrapping a whole type, and composed annotations

Spring AOP applies advice to methods chosen by a pointcut expression. Dovy keeps its rule that what a function does is visible from its declaration and its annotations. So instead of pointcuts, the same reach comes from three things: wrapping annotations written on a type, composed annotations, and an editor that shows every wrapper applied.

**On a type.** A wrapping annotation declared `on Function` may also be written on a class, a value, or an `extend` block, one that implements a trait included. It then wraps each method declared in that body:

```kotlin dovy
@Transactional
@Timed(except = ["health"])
class OrderService(repo: OrderRepository, payments: Payments) {
    pub fun place(order: Order): Result<OrderId, OrderError> { ... }
    pub fun cancel(id: OrderId): Result<Unit, OrderError> { ... }
    @Unwrapped(Transactional) pub fun quote(cart: Cart): Money { ... }
    pub fun health(): Bool = true
}
```

- **Which methods:** the `pub` methods declared in the body (every method, in an `extend` block that implements a trait); `members = Members.All` includes the others. Inherited methods, constructors and field guards are never wrapped from a type, since they are declared elsewhere.
- **Choosing methods:** `only = ["find*", "save"]` and `except = [...]` take names or `*` patterns. `@Unwrapped(A, B)` on a method opts it out of those annotations.
- **Precedence:** an annotation written on a method replaces the same annotation from its type, with the method's arguments. A type's annotations wrap outside the method's own, in the order written.
- **What advice sees:** the `apply` block runs once per method, as for one written on the method. It can read `target.declaringType` (its name, annotations and fields through reflection, 13.5) and, inside the wrapper, `call.receiver`, the object the method was called on. For an extension they are the type it extends and the value it was called on; for a static function, `call.receiver` is `Unit`, and for a function of a package both are.

**Composed annotations.** An annotation can stand for several others, the way Spring's `@Service` or `@RestController` carry other annotations:

```kotlin dovy design
annotation Service = [Component, Transactional, Timed, Traced]

@Service
class OrderService(...) { ... }
```

- Writing `@Service` is the same as writing each annotation it lists, in that order, on the same declaration. Arguments can be forwarded: `annotation Repository(name: String) = [Component(name = name), Traced]`.
- The built-in annotations can be listed too, those that write code included, and what they bring is held to the same rules as when they are written there: `annotation Entity(table: String) = [Table(table), Derive(Json), Builder]`, `annotation Active = [Query("select * from todos where done = false")]`, `annotation Admins = [Auth(role = "admin")]`. What is wrong with a part is reported where the composed annotation is used.
- A few are written on the declaration itself, and an error says so: those that say how it is compiled or linked (`@Kernel`, `@Foreign`, `@Export`, `@Layout`, `@When`, `@Differentiable`), those that name it outside the program (`@Published`, `@Replicated`, `@ScriptApi`, `@PluginInterface`, `@ConfigRoot`), and `@Hidden` and `@Suppress`, which a reader looks for there.
- A team's conventions become one annotation: every class marked `@Service` gets its transactions, metrics and traces, as a pointcut over a service package would give them, while each class still says what it is.

**Seeing what applies.** Hovering a function in the editor lists every wrapper that runs around it: from the function, its type and composed annotations, outermost first. The language server shows those not written on the function itself as an inlay hint before its declaration, and the debugger steps into each (20.2, *Generated code*). `dovy explain wrappers <file>` prints the same list for every function of a file.

**The wrapper's API.** In AOP terms:

| Spring AOP | Dovy |
|---|---|
| `@Around` with `ProceedingJoinPoint.proceed()` | `target.wrap { call -> ... call.proceed() ... }` |
| `@Before`, `@After` | Code before or after `call.proceed()` |
| `@AfterReturning`, `@AfterThrowing` | `match` on the result of `call.proceed()`: `Ok` or `Err`, since failures are values (chapter 9) |
| `proceed(newArgs)` | `call.proceedWith(args)` |
| `getArgs()`, `getTarget()`, `getSignature()` | `call.args` and `call.argument(name)`, `call.receiver`, `target.qualifiedName`, `target.params`, `target.returnType` |
| Pointcut expressions (`execution(...)`, `within(...)`, `@annotation(...)`) | An annotation on the function or its type, with `only` and `except`; a composed annotation for a convention |
| `@Order` | The order the annotations are written in |
| `@DeclareParents` (introductions) | Not by an aspect: a trait, implemented by the type or in an `extend` block |
| Self-invocation bypassing the proxy | No proxies: a method calling another method of its own object goes through that method's wrappers |

**What is wrapped, and how arguments are seen.** A wrapping annotation applies to a function of a package, a method, a static function, an extension, and to a generic one or a method of a generic type, whose wrapper is made for each set of types it is called with. In `call.args`, a `T...` parameter is the `List<T>` of its values, and a `lazy T` a function that computes it, so a wrapper that never calls it never computes it. An `inout` parameter is the value it had when the function was called: each `proceed()` starts from it, and what the last one left is what the caller gets. An annotation that keeps a value with `lazy let` (a cache, a rate limiter) keeps one for each function, so it is not written on a generic function.

**Status:** done in both compilers: wrapping from a class, a value or an `extend` block, with `members`, `only`, `except`, `@Unwrapped` and the method's own use taking precedence; every kind of function above; `call.receiver`, `call.proceedWith(args)` and `target.declaringType`; composed annotations, on declarations and on parameters, with their arguments forwarded; `dovy explain wrappers <file>`, and the same list in the editor's hover and hints (`run/type_wraps.dovy`, `run/wrapping_everywhere.dovy`, `run/composed_annotations.dovy`, `run/composed_routes.dovy`, `run/composed_built_in.dovy`, `errors/composed_built_in.dovy`).

### Changing what an annotation does

A program sometimes wants a standard annotation off, or acting differently. Dovy has no switch that changes an annotation from elsewhere: what a declaration does stays readable from the declaration, its annotations and the imports of its file. The same needs are met by five means, each visible in the code it changes.

| Need | Means | Where it is seen |
|---|---|---|
| A convention without one of its parts | A composed annotation of the program's own: `annotation Service = [Component, Transactional]` | The annotation written on the declaration |
| One declaration exempt | `@Unwrapped(A)` on a method, `except` and `only` on a type | The declaration |
| A different behaviour under the same name | An annotation of the program's own with that name, imported in place of the standard one | The file's imports |
| On in production, off in development | A switch the annotation declares, set in the program's configuration | The annotation's declaration and `config/` |
| No real cache or transaction in a test | `replacing(A, with = B) { ... }` in a test | The test |

```kotlin dovy
// A different behaviour under the same name: this package's @Timed, in this file only.
import myapp.conventions.{Timed}

// A switch the annotation's author offers. Without `@Switchable`, no configuration can turn it off.
@Switchable(default = true)
annotation Cached(ttl: Duration = 5min) on Function { ... }
```

```toml
# config/app.dev.toml
[annotations]
"cache.Cached" = false
```

- **Shadowing is by import, per file.** An annotation of the program's own may have the name of a standard one. A file that imports it uses it; every other file, and every dependency, keeps the standard one. Using both in one file needs a qualified name. A build says nothing about it, since the import is the choice; `dovy explain annotations` lists each one with the files that use it, and hovering the annotation shows which declaration it is.
- **Only the author makes an annotation switchable.** `@Switchable` on an annotation's declaration lets the configuration of the program being built turn every use of it off or on, by profile ([24.3](24-conveniences.md#243-configuration)). The key is the annotation's package and name as an import writes them (`"cache.Cached"`, `"conventions.Timed"`, or with the project's name first). It is read from the base files of `config/`, then from those of each profile of the build, the last one winning; `dovy run`, `dovy test` and `dovy explain` are in `dev` unless a profile is chosen. A key that names no annotation, or one without `@Switchable`, is an error. The switch is read at compile time, so a use that is off costs nothing and is absent from the binary. A dependency's manifest cannot set it: only the root package's configuration is read.
- **Annotations that check or protect are never switchable.** `@Switchable` is written on a wrapping annotation only, and refused on one that checks, generates or registers: what compiles does not depend on the configuration. The standard library does not put it on validation constraints (24.1), `@Auth` and the other annotations of `security` (24.12), `@Skip`, `@Derive`, `@NoAlloc`, `@Deprecated` or the transfer checks of chapter 29. Turning a protection off takes an edit of the code it protects.
- **In tests, by scope.** `replacing(Cached, with = NoCache) { ... }` and `disabling(Timed) { ... }` (chapter 19) apply inside the block, in a `test` only, to wrapping annotations only. The code under test is built with both forms, so no rebuild is needed, and any other build is as if neither existed. They hold for the task that runs the block and for the tasks it starts, not for one that was already running; the innermost block decides, and the block's value is the call's. A replacement keeps the use's arguments for the parameters it shares, by name and type, with the annotation it replaces, and takes its defaults for the others: one with neither is an error. A composed annotation is changed through its parts. A use the configuration switches off stays off.
- **Nothing is hidden.** `dovy explain annotations [FILE]` lists, for the project of the file or of the current directory, every annotation that has the name of a standard one with the files that use it, every switch with its default and its value in each profile, and every method left out of an annotation of its type, by `@Unwrapped`, `only` or `except`. `dovy explain wrappers <file>` and the editor's hover show a wrapper that is switched off as off, with the setting that did it.
- **Not offered:** disabling an annotation for a package or for the whole program from outside its declaration, changing the arguments of someone else's use, and a dependency changing an annotation for the code that depends on it.

Status: `@Unwrapped`, `only`, `except` and composed annotations are implemented (above). `@Switchable` and `[annotations]` are, in both compilers, with what is off shown as off by `dovy explain wrappers` and the editor (`switches`, `errors/annotation_switchable`); the standard library puts it on `@Cached`. `dovy explain annotations` is there too, and the editor follows an annotation's name to the declaration it means, standard or not (tests `lsp` and `selfhost_lsp`). `replacing` and `disabling` in tests are done in both compilers (`selfhost_test`).

## 13.7 `@Derive`

`@Derive(Json)` asks the package that declares `Json` to implement it for the type. That package provides the implementation once, generically, using compile-time reflection as in 13.5. Derivable traits in the standard library: `Eq`, `Hash`, `Ord`, `Show`, `Default`, `Json`, `Binary`, `Row` (database row mapping), `Args` (command-line parsing) and `Reflect` (runtime reflection, 13.5).

`@Builder` is an annotation like yours: its `apply`, in the standard library, writes the builder with `quote` (13.9), and it is built in only in the sense that it needs no import. The compiler writes the members of `@Data` itself.

## 13.8 Migration mapping

| Source | In Dovy |
|---|---|
| Java reflection, `Class.forName`, proxies | Compile-time reflection; `@Derive(Reflect)` and `TypeInfo.find` where a type is truly met at run time |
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
| Spring AOP and AspectJ: `@Aspect`, `@Around`, `@Before`, `@After`, pointcuts | Wrapping annotations (`target.wrap`), written on a function or a whole type; composed annotations for conventions; see *Aspects* in 13.6 |
| Spring stereotype and meta-annotations: `@Service`, `@RestController`, an annotation carrying others | Composed annotations: `annotation Service = [Component, Transactional, Timed]` |
| Spring Data repositories | `@Repository` with `@Query` and `Crud` |
| FastAPI routes, Pydantic models and settings | `@Controller` routes, validated values, `@Derive(Config)` |
| JPA and Jackson annotations | Metadata annotations read by generic code |
| Python decorators that wrap functions | Annotations with `wrap` |
| Python metaclasses, `__getattr__` | `dyn` for migrated code; compile-time reflection for new code |
| C preprocessor, Rust `cfg` | `@When` |
| Rust `macro_rules!` and procedural macros | Not provided. Annotations and compile-time functions cover code generation without new syntax |

## 13.9 Writing your own annotations

The API of this section is the one `@Timed`, `@Retry`, `@Cached` and `@Builder` of the standard library are written with, and nothing in it is reserved: a package can define annotations of the same power, and its users import them like any other declaration. There is no processor to register and no build plugin. The annotation's `apply` is ordinary Dovy run by the compiler, so the same code serves `dovy build`, both compilers, the language server and the debugger.

### The declarations an annotation sees

`apply` receives the declaration it is written on, as a compile-time object. Each has `name`, `qualifiedName` for a type or a function, `annotations` and `annotation<A>()`, and `error` and `warning` for a message at that declaration.

| Object | What it gives |
|---|---|
| `TypeDecl`, a class, a value or an enum | What reflection gives of a type (13.5): `kind`, `fields`, `constructor`, `methods`, `variants`, `traits`, `supertype`, `typeArgs`; and `nestedTypes`, the types written in its body, and `package` |
| A field | `type`, `isVar`, `visibility`, `hasDefault` and `default` |
| `FunctionDecl`, a function or a method | `params`, `returnType`, `visibility`, `isMut`, `isStatic`, `isGeneric`, `declaringType` for a member, `package`, and `body`, below |
| A parameter | `type`, `index`, `hasDefault`, `isInout`, `isLazy`, `isVariadic` |
| A variant | `fields`, `hasFields` |
| `package` | `name`, `types` and `functions`, those of the package the declaration is in |

Types in these objects are compile-time types with the operations of 13.5 (`implements`, `inner`, `typeArgs`, `isResult`, `isNullable`, `fields`), so an annotation checks and generates code from real types, not from names. An annotation sees every member of the declaration it is written on, private ones included.

### Reading bodies and packages

Everything a declaration holds is a list, and `for` goes over it. There is no visitor to write:

```kotlin dovy
annotation Slow on Function

annotation Quick on Function {
    comptime fun apply(target: FunctionDecl) {
        for c in target.body.calls {
            if c.hasFunction {
                if c.function.annotation<Slow>() != null {
                    c.error("`${target.name}` is quick, and `${c.function.name}` is not")
                }
            }
        }
        for n in target.body.nodes {
            if n.kind == Loop and n.inLoop {
                n.warning("a loop inside a loop")
            }
        }
    }
}
```

- **A function's body is read, never changed.** `target.body.nodes` lists its statements and expressions in the order written, each before what it is made of, and `target.body.calls` the calls among them. To change behaviour, an annotation wraps the function (13.6).
- **Each piece of code** has `kind`, a `CodeKind` (`Call`, `Literal`, `Name`, `Field`, `Index`, `Operator`, `Lambda`, `Async`, `Await`, `Try`, `Loop`, `If`, `Match`, `Return`, `Jump`, `Let`, `Assign`, `Unsafe`); `type`, its type as checked, `Unit` for a statement; `text`, as written; `literal`, the text of a string without interpolation, empty for other code; `name`, what a call calls, a name, the member read or what a `let` declares; and `inLoop`, `inLambda` and `inAsync`. `error` and `warning` report at that code.
- **A call** has `args`, pieces of code too, `receiver` where `hasReceiver` is true, and `function` where `hasFunction` is true: the function or the method it calls, with its annotations, its parameters and its own `body`. A call of a function value, or of what the compiler makes itself, such as `print`, has a `name` and no `function`.
- **Whole-package checks.** `target.package.types` and `target.package.functions` list the declarations of the package, for an annotation such as `@Layered` on the main type of a package.
- **On a type that wraps.** An `apply` may both read the function and wrap it. Written on a type, such an annotation reads each method it wraps.

### What an annotation may produce

Besides the six actions of 13.6, `apply` may generate code beside its target, without ever changing the target itself:

| Action | Example |
|---|---|
| Add methods, static functions and nested types to the annotated type, as a generated `extend` block | `@Builder` adding `builder()` and the nested `Builder`; `@Entity` adding `findById` |
| Add top-level declarations to the target's package | A mapper class generated from a `@Mapper` trait; a typed client for an `@Api` |
| Write a resource file into the build's output | An OpenAPI document from `@Controller`s, a SQL schema from `@Entity` types, a JSON schema |

```kotlin dovy
annotation Draft on Type {
    comptime fun apply(target: TypeDecl) {
        let fields = target.constructor.params
        target.addDeclaration(quote {
            ${target.constructor.visibility} class ${target.name}Draft${target.typeParams} {
                $(fields.map { f -> quote { pub var ${f.name}: ${f.type.orNull} = null } })
                pub fun finish(): ${target.asType} =
                    ${target.name}($(fields.map { f -> quote { ${f.name} ?? fail("${f.name} is required") } }))
            }
        })
    }
}
```

- **Generated code follows the rules of 13.6:** it is checked as written and where inserted, names are hygienic, and errors point at the quote with a note naming the annotation and its target.
- **Never a hidden change:** an annotation cannot add fields, change a constructor or rewrite a body, so a type's layout and its constructor always read from its declaration. A hand-written member with the generated member's name replaces it ([4.8](04-type-members.md#48-generated-members)).
- **Resources:** `emitResource(path, text)` writes into the build's output folder under the package's name; it is the one effect compile-time code has, it cannot read what it wrote, and the files are listed with the build's outputs. They are in `<output>.resources/<package>/<path>`, beside the program or the library: `target/dev/shop.resources/shop/routes/index.txt`. The path is relative, with `/` and without `..`. A path emitted twice with the same text is written once; with two texts it is an error. A file that is no longer emitted is removed by the next build, which touches nothing else in that directory.

### Seeing every use: `finish`

Some annotations need all their uses at once: a router checking that no two routes clash, an injector checking that every dependency has one provider, a generator writing one index file. An annotation may define `finish`, which the compiler runs once per program after every `apply` of that annotation, with every use:

```kotlin dovy
annotation Route(method: String, path: String) on Function {
    comptime fun apply(target: FunctionDecl) { routes.add(RouteEntry(method, path, target.reference)) }
    comptime fun finish(uses: List<Use<Route, FunctionDecl>>) {
        for (a, b) in uses.pairs() {
            if a.args.path == b.args.path and a.args.method == b.args.method {
                b.target.error("this route clashes with ${a.target.qualifiedName}")
            }
        }
        emitResource("routes.txt", uses.map { u -> "${u.args.method} ${u.args.path}" }.join("\n"))
    }
}
```

- **A use** has `args`, the annotation's parameters by name with this use's arguments, and `target`, the declaration it is written on: `target.name`, `target.qualifiedName` (with its package and, for a member, its type) and, for a type, what `quote` reads of it (`fields`, `methods`, `constructor`, `kind`). `target.error(message)` and `target.warning(message)` report where the annotation is written.
- **Its statements** are `let`, `for` over a list, `if` and `else`, the two reports and `emitResource`. Its expressions are those of a `quote`'s splices, with `<`, `<=`, `>`, `>=`, `any` and `all` on lists, `startsWith`, `endsWith` and `contains` on text, and `uses.pairs()`: each two uses once, the earlier first. Every loop goes over a list that is already there, so `finish` always ends.
- `finish` runs after every `apply` of the program, and not at all when the annotation is not used. An annotation may have `finish` alone.
- **No order between annotations is needed**: each sees declarations as they are written, never what another annotation generated, so there is nothing to run `after`.
- In a project built by modules (chapter 3), `finish` runs where the program is linked, and its result is cached by the uses it saw.

### Testing an annotation

Annotations are tested like any code, in test blocks:

```kotlin dovy
test "a nullable @Id is refused" {
    assertCompileError("""
        @Entity("users") class User(@Id id: Int?, name: String)
    """, contains = "an @Id field cannot be nullable", at = "id")
}

test "Builder generates build()" {
    assertExpands("@Builder value Point(x: Int, y: Int)", snapshot = "point_builder")
    let p = Point.builder().also {
        it.x = 1
        it.y = 2
    }.build()
    assert(p == Point(1, 2))
}
```

- `assertCompiles(source)`, `assertCompileError(source, contains, at)` and `assertCompileWarning` compile a snippet with the package's annotations in scope.
- `assertExpands(source, snapshot)` compares the code generated for the types of the snippet, as `dovy expand` prints it, with a stored snapshot ([19.10](19-testing.md#1910-snapshot-tests)). It fails when the snippet does not compile, or generates nothing.

### Seeing generated code

- `dovy expand <file>` prints a file as the compiler sees it after every annotation ran: generated members, `extend` blocks, wrappers and implemented methods, each marked with the annotation that produced it.
- In the editor, generated members complete and can be navigated to, the generated code opens read only, and hovering an annotation shows what it produced on that declaration. The debugger steps into generated code (20.2).

### Migration

| Java or Kotlin | In Dovy |
|---|---|
| Annotation processors (`javax.annotation.processing`, `AbstractProcessor`, rounds, `Filer`) | `apply` and `finish` of the annotation itself, `addNestedType`, `addStaticMethod` and package declarations, `emitResource` |
| Kotlin KSP and compiler plugins | The same API, with no plugin to register |
| Lombok (`@Builder`, `@With`, `@Getter`) | Annotations written with this API; most need nothing (13.8) |
| Element visitors (`ElementVisitor`), the Tree API for method bodies | `for` over `fields`, `methods`, `nestedTypes` and `package.types`, and over `body.nodes` and `body.calls`, read only |
| Compile-testing (google/compile-testing) | `assertCompiles`, `assertCompileError`, `assertExpands` |

**Checks on a type, as compiled today.** `comptime fun apply(target: TypeDecl)` on an annotation `on Type` runs for each class or value it is written on. `target` is the type itself as reflection sees it (13.5): `target.name`, `target.kind`, `target.fields`, `target.constructor`, `target.methods`, `target.traits`, `target.supertype`, and each field, parameter and method with its own members (`f.type.isNullable`, `f.annotation<Id>()`, `m.name`). Inside `apply`, `if` and `for` over what reflection gives are taken while compiling, as `comptime if` and `comptime for`, and the annotation's parameters hold the use's arguments. `error(message)` and `warning(message)`, called on the type, a field, a method or a parameter, report at that declaration's name, with text the compiler knows; an error stops the build, a warning does not. A generic type is checked once, where it is declared, with its parameters standing for themselves: the type of `item: T` is `T`, and `other: T?` is nullable. A nested type is checked like any other, under its full name, `Shop.Shelf`.

```kotlin
annotation Entity(table: String) on Type {
    comptime fun apply(target: TypeDecl) {
        for f in target.fields {
            if f.type.isNullable and f.annotation<Id>() != null {
                f.error("the @Id field `${f.name}` of the table $table cannot be nullable")
            }
        }
    }
}
```

**Generated methods, as compiled today.** In the same `apply`, `target.addMethod(quote { ... })` and `target.addStaticMethod(quote { ... })` add a method to the type, seen by every body of the program like one written by hand; a method of the same name written in the type replaces the generated one (4.8). The quote is filled in from the declaration as written, before any body is checked: `$name` and `${expr}` put in a value (a name or a type as written, a string as a literal, code as it is), `$(list)` puts in each element, separated by commas inside brackets and by line breaks elsewhere, and inside a string of the quote `$name` and `${expr}` put in the text itself. The expressions are `target.name`, `target.asType`, `target.kind`, `target.fields`, `target.constructor.params`, `target.methods`, `target.typeParams` (`<T: Ord>`, nothing when there are none), `target.typeArgs`, `target.constructor.visibility`, each field's or parameter's `name`, `type`, `hasDefault`, `default` and `isVar`, a type's `isNullable`, `inner` and `orNull` (the type itself when it is nullable, `T?` otherwise), `map`, `filter`, `join`, `count` and `isEmpty` on lists, `==`, `!=`, `and`, `or`, `not`, a nested `quote { }`, `let` names written before the call and the annotation's parameters. A splice that cannot be filled in, or generated code that does not parse, is an error at the annotation's code.

```kotlin
annotation Describe(prefix: String = "a") on Type {
    comptime fun apply(target: TypeDecl) {
        let names = target.fields.map { f -> f.name }
        target.addMethod(quote {
            fun describe(): String = "$prefix ${target.name} with ${names.join(", ")}"
        })
        target.addStaticMethod(quote {
            fun make($(target.constructor.params.map { p -> quote { ${p.name}: ${p.type} } })): ${target.name} =
                ${target.name}($(target.constructor.params.map { p -> p.name }))
        })
    }
}
```

**Generated types and declarations, as compiled today.** `target.addNestedType(quote { ... })` adds a class, a value or an enum inside the type, named `Point.Builder` outside it and `Builder` in its own members, and `target.addDeclaration(quote { ... })` adds declarations to the target's package: types, functions, constants. Both are made before any signature is read, so the program names them like declarations written by hand, and they are seen from the file of the type, with its imports. One of the same name written by hand in that file (inside the type, for a nested one) replaces the generated one. A composed annotation brings what its parts generate.

```kotlin
annotation Table(name: String) on Type {
    comptime fun apply(target: TypeDecl) {
        target.addDeclaration(quote {
            pub value ${target.name}Row($(target.fields.map { f -> quote { pub ${f.name}: ${f.type} } })) {
                pub fun table(): String = "$name"
            }
        })
    }
}
```

**Testing and seeing it, as compiled today.** `assertCompiles(source)`, `assertCompileError(source, contains, at)` and `assertCompileWarning(source, contains, at)` compile the snippet, a string the compiler knows, while the test is checked, with the declarations of the test's package in scope (its imports of other packages not yet). `dovy expand <file>` prints the file followed by the types, declarations and members its annotations generated with `quote`, marked `// Generated by @Name`: nested types in an `extend` block each, members in one block per type and annotation. The functions of the file that annotations wrap follow in comments, each with its annotations, the outermost first: a wrapper has no text of its own.

**Debugging generated methods, as compiled today.** The code of a method made with `quote` has the positions of the quote's own lines, in the file that declares the annotation: each statement is at the line of the quote it is written on, and what a splice puts in is at the splice. So a debugger shows the quote as the method's source: a breakpoint set on a line of the quote stops in the generated method of each type the annotation is written on, stepping goes through the quote's statements one line at a time and back to the caller, and the method's locals are shown with their values (20.2). A panic or a stack trace inside the method names that line too. The method itself is still declared at the annotation's use, where its errors are reported. The members the compiler writes itself for `@Data`, `@Builder`, `@Derive` and `@Soa` have a source too: a build writes their Dovy text in one file beside its output, `generated/NAME.generated.dovy`, and their code has its positions there (20.2). A breakpoint on the line of `@Builder` or `@Data` stops in each member written for it, in that file; stepping goes through its statements one line at a time, with its locals, and back to the caller in the program's own file. `==` and `hash` of `@Data` are made by the compiler without Dovy code: they stop at the annotation and are stepped over as one line. So are wrappers and what the standard annotations generate. Only the Rust compiler does this today; the one written in Dovy keeps these members at the line of the annotation's use.

**Status:** declaring annotations, `apply` with checks on functions and types, registries, `wrap`, `@Derive`, the reflection of 13.5, `quote` with generated methods, static methods, nested types and package declarations (`run/quote_methods`, `run/quote_types`), `finish` over every use (`run/annotation_finish`, `errors/annotation_finish`), `emitResource`, `assertCompiles`, `assertCompileError`, `assertCompileWarning`, `assertExpands` and `dovy expand` are done in both compilers. Checks on generic and nested types (`run/annotation_generic`, `errors/annotation_generic`), and on functions, their bodies and their package (`errors/annotation_reads`), are done too, as are generated members and declarations in the editor.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

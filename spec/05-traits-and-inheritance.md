# 5. Traits and inheritance

[Back to the index](../SPEC.md)

## 5.1 The model in one table

In many object-oriented languages, `extends` and `implements` do several jobs at once. Dovy gives each job one tool.

| Need | Tool | Usable by |
|---|---|---|
| An abstract type: a contract, shared behaviour, and optionally shared state | `trait` | values, classes, enums |
| A closed set of alternatives | `enum` | |
| Reuse another object's implementation | Delegation with `by` | values, classes |
| Specialize a concrete class | `open class` | classes |
| Build a type out of several parts | Many traits, and delegation to several parts | values, classes |

**A class has at most one superclass.** There is no multiple inheritance of classes. Composing many classes is done with traits and with delegation to several parts, and [5.7](#57-inheritance-and-composition) states the whole model and the reasons in one place.

**Interfaces and abstract classes are one construct: `trait`.** *(Locked, 2026-12-06)* There is no `interface` keyword and no `abstract` keyword. An interface with default methods and an abstract class differ only in whether they hold fields, and a Dovy trait may do either.

Everything else in this chapter is **Locked** as well.

## 5.2 Traits

```kotlin dovy
trait Shape {
    get name: String                                  // required property
    fun area(): f64                                   // required method: no body
    fun describe() = "$name with area ${area()}"      // default method: has a body
}

value Circle(radius: f64) : Shape {
    get name = "circle"
    fun area() = PI * radius * radius
}
```

A trait may contain:

| Member | Form | Implementing type |
|---|---|---|
| Required method | `fun area(): f64` | Must provide it |
| Default method | `fun describe() = ...` | May replace it with `override` |
| Required property | `get name: String` | Provides a field or a `get` of that name |
| Default property | `get label = name.upper()` | May replace it |
| Required static function | `static fun parse(s: String): Self?` | Must provide it |
| Required static property | `static get symbol: String` | Provides a `static get` of that name |
| Fields | In the trait's header | Inherits them; see below |
| Constants | `static const MAX: Int = 12`, `static lazy let` | Shares the trait's one value |
| Nested types | nested declarations | Names them `Trait.Name` |

Rules:

- A trait cannot be instantiated.
- A type lists the traits it implements after `:`, and may implement any number.
- A trait may extend other traits: `trait Sortable<T> : Eq, Ord`. Implementing it implements them too, so the type provides their required members as well; a bound or an `any` of the trait reaches every inherited member, and an `any` of a trait converts to an `any` of a trait it extends. A trait extends another at most once, and never itself.
- A required method that changes its receiver is declared `mut fun`. A value type implements it with a `mut fun`, so calling it needs a `var` or an `inout` parameter; a class implements it with a plain method. A member declared without `mut` cannot be implemented by a `mut fun`, since code holding the trait may call it on a `let`.
- A trait member that returns `any T` may be implemented by a method returning a concrete type that implements `T`: `fun iterator(): any Iterator<T>` is met by `fun iterator(): ListIterator<T>`, so code using the concrete type keeps the concrete result and pays no box.
- A trait may have type parameters: `trait Repository<T, Id>`.
- A member that must not be replaced is written as an extension function on the types that implement the trait, `fun T.id<T: Shape>() = name.lower()`, which is dispatched statically ([3.8](03-bindings-and-functions.md#38-extension-functions)).
- A static function of a trait is called on a type: on the implementing type, `Celsius.parse(s)`; on a type parameter bound by the trait, `T.parse(s)`, which a generic function calls once per type it is expanded for; and on `Self` in the trait's own default members, `Self.parse(s)`, or by its bare name. It has no `self`, so it is never `mut`, and a value of the trait does not reach it: `x.parse(s)` on a `T` is refused, and a trait with a static function cannot be used with `any`. A static function with a body is a default, which an implementing type may replace with `override static fun`.
- A static property, `static get symbol: String`, is read like a static function is called, without parentheses: `Meters.symbol`, `T.symbol`, `Self.symbol` or `symbol` in the trait's own members. A type provides it with a `static get` of its own; one with a body is a default, replaced with `override static get`. On a type parameter, the names reflection reads (`T.name`, `T.kind`, `T.fields` and the others of [13.5](13-annotations-and-comptime.md#135-reflection)) are reflection's, so a static property cannot take them.
- A type declared inside a trait (`pub enum Kind { Round, Angular }`) is namespaced by it as by a type (4.6): the trait's own members and the types nested in it name it by its short name, `Kind`; everywhere else, the types implementing the trait included, it is `Shape.Kind`, in types, constructor calls, variants and patterns. Without `pub` it is private to the trait, so a type that a required member's signature names is usually `pub`. It does not see the trait's type parameters or `Self`.
- A trait's `static const` and `static lazy let` are values of the trait itself, the same whatever implements it, so their type cannot name the trait's type parameters or `Self`. As in a type (4.5), the trait's own members name them by their short name and code elsewhere through the trait, `Shape.MAX_SIDES`; one without `pub` or `internal` is private to the trait. A trait extending it reads its visible ones by their short name too. An implementing type does not inherit them: `Square.MAX_SIDES` is not a member. They are computed once and never assigned, and there is no `static var` or `static let`.
- Status: implemented: required members, defaults, properties, `mut fun`s, traits extending traits, type parameters, static functions (`run/trait_static_functions.dovy`, `errors/trait_static_functions.dovy`), static properties (`run/trait_static_properties.dovy`, `errors/trait_static_properties.dovy`), constants (`run/trait_constants.dovy`, `errors/trait_constants.dovy`) and nested types (`run/trait_nested_types.dovy`, `errors/trait_nested_types.dovy`). A trait with one required method and no state is implemented by a lambda where the trait is expected: each such trait has a hidden class, declared next to it, that holds the function and calls it (`run/trait_lambda.dovy`), the prelude's (`Closeable`, `Iterable`) and one whose parents give only defaults included (`run/trait_lambda_more.dovy`). A lambda without parameters is written `{ -> ... }`, since a bare block where a trait is expected stays a block. Not for a trait with annotations, modifiers, a `where` clause, nested types or defaults of its type parameters, or for a required method with modifiers (a `mut fun` cannot be called through `any`, which is all a lambda gives), type parameters of its own, `Self` (the hidden class, which a lambda cannot name), or an `inout`, `lazy`, variadic or default parameter; both compilers declare the hidden classes and check the lambdas. A trait's `mut fun` default called on a value needs a `var`, as a type's own `mut fun` does.

## 5.3 Traits with state

A trait may declare fields in a header, exactly like a class. This is what other languages call an abstract class.

```kotlin dovy
trait Entity(id: Int, var version: Int = 0) {
    fun table(): String                               // required

    mut fun touch() {
        version += 1
    }

    init {
        require(id > 0, "invalid id")
    }
}

class Customer(id: Int, var name: String) : Entity(id), Auditable {
    fun table() = "customers"
}

value Sku(id: Int, code: String) : Entity(id) {
    fun table() = "skus"
}
```

- The implementing type passes the trait's header arguments after the trait name.
- The trait's fields become part of the implementing type's own layout, placed first. Access is as fast as for the type's own fields.
- Values may implement a trait with state. This is something an abstract class cannot offer to a record in most languages.
- A trait with state may have `init` blocks. Its fields are private to the trait unless marked `protected` or `pub` ([chapter 6](06-visibility.md#62-rules)).
- A trait method that changes the trait's fields is a `mut fun`. On a value it needs a `var`, like any `mut fun`: `var s = Sku(1, "A"); s.touch()`. On a class it is an ordinary method.

- Status: implemented in both compilers (`run/trait_fields.dovy`, `run/trait_fields_init.dovy`, `errors/trait_fields.dovy`, `errors/trait_fields_use.dovy`). Each trait with fields has a hidden value type holding them and a function computing them from its header arguments, which runs its `init` blocks; an implementing type's constructor calls it first, and a header parameter named like a trait field is passed on, as to a superclass (5.6). The trait's own members read a field through a required property of its name and write a `var` field through a hidden required setter, which each implementing type provides from its own field, so `any Entity` and a `T: Entity` reach the fields too. A type that takes them is refused a superclass, a second trait with fields, an enum's place, or delegation of the trait (`Entity by part`); a trait without fields refuses arguments. Not yet: fields declared in a trait's body, and a trait with fields extending another or reached only through a trait that extends it.

**One line of state.** A type may implement many traits, but may inherit fields from only one parent: either one trait with state or, for a class, one superclass. That parent may itself have a single parent with state, forming a line. This keeps field offsets fixed and removes the diamond problem.

```kotlin dovy
class A : Entity(1), Auditable, Ord                // fine: one parent with state
class B : Entity(1), Timestamped(now())            // error if both Entity and Timestamped have fields
```

### Traits from lambdas

A trait with exactly one required method and no state can be implemented by a lambda wherever that trait is the expected type:

```kotlin dovy
trait Comparator<T> {
    fun compare(a: T, b: T): Int
}

let byName: any Comparator<User> = { a, b -> a.name.compare(b.name) }
users.sortedWith(byName)
```

The lambda becomes a small hidden type that implements the trait, so callers that take the trait accept both lambdas and full implementations.

## 5.4 Implementing and overriding

```kotlin dovy
trait Greeter {
    fun name(): String
    fun greet() = "Hello, ${name()}"
}

class Pirate : Greeter {
    fun name() = "Anne"                           // implementing: no keyword
    override fun greet() = "Ahoy, ${name()}"      // replacing a default: `override`
}
```

- Providing a required member needs no keyword.
- Replacing an existing implementation requires `override`. That covers a trait default, a delegated method and a superclass method. A reader can see every place where inherited behaviour is changed.
- `super.greet()` calls the implementation being replaced.

### When two parents supply the same member

A type can receive an implementation of a member from several places: a superclass, the defaults of its traits, and its delegates (5.5). The rules are the same for every combination, and none of them depends on the order in which parents are listed:

1. **A requirement never conflicts.** A required member with no body is satisfied by any one implementation that reaches the type, from any parent.
2. **A more specific implementation wins.** If trait `B` extends trait `A` and overrides `A`'s default, a type that has both gets `B`'s. The same holds for a superclass method that overrides a trait default.
3. **Otherwise, two implementations are a conflict, and the type must override the member.** The compiler names both sources. Inside the override, `super<Greeter>.greet()` calls one trait's default, `super.greet()` calls the superclass, and a delegate is called through its field.
4. **Two members with the same name and different signatures** cannot both be implemented, because one name means one function ([3.5](03-bindings-and-functions.md#35-overloading)). The type implements one trait itself and offers the other through a small adapter: `fun asPlayer(): any Player = PlayerView(self)`.

```kotlin dovy
trait Swimmer {
    fun move() = "swims"
}

trait Walker {
    fun move() = "walks"
}

class Duck : Swimmer, Walker {
    override fun move() = "${super<Walker>.move()}, then ${super<Swimmer>.move()}"   // required: both supply move()
}
```

## 5.5 Delegation

```kotlin dovy
trait Repo {
    fun find(id: Int): User?
    fun save(user: User)
    fun count(): Int
}

class CachedRepo(inner: any Repo, cache: Cache) : Repo by inner {
    override fun find(id: Int) = cache.get(id) ?? inner.find(id)
}
```

`Repo by inner` implements `Repo` by forwarding every member to `inner`, except those overridden. It covers most uses of "extend a class to reuse its code" with no coupling to a base class, and works for values as well as classes.

A type may delegate several traits, each to its own part, which is how one type is composed out of many classes:

```kotlin dovy
trait Drivable {
    fun start()
    fun speed(): f64
    fun status() = "moving at ${speed()} km/h"
}

trait Playable {
    fun play(station: String)
    fun status() = "radio on"
}

class Engine(var rpm: Int = 0) : Drivable {
    fun start() { rpm = 800 }
    fun speed() = f64(rpm) / 40.0
}

class Radio(var station: String = "") : Playable {
    fun play(station: String) { self.station = station }
}

pub class Car(engine: Engine, radio: Radio) : Drivable by engine, Playable by radio {
    override fun status() = "${engine.status()}, ${radio.status()}"     // both parts supply status()
}

let car = Car(Engine(), Radio())
car.start()                     // forwarded to the engine
car.play("Jazz FM")             // forwarded to the radio
print(car.status())             // moving at 20 km/h, radio on
```

Rules:

- **What may be delegated.** `T by x` requires `T` to be a trait and `x` to be a header field of the type, not `var`, whose type implements `T`. A class is never delegated as such: delegation forwards a trait, so the parts are always reached through a contract. The field may have a concrete type, `engine: Engine`, and then forwarding calls are direct and inlined; or a trait type, `inner: any Repo`, and then they go through the part's method table.
- **What is forwarded.** Every member of `T`, and of the traits `T` extends, that the type does not implement itself. Members of the part that are not in `T` are not forwarded: `Car` gets `start()`, not `Engine.rpm`.
- **Overriding.** An `override` in the type replaces a forwarded member. The part is still reached through its field, `engine.status()`, so the override can add to the part's behaviour rather than replace it.
- **Conflicts.** When two parts, or a part and a trait default or a superclass, supply the same member, the type must override it (rule 3 of 5.4). There is no implicit winner.
- **Delegation is not inheritance.** A part keeps its own `self`. When `Engine.status()` calls `speed()`, it calls the engine's `speed()`, never an override written in `Car`. This is what keeps a part's behaviour the same wherever it is used, and it is the difference from a superclass, whose `open` methods can be overridden from below.
- **Visibility.** Forwarded members are the members of `T`, so they have the visibility `T`'s members have in the type (chapter 6). The field holding the part keeps its own visibility, private by default: callers of `Car` can call `car.start()` but cannot reach `car.engine` unless it is marked.
- **State and layout.** Each part keeps its own fields. A class part is a reference; a value part is stored inline in the type. Since parts are separate, any number of them may have state, which the one line of inherited state (5.3) does not allow.
- **Subtyping.** `Car` is a subtype of `Drivable` and `Playable`, not of `Engine` or `Radio`.
- Status: implemented: forwarding to a part of a concrete type, of an `any` type or of a value type, the traits the delegated trait extends, properties, generic traits, `override`, and the conflict between two parts (`run/delegation.dovy`, `errors/delegation.dovy`). A field of a value is never `var`, so any field of a value may hold a part. Not yet: forwarding a member with type parameters of its own, or with an `inout`, `lazy`, variadic or default parameter; a part whose type does not implement the trait is reported at the type's name as the member the part lacks.

## 5.6 Class inheritance

```kotlin dovy
open class Account(id: Int, var balance: Money) {
    open fun fee(): Money = Money(0)

    pub fun withdraw(amount: Money) {            // final: cannot be overridden
        balance -= amount + fee()
    }
}

class PremiumAccount(id: Int, balance: Money, limit: Money) : Account(id, balance) {
    override fun fee() = Money(0)
}

class BasicAccount(id: Int, balance: Money) : Account(id, balance) {
    override fun fee() = Money(1)
}
```

- **Single inheritance.** A class has at most one superclass, and any number of traits.
- **Closed by default.** A class can be extended only if it is `open`. A method or property of a class can be overridden only if it is `open`. Everything else is final, which lets the compiler call it directly and inline it.
- **A class is always concrete.** A type that leaves members unimplemented is a trait.
- **Values and enums cannot be extended.** A value's size must be known to store it inline.
- **A subclass of a `shared class` is shared.**
- **Construction.** The superclass's constructor runs first, with the arguments in the header, `: Account(id, balance)`. A header parameter named like an inherited field passes the value on; it cannot be `var` again.
- **Overriding.** `override` must name an `open` member with the same signature, and keeps its visibility. Replacing a member without `override` is an error. In an `open` class an override stays open below. A method with type parameters of its own cannot be `open`. `super.fee()` calls the superclass's version directly; `super<Polite>.greet()` picks a trait's default when two parents supply one. `protected` members are visible in every descendant.
- **Dispatch.** A call to an `open` method that something below overrides goes through the class's method table; every other call is direct. A subclass converts to its superclass implicitly, and an open class keeps its overrides when used as `any Trait`.
- **Closing.** A `Closeable` line closes once: `close()` overridden below runs once even when it calls `super.close()`.
- Status: implemented: open classes and members, inherited fields, parent construction, overrides, `super` and `super<T>` calls, virtual dispatch, upcasts and closing along a line. The subclass's field initializers and `init` blocks read an inherited field that is not private by its name, and change it when it is a `var`; a header parameter of the same name wins (`run/inherited_fields.dovy`). `show()`, and so `print` and string templates, name the instance's own class: the generated `show()` of an open class is open, and each subclass's, generated or written, replaces it (`run/dynamic_show.dovy`).

## 5.7 Inheritance and composition

This section is normative and states the whole model in one place.

| A type may have | How many | State |
|---|---|---|
| A superclass (`open class`) | At most one, and only a class may have one | Yes |
| Traits without state | Any number | No |
| A trait with state | At most one, and not together with a superclass (one line of state, 5.3) | Yes |
| Delegated parts (`T by field`) | Any number | Yes, each part its own |

**There is no multiple inheritance of classes.** `class C : A(), B()` with two classes is a compile error, whose message points to traits and delegation.

Why one superclass, and not several:

- **No ambiguity to resolve.** With two superclasses that share an ancestor, a call may reach the same method along two paths, and the ancestor's fields may exist once or twice. Languages that allow it need a linearization rule to decide which method runs, and the answer changes when a base class adds a method far away. Dovy's conflict rule (5.4) has no order: two implementations of one member are always a compile error until the type says which one it wants.
- **Fixed layout, fast code.** With one line of state, every field sits at an offset known at compile time, in the type and in all its subtypes, so a field read is one load and a non-`open` call is direct. Several state-carrying bases would need adjusted pointers or a lookup on every access.
- **Less fragility.** A subclass depends on how its superclass calls its own methods. Each extra superclass multiplies those hidden dependencies. Parts reached by delegation keep their own `self`, so changing one part cannot change how another behaves.

What multiple superclasses are usually wanted for, and the Dovy form:

| Need | Dovy |
|---|---|
| Shared behaviour from several sources, as with mixins | Several traits with default methods and properties (5.2) |
| Reuse of several existing classes, each with its own state | Delegation to several parts (5.5): `class Car(engine: Engine, radio: Radio) : Drivable by engine, Playable by radio` |
| One reusable base with fields, specialized | One `open class`, or one trait with state |
| Shared fields declared once for unrelated types | One trait with state; if a second set is needed, a part holding it |

Delegation gives the composition of many classes that several superclasses promise, with each part's state and behaviour intact, every conflict resolved explicitly, and no change in cost: a forwarded call to a part of a concrete type compiles to a direct call.

## 5.8 Closed hierarchies

A set of alternatives known in advance is an `enum`, not a class hierarchy. `match` then checks that every case is handled.

```kotlin dovy
enum Payment {
    Card(number: String, expiry: YearMonth)
    Transfer(iban: String)
    Cash
}
```

An enum variant may wrap an existing type when the alternatives are large or defined elsewhere: `enum Shape { Round(Circle), Boxy(Rect) }`.

## 5.9 Using a trait as a type: `any`

```kotlin dovy
fun render(shapes: List<any Shape>) { ... }           // any mix of shapes; dynamic dispatch
fun largest<T: Shape>(shapes: List<T>): T? { ... }    // one concrete type; static dispatch
```

- As a bound on a type parameter, a trait costs nothing at run time.
- As a type, written `any Shape`, it accepts any implementing type and dispatches through a method table. A value stored as `any Shape` is boxed. The bare trait name is never a type, so the cost is always visible ([2.14](02-types.md#214-traits)).
- `x is Circle` narrows, `x as Circle` fails on mismatch, `x as? Circle` gives null.
- An `any` is read-only: its `mut` members cannot be called through it. Copies of an `any` share one box, so changing a value inside it would change every copy, which value semantics forbids. Code that changes a value through a trait takes a type parameter, `fun fill<L: MutableIndexed<Int>>(xs: inout L)`, which is also faster. The cursor a `for` loop makes for itself is the one exception, since nothing else holds it.

## 5.10 Cost

A call to an overridable method goes through the type's method table. A Dovy program is compiled as a whole into one binary, so a release build knows every implementation that exists and turns the call into a direct one whenever there is only one candidate. A virtual machine needs a JIT and a run-time guard to do the same.

## 5.11 Migration mapping

| Source | Dovy |
|---|---|
| Java `interface`, PHP `interface`, Python `Protocol` or `ABC` without fields | `trait` |
| Java `abstract class`, PHP `abstract class`, Python `ABC` with fields | `trait` with state |
| Java `class A extends B` where `B` is concrete | `open class B`, `class A : B(...)` |
| Java `final` method or class | The default; nothing to write |
| Java `sealed interface` with records, Kotlin `sealed class` | `enum` |
| Python mixin with no state, PHP `trait` without properties | `trait` |
| PHP `trait` with properties | `trait` with state where the one-line rule allows it, delegation otherwise |
| Python multiple inheritance with state | Delegation to one part per base class when the bases do not override each other; otherwise `compat.py` objects with Python's method resolution order |

The compiler lints an `open class` that has no fields and is never instantiated, and suggests a trait.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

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
| Fields | In the trait's header | Inherits them; see below |
| Constants and nested types | `const`, nested declarations | |

Rules:

- A trait cannot be instantiated.
- A type lists the traits it implements after `:`, and may implement any number.
- A trait may extend other traits: `trait Sortable<T> : Eq, Ord`.
- A trait may have type parameters: `trait Repository<T, Id>`.
- A member that must not be replaced is written as an extension function on the trait, `fun Shape.id() = name.lower()`, which is dispatched statically.

## 5.3 Traits with state

A trait may declare fields in a header, exactly like a class. This is what other languages call an abstract class.

```kotlin dovy
trait Entity(id: Int, var version: Int = 0) {
    fun table(): String                               // required

    fun touch() {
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
- If two traits supply a default for the same member, the type must override it. `super<Greeter>.greet()` selects one of them.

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

## 5.7 Closed hierarchies

A set of alternatives known in advance is an `enum`, not a class hierarchy. `match` then checks that every case is handled.

```kotlin dovy
enum Payment {
    Card(number: String, expiry: YearMonth)
    Transfer(iban: String)
    Cash
}
```

An enum variant may wrap an existing type when the alternatives are large or defined elsewhere: `enum Shape { Round(Circle), Boxy(Rect) }`.

## 5.8 Using a trait as a type: `any`

```kotlin dovy
fun render(shapes: List<any Shape>) { ... }           // any mix of shapes; dynamic dispatch
fun largest<T: Shape>(shapes: List<T>): T? { ... }    // one concrete type; static dispatch
```

- As a bound on a type parameter, a trait costs nothing at run time.
- As a type, written `any Shape`, it accepts any implementing type and dispatches through a method table. A value stored as `any Shape` is boxed. The bare trait name is never a type, so the cost is always visible ([2.14](02-types.md#214-traits)).
- `x is Circle` narrows, `x as Circle` fails on mismatch, `x as? Circle` gives null.

## 5.9 Cost

A call to an overridable method goes through the type's method table. A Dovy program is compiled as a whole into one binary, so a release build knows every implementation that exists and turns the call into a direct one whenever there is only one candidate. A virtual machine needs a JIT and a run-time guard to do the same.

## 5.10 Migration mapping

| Source | Dovy |
|---|---|
| Java `interface`, PHP `interface`, Python `Protocol` or `ABC` without fields | `trait` |
| Java `abstract class`, PHP `abstract class`, Python `ABC` with fields | `trait` with state |
| Java `class A extends B` where `B` is concrete | `open class B`, `class A : B(...)` |
| Java `final` method or class | The default; nothing to write |
| Java `sealed interface` with records, Kotlin `sealed class` | `enum` |
| Python mixin with no state, PHP `trait` without properties | `trait` |
| PHP `trait` with properties | `trait` with state where the one-line rule allows it, delegation otherwise |
| Python multiple inheritance with state | `compat.py` objects with Python's method resolution order |

The compiler lints an `open class` that has no fields and is never instantiated, and suggests a trait.

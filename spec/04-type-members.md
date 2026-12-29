# 4. Type members

[Back to the index](../SPEC.md)

This chapter covers what goes inside `value`, `class`, `enum` and `trait` declarations: fields, construction, methods, properties, static members and nested types. Everything here is **Locked**.

## 4.1 Fields

### Header fields

```kotlin dovy
value Money(amount: Decimal, currency: String = "EUR")

class User(pub id: Int, pub var name: String, pub var email: String? = null)
```

The parameters in the header are the fields, and the header is the constructor. A header field may have a default value.

| In a | Written | Meaning |
|---|---|---|
| `value` | `x: T` | Mutable when the binding holding the value is `var` |
| `class` | `x: T` | Immutable |
| `class` | `var x: T` | Mutable |

Class fields, like every member, are private unless marked ([chapter 6](06-visibility.md)): `pub var name: String`. The fields of a value take the visibility of the value.

### Body fields

A class may declare more fields in its body, each with an initializer:

```kotlin dovy
class Cache(capacity: Int) {
    var entries: Map<String, Entry> = [:]   // private: no modifier
    let createdAt = Instant.now()
    lazy let index = buildIndex()           // computed on first access
    weak var owner: Session? = null         // does not keep the session alive
}
```

- A value type declares all its fields in the header, so that its layout and its generated `copy` and equality are visible in one place.
- `lazy let` runs its initializer on first access and stores the result.
- `weak var` holds a reference that does not count. It reads as null once the object is gone. Its type must be a nullable class type.
- Status: `lazy let` fields are implemented in classes: each keeps its value in a hidden field, empty until the first read, and is read through a getter that computes it then; a `pub` one writes its type, and one with a setter is an error (`run/setters_lazy_fields.dovy`, `errors/setters_lazy_fields.dovy`). The value is computed by the fiber that reads it first, as any method of the class runs; a `shared class` serializes it like its other members, so its `lazy let` may be `pub` where a `var` may not (`run/shared_lazy_field.dovy`).

## 4.2 Construction

```kotlin dovy
let m = Money(Decimal("9.99"))
let u = User(id = 1, name = "Ada")
```

There is no `new`. Arguments follow the rules of function calls, including names and defaults.

### Validation and setup

```kotlin dovy
value Percent(raw: Int) {
    init {
        require(raw in 0..100, "percent out of range: $raw")
    }
}
```

`init` blocks run after the header fields are set, in the order written. A failed `require` fails construction.

### Alternative constructors

There is one constructor per type. Other ways of building an instance are static functions with a name that says what they do:

```kotlin dovy
value Point(x: f64, y: f64) {
    pub static fun origin(): Point = Point(0, 0)
    pub static fun polar(radius: f64, angle: f64): Point = Point(radius * cos(angle), radius * sin(angle))
}

let p = Point.polar(1, PI / 2)
```

### Restricting construction

```kotlin dovy
pub(read) value Email(raw: String) {
    pub static fun parse(text: String): Email? =
        if text.contains("@") then Email(text) else null
}
```

`pub(read)` lets everyone use and read an `Email` while only the type itself can construct it ([chapter 6](06-visibility.md#62-rules)). Here an `Email` can be created only through `parse`.

### Order of construction

1. Parent state, if the type has a stateful trait or a superclass ([chapter 5](05-traits-and-inheritance.md)).
2. Header fields.
3. Body fields and `init` blocks, top to bottom.

Until step 3 is finished, the object cannot be passed anywhere and no overridable method can be called on it. The compiler enforces this, which removes the classic bug where an overridden method runs on a half-built object.

## 4.3 Methods

```kotlin dovy
class Account(id: Int, var balance: Money) {
    pub fun deposit(amount: Money) {
        balance += amount                  // fields are in scope; self.balance also works
    }
}

value Vec(x: f64, y: f64) {
    pub fun dot(other: Vec): f64 = x * other.x + y * other.y

    pub mut fun normalize() {
        let len = sqrt(dot(self))
        x /= len
        y /= len
    }
}
```

- `self` is implicit. Members are used by name; write `self.x` only to disambiguate from a local.
- A method of a value that changes it is declared `mut fun`, and can be called only on a `var`. The call site needs no marker: `v.normalize()`.
- A list that is an element of a list is changed where it is: `grid[i][j] = v` and `next[u].add(v)` call the `mut fun` on the element itself, at any depth (`cube[i][j][k] = v`), when the outermost list is a `var` or a field that can be assigned. The arguments are evaluated first, then each list on the way is checked for its index and, if another list shares its block, copied, exactly as `grid[i] = row` would: lists that shared the rows keep what they had. A `mut fun` that takes a function (`removeWhere`, `sort` with a comparison) cannot be called this way, because the function could change the list around the element while it runs; take the element out into a `var`, change it and store it back. An element of a list that a call returned cannot be changed, since the change would be lost (`run/element_lists.dovy`, `errors/element_lists.dovy`).
- Methods of a class may change `var` fields freely.

## 4.4 Properties

```kotlin dovy
value Rect(width: f64, height: f64) {
    pub get area: f64 = width * height
    pub get isSquare: Bool = width == height
}

class Thermostat(pub var celsius: f64) {
    pub get fahrenheit: f64 = celsius * 9 / 5 + 32
    set fahrenheit(f) {
        celsius = (f - 32) * 5 / 9
    }
}

let t = Thermostat(20)
t.fahrenheit = 86         // calls the setter
print(t.celsius)          // 30
```

- `get name = expr` declares a computed property, read as `x.name` with no parentheses. A longer body uses a block: `get name: T { ... }`.
- `set name(v) { ... }` makes it assignable.
- A property is computed on every access. Use `lazy let` to compute once.
- From outside, a property and a field look the same, so a field can later become a property without changing callers.

### No getters and setters

Dovy has no getter and setter methods and no annotations that generate them. A field is read and written directly, and every need that accessors usually serve has a shorter form:

| Need | Written |
|---|---|
| Readable everywhere, writable only inside the type | `pub(read) var balance: Money` ([chapter 6](06-visibility.md)) |
| Readable everywhere, never reassigned | `pub let id: Int`, or `pub id: Int` in the header |
| A value derived from other fields | `get area = width * height` |
| Checking or reacting to every write | A guard on the stored field, below |
| Computing once, on first use | `lazy let` |

A `set` block whose name is a stored field guards that field. Inside it, `field` is the storage:

```kotlin dovy
class Person(pub name: String, pub var age: Int) {
    set age(v) {
        require(v in 0..150, "age out of range: $v")
        field = v
    }
}

let p = Person("Ada", 36)
p.age = 37                // runs the guard
```

The guard runs on every write, including the value passed to the constructor. Callers still write `p.age = 37`, so a guard can be added later without changing them.

A write is an assignment, alone or in one that takes a tuple apart (`(p.age, n) = (38, 1)`), a change by a function that takes the field `inout` (`birthday(&p.age)`), a write by reflection (`x.set(field, 37)`, `reflect(p).set("age", 37)`), and a change of a part of the field: `c.pair.0 = 9`, `c.point.x += 1`, `c.list.add(1)`, `c.map["a"] = 1`. For the last three, the change is made in a copy of the field's value, and the guard is then given the new value whole. The copy is made last, after the index, the arguments and the right side are computed: in `c.map["a"] = c.next()`, what `next()` changes in `c.map` is kept. A guard that fails leaves the field as it was.

A guard that only tests the count of a `List`, a `Map` or a `Set`, and then stores it, costs no copy for `add`, `list[i] = x` and `map[k] = x`: the element is added in place, and taken back where the guard refuses it. Its body is `require` calls that compare `x.count` with numbers, joined by `and`, or say `not x.isEmpty`, then `field = x`:

```kotlin
class Team(pub var names: List<String>) {
    set names(x) {
        require(x.count <= 1000, "a team of ${x.count} is too large")
        field = x
    }
}
```

Any other guard has a cost for a collection: each change copies it, and `dovy check --costs` ([33.1](33-costs-states-compatibility.md#331-costs-made-visible)) names the copy. So does the guard of an `open class`, which a subclass may replace, that of a `shared class`, and that of a field with a constraint or a condition. To make many changes, make them in a `var` and assign it once:

```kotlin
var names = team.names
for n in arrived {
    names.add(n)
}
team.names = names        // the guard runs once
```

**Status:** setters and guards are implemented in classes (`run/setters_lazy_fields.dovy`, `errors/setters_lazy_fields.dovy`). A setter is a method `Type.name$set` taking the new value, with the type of its property or field, which must be written. `x.name = v` calls it, and `x.name op= v` reads the property once, on `x` evaluated once, then calls it. Every write of a guarded field goes through its guard, inside the class too, except the guard's own writes of the field (`field`, or the field by name on `self`); the constructor runs the guards of the class and of its superclasses after the fields are stored, in field order. A guard that only tests a count is run without a copy (`check/guard_count.rs`, `run/guards_count_in_place.dovy`). `x.name ??= v` evaluates `x` once and calls the setter only when the property is null (`run/setter_null_assign.dovy`). Not yet: modifiers (`override`, `open`) on a setter.

A method with no parameters keeps its parentheses. The convention: a property for something that is cheap and has no side effects, a method for anything else.

## 4.5 Static members

```kotlin dovy
value Color(r: u8, g: u8, b: u8) {
    pub static const BLACK: Color = Color(0, 0, 0)
    pub static lazy let palette: List<Color> = loadPalette()    // initialized on first use
    pub static fun hex(code: String): Color? { ... }
}

Color.BLACK
Color.hex("#ff8800")
```

`static` members belong to the type, not to an instance. `static const` is computed by the compiler and `static lazy let` follows the rules of a top-level `lazy let` ([3.2](03-bindings-and-functions.md#32-constants-and-top-level-bindings)). There are no companion objects and no static initializer blocks.

A type has no `static var` and no `static let`: what a type holds is fixed (`static const`) or computed once (`static lazy let`); state that changes lives in a `shared class` or an `Atomic` held by a `static lazy let`. A constant in a type is always written `static const`. Like a top-level declaration, a `pub` static member writes its type. A static member without `pub` is private to its type. Inside the type, static members are named by their short name (`BLACK`); outside, through the type (`Color.BLACK`).

**Status:** implemented in classes, value types and enums (`run/static_members.dovy`, `errors/static_members.dovy`): `static const` is evaluated at compile time like a top-level `const`, `static lazy let` is initialized on first read, once, as a top-level `lazy let`. Assigning either is an error.

## 4.6 Nested types

```kotlin dovy
class Parser(source: String) {
    pub enum Token { Number(Int), Plus, Minus, End }
    value Position(line: Int, column: Int)        // private to Parser
}

let t: Parser.Token = Plus
```

A type declared inside another is namespaced by it. It has no hidden reference to an instance of the outer type; if it needs one, it takes it as a field.

- Inside the outer type (its members and the other types nested in it), a nested type is named by its short name: `Token.Plus`, `Position(1, 1)`. Elsewhere it is `Parser.Token`, in types, constructor calls (`Graph.Edge(7, 8)`), variants and patterns (`Parser.Token.Number(n)`). Nesting goes to any depth, and an enum or a value can hold types too.
- A nested type without a modifier is private to its outer type: `Parser.Position` outside `Parser` is an error. A `pub` one is seen wherever the outer type is, and an import of the outer type brings it along.
- Its name is `Outer.Inner` in messages and in generated `show()`: `Graph.Edge(from=1, to=2)`.
- A trait may be declared inside a type the same way, and is named by the same rules: `Visitor` inside `Parser`, `Parser.Visitor` elsewhere, as a parent, a bound or `any Parser.Visitor`. Its own members see the types around it by their short names.
- Status: implemented in both checkers (`run/nested_types.dovy`, `errors/nested_types.dovy`, `run/nested_traits.dovy`, `errors/nested_traits.dovy`). A nested type does not see the outer type's type parameters.

## 4.7 Extending a type

```kotlin dovy
extend Point : Show {
    fun show() = "($x, $y)"
}

extend List<Int> {
    fun mean() = if isEmpty then 0.0 else f64(sum()) / f64(count)
}
```

`extend` adds methods, properties, static members and trait implementations to an existing type, including types from other packages and built-in types. It cannot add fields and cannot see private members.

To keep behaviour predictable, a trait can be implemented for a type only in the package that declares the trait, the package that declares the type, or a package that declares one of the trait's type arguments. The last case is what lets a matrix library write `extend f64 : Mul<Matrix, Matrix>`, so that `2.0 * m` works.

**Where an implementation may be written is not enough on its own.** Two packages can each be allowed to write the same implementation: a geometry package and a units package that both write `extend Vector : Mul<Meters>`. So the rule has two parts.

- **Permission**, above, checked in the package that writes the implementation.
- **Overlap**, checked over the whole build. Two implementations overlap when one type and one list of trait arguments (all but `Out`) satisfy both, after substituting each one's type parameters and bounds: `extend<T: Num> List<T> : Show` and `extend List<Int> : Show` overlap, `List<Int>` and `List<String>` do not. Overlapping implementations are a compile error, `overlapping-implementations`, which names both packages. A blanket implementation (`extend<T: Hash> T : Fingerprint`) may only be written in the trait's own package, so two packages cannot both write one. `Out` is not part of an implementation's identity: two implementations that differ only in `Out` overlap.

**Several implementations of one operator trait** with different right operands are allowed, `Mul<Vector>` and `Mul<f64>` on one type, and do not break the rule that names are not overloaded ([3.5](03-bindings-and-functions.md#35-overloading)): an operator is dispatched on the static types of both operands, picking the one implementation whose arguments match exactly. Calling such a member by name needs the trait: `Mul<f64>.mul(v, 2.0)` or `v.mul<f64>(2.0)`; `v.mul(2.0)` alone is ambiguous and an error with both forms as fixes.

**Status (operators and `extend`).**

- One type can implement an operator trait several times, `value V(..) : Mul, Mul<f64, V>`. The operator picks by the right operand's type. By name, it is `v.mul<f64>(2.0)`.
- `extend` blocks add methods and properties to any type, built-in types and `List<Int>` included, with type parameters (`extend<T> List<T>`). A member of the same name wins.
- Traits can be implemented in an `extend` block, on declared and built-in types: `extend f64 : Mul<V, V>` makes `2.0 * v` work, and `extend Int : Describe` makes `5.describe()` work.
- `Show`, `Hash`, `Eq` and `Ord` come with the language on built-in types and cannot be replaced.

Not yet: traits for built-in types with type parameters (`extend<T> (T, T) : Describe`), and static members in `extend` blocks.

## 4.8 Generated members

| Member | `value` | `enum` | `class` |
|---|---|---|---|
| `==`, `!=` (`Eq`) | Generated | Generated | With `@Data` or `@Derive(Eq, Hash)`, by `@Key` fields if any; or written by hand |
| `hash()` (`Hash`) | Generated | Generated | Always together with `Eq`, over the same fields |
| `show()` (`Show`) | Generated: `Point(x=1, y=2)` | Generated | Generated: type name and identity. With `@Data`: `Customer(id=1, name=Ada)` |
| `copy(field = ...)` | Generated | | With `@Data` |
| Destructuring `let Point(x, y) = p` | Generated | In patterns | By the header fields the code can see ([8.2](08-control-flow.md#82-match)); the tuple form `let (x, y) = p` with `@Data` ([2.7](02-types.md#27-tuples)) |
| `T.default()` (`Default`) | With `@Derive(Default)` | | With `@Derive(Default)` |
| `T.builder()` | With `@Builder` | | With `@Builder` |
| Ordering (`Ord`) | With `@Derive(Ord)` | With `@Derive(Ord)` | Only if implemented |

Any generated member can be replaced by writing it.

**Generated members never bypass the constructor.** `copy`, `T.default()`, a builder's `build()` and every derived decoder (`Json`, `Row`, `Config`, `Args` and the rest) create the instance by calling the constructor, so `init` blocks, `require`, `check` and field guards run every time. Each of them also has the constructor's visibility: for `pub(read) value Email(raw: String)` (4.2), the constructor is private and so is `copy`, so `email.copy(raw = "not an address")` does not compile outside `Email`. Rules that every instance must satisfy belong in `init`, which every one of these paths runs, rather than only in a `static fun parse`. A generated `copy` that skipped validation, or that stayed public while the constructor was private, would let any caller forge an instance that `parse` would have refused.

### Data classes: `@Data`

A class keeps its identity and can be shared and mutated in place, but often it should still compare, hash and print by content. `@Data` gives a class everything a value type gets for free:

```kotlin dovy
@Data
class Customer(id: Int, var name: String, @Hidden var password: String)

let a = Customer(1, "Ada", "s3cret")
let b = a.copy(name = "Grace")     // a new object
a == Customer(1, "Ada", "s3cret")  // true: compared by content
a === b                            // false: identity still exists
print(a)                           // Customer(id=1, name=Ada)
let Customer(id, name, _) = a
```

- `@Data` generates `Eq`, `Hash`, `Show`, `copy` and destructuring from the header fields. Body fields are not included.
- `copy` takes the fields to change by name, `a.copy(name = "Grace")`, and calls the constructor with the other header fields read from the instance. Values have it as well.
- Two objects that are the same object are equal without comparing their fields. Comparing two object graphs follows their references, so a cycle of `@Data` objects compares without end; give such classes `@Key` fields.
- On a `value` it is redundant, and a lint says so.
- Hashing reads `var` fields, so a lint warns when a `@Data` class with `var` fields is used as a map key or set element.

### Equality and hashing for identity classes

An entity, such as a customer or an order, has an identity that outlives changes to its other fields. Two objects are the same entity when their keys match. `@Key` says which fields those are:

```kotlin dovy
@Derive(Eq, Hash)
class Order(@Key id: OrderId, var status: Status, var lines: List<Line>)

let a = Order(OrderId(7), Pending, [])
let b = Order(OrderId(7), Shipped, lines)
a == b              // true: same key
a === b             // false: two objects
let seen: Set<Order> = [a, b]   // one element
```

- `@Derive(Eq, Hash)` on a class compares and hashes the header fields. When any field is marked `@Key`, only the `@Key` fields count. Several fields may be marked, forming a composite key.
- `Eq` and `Hash` always use the same fields, so equal objects always have equal hashes. Deriving `Eq` derives `Hash` with it. A class with a derived `==` may write its own `hash()`, which a map or a set calls for its keys; it must give equal objects equal hashes. Writing `==` by hand without writing `hash()` is a compile error.
- `@Key` works the same under `@Data`: `show()` and `copy` still cover every field, while `==` and `hash()` use the keys.
- A `@Key` field should not change. A lint reports `var` on a `@Key` field.
- Without `Eq`, `==` on a class is a compile error. `===` always compares identity.

### Controlling `show()`

- `@Hidden` on a field leaves it out of the generated `show()`, so passwords, tokens and keys never reach logs. The debugger still shows the field.
- The generated forms: a value `Point(x=1, y=2)`; a variant `Circle(r=1.5)` with named fields, `Square(2)` with positional ones, `Empty` without fields; `Ok(3)` and `Err(...)` for `Result`; a list `[1, 2, 3]`; a map `[a: 1, b: 2]`, or `[:]` when empty; a set like a list; `null`; a class `Customer@7f3a2c10`, its name and identity, unless it has `@Data` or `@Derive(Show)`. Text and characters inside are shown as they are, without quotes. An `any Error` shows its `message`.
- A type's `show()` is used everywhere it is shown: interpolation, `print`, inside the generated `show()` of other types, and in generic code, which can show any type.
- For any other format, write `show()` yourself.

### Builders: `@Builder`

Named and default arguments cover most construction in one call. When an instance is assembled over several steps, `@Builder` generates a builder:

```kotlin dovy
@Builder
pub value HttpRequest(
    url: String,
    method: Method = Get,
    headers: Map<String, String> = [:],
    timeout: Duration = 30s,
)

var b = HttpRequest.builder().url("https://example.com/api")
if slow then b = b.timeout(2min)
let request = b.build()?            // Err(MissingField("url")) if url was never set
```

- The builder is a value type, `HttpRequestBuilder`, with one method per header field. Each returns an updated builder, so a partly filled builder can be kept and reused as a template.
- `build()` returns `Result<T, BuildError>`. It reports header fields that have no default and were never set, then calls the constructor, so `init` blocks and field guards still run.
- `@Builder` works on values and classes, and respects the constructor's visibility.
- A `T?` field without a default must still be set, even to `null`: leaving it out is a `MissingField`, not a silent `null`.
- The builder of a `pub(read)` type is private to it, as its constructor is: a static function of the type starts it and calls `build()`.
- `@Builder` is written in the standard library as your own annotations are ([13.9](13-annotations-and-comptime.md#139-writing-your-own-annotations)); `dovy expand` shows the builder.

### Columns: `@Soa`

A list of values stores each value whole, one after another. A loop that reads one field of every element then loads the other fields too, and cannot use vector instructions on the field it wants. `@Soa` on a value type declares a companion list that keeps one list per field, a *structure of arrays*:

```kotlin dovy
@Soa
value Particle(x: f64, y: f64, vx: f64, vy: f64)

fun step(ps: inout ParticleSoa, dt: f64) {
    for i in 0..<ps.count {
        ps.x[i] += ps.vx[i] * dt        // two plain lists of f64
    }
}

fun main() {
    var ps = ParticleSoa()
    ps.add(Particle(0.0, 0.0, 1.0, 2.0))
    step(&ps, 0.5)
    print(ps[0])                        // Particle(x=0.5, y=0, vx=1, vy=2)
}
```

- `@Soa value P(...)` declares `PSoa`, a value type with one public `List` per header field, named as the field: `ps.x` is a `List<f64>`.
- `PSoa` implements `Growable<P>`: `ps[i]` makes a `P` from the columns, `ps[i] = p` writes each field to its column, and `add`, `removeLast`, `insert`, `removeAt`, `clear`, `count`, `first`, `last` and `for p in ps` work as on a `List<P>`. `PSoa.of(list)` and `ps.toList()` convert, and `show()` prints the elements as a list does.
- The columns have the same length as long as their lengths change only through `PSoa`'s own members, which is what those members assume. Writing an element of a column, `ps.x[i] = v`, is the point. Growing or shrinking one column on its own, `ps.x.add(v)`, is not refused by the compiler: `count` is then the first column's, and reading an element that a shorter column lacks fails as any index out of range does ([9.6](09-errors.md#96-bugs-fail-require-assert)).
- Generic value types work: `@Soa value Tagged<T>(tag: T, weight: Int)` declares `TaggedSoa<T>`.
- A field whose type has a condition ([32.2](32-facts.md#322-types-with-a-condition)) is an error: a column is a list any code can write to, so nothing would check its elements.
- `@Soa` on a class or an enum is an error: a class is shared by reference and an enum's variants have different fields. A value type without fields has nothing to split.
- Status: the companion is named `PSoa` until nested types can be named from outside (then `P.Soa`).

### Ordering: `@Derive(Ord)`

- `@Derive(Ord)` generates `compare(other)`, returning a negative number, `0` or a positive number. `<`, `<=`, `>` and `>=` on the type call it.
- A float field is compared by its `compare`, the total order of [25.9](25-semantics.md#259-floating-point), not by its IEEE operators. So `<` on a derived type orders `-0.0` before `0.0` and gives `NaN` a place, where `<` on the two floats alone would not; `==` on the type stays its generated equality, which follows IEEE.
- A value or class compares its header fields in order, the first difference deciding. `null` comes before any other value, and `false` before `true`.
- An enum compares by variant first, in declaration order, then by the variant's fields.
- Every field's type must itself have an order. If one has none, `@Derive(Ord)` does not compile and names the field.
- A generic `T: Ord` accepts numbers, `String`, `Char`, `Bool` and every type with `Ord`.

### Constructors without arguments

The header is the only constructor, so there is no annotation for constructors:

| Need | Written |
|---|---|
| All fields as arguments | The header: `User(id = 1, name = "Ada")` |
| No arguments | Give every header field a default; then `User()` works |
| No arguments, without writing defaults | `@Derive(Default)`: `User.default()` uses each field's header default, or else its type's `Default` (`0`, `""`, empty collections, `null` for `T?`). It does not compile if a field's type has no `Default`, or on an enum |
| Some required, some optional | Defaults on the optional fields only |
| Other named ways to build | `static fun` ([4.2](#42-construction)) |

## 4.9 Operators on your own types

```kotlin dovy
value Vec(x: f64, y: f64) : Add, Sub, Neg, Mul<f64, Vec> {
    fun add(other: Vec) = Vec(x + other.x, y + other.y)
    fun sub(other: Vec) = Vec(x - other.x, y - other.y)
    fun neg() = Vec(-x, -y)
    fun mul(k: f64) = Vec(x * k, y * k)
}

extend f64 : Mul<Vec, Vec> {
    fun mul(v: Vec) = v * self                      // scalar on the left
}

class Matrix(rows: Int, cols: Int) : MatMul, Index<(Int, Int), f64>, IndexSet<(Int, Int), f64> {
    fun matmul(other: Matrix): Matrix { ... }
    fun get(at: (Int, Int)): f64 { ... }
    fun set(at: (Int, Int), v: f64) { ... }
}

let v = -Vec(1, 2) + 2.0 * Vec(3, 4)
let c = a @ b
c[0, 1] = 3.5
```

A type gets operators by implementing the operator traits listed in [chapter 2](02-types.md#operator-traits). There are no user-defined operator symbols, and precedence cannot be changed. [Chapter 14](14-numerics-and-ai.md) covers numeric code in depth.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

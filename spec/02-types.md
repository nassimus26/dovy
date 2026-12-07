# 2. Types

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 2.1 Overview

| Family | Types | Semantics |
|---|---|---|
| Primitives | `Bool`, integers, floats, `Char` | Value |
| Text | `String` | Value, immutable |
| Composite values | `value` types, `enum`, tuples, `Array<T, N>` | Value, stored inline |
| Collections | `List<T>`, `Map<K, V>`, `Set<T>` | Value, copy-on-write |
| Objects | `class`, `shared class` | Reference, with identity |
| Abstraction | `trait`, function types | |
| Special | `T?`, `Unit`, `Never`, `dyn` | |

## 2.2 Primitive types

| Type | Size | Notes |
|---|---|---|
| `Bool` | 1 byte | `true`, `false` |
| `i8` `i16` `i32` `i64` | 1 to 8 bytes | Signed, two's complement |
| `u8` `u16` `u32` `u64` | 1 to 8 bytes | Unsigned |
| `Int` | 8 bytes | Alias of `i64`. The default integer type |
| `f32` `f64` | 4 and 8 bytes | IEEE 754 |
| `Float` | 8 bytes | Alias of `f64`. The default float type |
| `Char` | 4 bytes | One Unicode scalar value |

Arithmetic rules:

- There are no implicit conversions between numeric types. Convert with the type's name: `f64(count)`, `u8(n)`. A conversion to an integer type fails if the value is not whole or out of range; `u8.wrapping(n)` and `u8.saturating(n)` are the explicit alternatives. A conversion to a float type rounds to the nearest representable value and fails only if the value is too large.
- Integer overflow fails in every build ([Q6](open-questions.md)). `a.wrappingAdd(b)`, `a.checkedAdd(b)` (returns `Int?`) and `a.saturatingAdd(b)` are explicit.
- Integer `/` truncates toward zero and `%` takes the sign of the left operand, as in C. `floorDiv` and `mod` give floored division and a modulus with the sign of the right operand.
- Integer division by zero fails. Float division follows IEEE 754.

The standard library adds `BigInt` (unbounded integer) and `Decimal` (128-bit decimal, for money). Both are value types and support the arithmetic operators.

## 2.3 Strings

`String` is immutable UTF-8 text.

- `s.count` is the number of characters and is O(n). `s.byteCount` is O(1).
- `s[i]` is not defined, because indexing UTF-8 by character is O(n). Use `s.chars()`, `s.bytes()`, `s.at(i)`, or slicing by range with `s.slice(2..5)`.
- `+` concatenates. `StringBuilder` is for loops.
- Comparison with `==` is by content. Ordering with `<` is by code point; `s.compare(other, locale)` is the locale-aware form.

## 2.4 Value types *(Locked)*

```kotlin dovy
value Point(x: f64, y: f64) {
    get length = sqrt(x * x + y * y)

    mut fun scale(k: f64) {
        x *= k
        y *= k
    }

    static fun origin() = Point(0, 0)
}

var p = Point(1, 2)
var q = p          // copy
q.x = 10           // p is unchanged
```

- A value has no identity. `===` on a value is a compile error.
- A value is always stored inline: in locals, in fields of other types and in arrays. `List<Point>` is one contiguous block. This is guaranteed, not an optimization.
- Values have mutable value semantics. Assignment copies; mutation never affects another binding.
- A field of class type holds a reference. Copying the value copies the reference, not the object: in `value Wrapper(item: Account)`, `copy.item = other` changes only `copy`, while `copy.item.deposit(5)` changes the one `Account` both copies refer to.
- `Eq`, `Hash` and `Show` are generated. `copy` is generated: `p.copy(x = 5)`. A class gets the same members with `@Data` ([chapter 4](04-type-members.md#data-classes-data)).
- All fields are declared in the header. Fields are mutable exactly when the binding that holds the value is `var`. *(Locked)*
- A value cannot be extended. It can implement traits and delegate.
- A value cannot contain itself directly. Use `Box<T>` or a collection for recursive data.
- `Box<T>` wraps a value in a reference when it must be shared.

A value with one field costs nothing over the field itself, so it is the way to make a distinct type:

```kotlin dovy
value UserId(raw: Int)
value Email(raw: String)
```

## 2.5 Classes *(Locked)*

```kotlin dovy
class Account(id: Int, var balance: Money) {
    fun deposit(amount: Money) {
        balance += amount
    }
}

let a = Account(1, 100)
let b = a          // same object
b.deposit(50)      // a sees it
a === b            // true
```

- A class has identity and reference semantics, and lives on the heap.
- Fields are immutable unless declared `var`.
- There is no default kind. Every type declaration says `value` or `class`.
- `==` on a class compiles only if the class implements `Eq`. `===` compares identity.
- A `shared class` may be used from several fibers; see [chapter 11](11-concurrency.md).
- Constructors and members are in [chapter 4](04-type-members.md). Inheritance is in [chapter 5](05-traits-and-inheritance.md).

The compiler lints a class that never uses identity (no `===`, no shared mutation, no lock) and suggests `value`.

## 2.6 Enums

```kotlin dovy
enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
    Empty

    get area = match self {
        Circle(r)  -> PI * r * r
        Rect(w, h) -> w * h
        Empty      -> 0.0
    }
}
```

- An enum is an algebraic data type and a value type. Its size is the largest variant plus a tag.
- Variants are separated by line breaks or commas. A variant may carry fields, named (`Circle(radius: f64)`) or positional (`Number(Int)`).
- A variant name can be written bare wherever the expected type is known, and as `Shape.Circle` elsewhere.
- Enums have methods, properties and static members, and implement traits.
- A recursive enum is allowed; the compiler boxes the recursive field.

An enum whose variants carry no fields may have a backing value:

```kotlin dovy
enum Level: Int {
    Debug = 0
    Info = 1
    Error = 2
}

Level.Info.raw        // 1
Level.from(2)         // Level?  (Error)
Level.all             // List<Level>
Level.Info.name       // "Info"
Level.parse("Info")   // Level?
```

`name`, `parse` and `all` exist for every enum whose variants carry no fields, with or without a backing value.

## 2.7 Tuples

```kotlin dovy
let pair: (Int, String) = (1, "one")
let (n, name) = pair
pair.0                // 1
```

A tuple is an anonymous value type. Tuples of more than three elements draw a lint that suggests a named `value`.

## 2.8 Arrays

`Array<T, N>` is a fixed-size value type stored inline, with `N` a compile-time integer: `let m: Array<f64, 16>`. It is meant for numeric code and for C interop. `List<T>` is the general-purpose sequence.

## 2.9 Nullable types *(Locked)*

`T` never holds null. `T?` may.

- `Point?` is stored inline with a tag and costs no allocation. A nullable class reference uses the null pointer and costs nothing.
- After a null check the compiler narrows the type, so there is no `!!` operator.
- Narrowing applies to local bindings and to immutable fields. A `var` field can change between the check and the use, so it must be copied to a local first.
- `T?` is a real sum type, so `T??` is representable. `?.` flattens: a call through `?.` to a method returning `U?` gives `U?`.

```kotlin dovy
fun greet(name: String?) {
    if name == null then return
    print("Hello $name, ${name.count} chars")     // name is String here
}
```

## 2.10 Function types

```kotlin dovy
let add: (Int, Int) -> Int = { a, b -> a + b }
fun retry<T>(times: Int, action: () -> T): T { ... }
```

A named function is a value of its function type: `names.map(normalize)`. A function type that returns nothing is written `(T) -> Unit`.

## 2.11 `Unit` and `Never`

- `Unit` is the type of a function that returns nothing. It has one value.
- `Never` is the type of an expression that does not complete: `return`, `break`, `continue`, `fail(...)`, and a `while true` loop with no `break`. It converts to every type, which is what makes `a ?? return` type-check.

## 2.12 Type aliases

```kotlin dovy
type Handler = (Request) -> Response
type Headers = Map<String, List<String>>
```

An alias is another name for the same type. For a distinct type, use a one-field `value`.

## 2.13 Generics

```kotlin dovy
value Pair<A, B>(first: A, second: B)

fun max<T: Ord>(a: T, b: T): T = if a > b then a else b

fun index<K, V>(items: List<V>, key: (V) -> K): Map<K, V>
    where K: Hash + Eq { ... }
```

- Type parameters may have trait bounds, joined with `+`, either inline or in a `where` clause.
- Type arguments are inferred at call sites. They can be given explicitly: `parse<Int>(text)`.
- A type parameter may have a default: `Result<T, E = Error>`.
- Release builds specialize generic code per type, so `List<Point>` is flat and calls are direct.
- `Array<T, N>` shows the one kind of non-type parameter: a compile-time integer.
- There are no associated types. A trait that needs a related type takes it as a parameter: `Iterator<T>`.

Variance:

- A generic class or trait is invariant unless a parameter is marked `out` (only produced) or `in` (only consumed): `trait Source<out T>`, `trait Sink<in T>`.
- Value-type collections are covariant: a `List<Circle>` converts to `List<Shape>`. This is sound because the conversion copies, so the original list cannot receive a non-circle.

## 2.14 Traits

```kotlin dovy
trait Shape {
    get name: String                                  // required property
    fun area(): f64                                   // required method
    fun describe() = "$name with area ${area()}"      // default method
}

trait Default {
    static fun default(): Self                        // required static function
}
```

- A trait is Dovy's one abstract construct. It covers both what other languages call an interface and what they call an abstract class.
- It declares required methods, default methods, required properties and static functions, and may also carry fields.
- A type may implement any number of traits, and inherit fields from one. The full rules are in [chapter 5](05-traits-and-inheritance.md).
- `Self` is the implementing type.
- A trait with type parameters may be implemented more than once with different arguments: `Add<Vec>` and `Add<f64>`.

A trait name used as a type means dynamic dispatch ([Q12](open-questions.md)):

```kotlin dovy
fun render(shapes: List<Shape>) { ... }               // any mix of shapes, dynamic dispatch
fun largest<T: Shape>(shapes: List<T>): T? { ... }    // one concrete type, static dispatch
```

A trait that mentions `Self` in a parameter or return type, or has static functions, can be used only as a bound.

### Standard traits

| Trait | Enables | Generated for |
|---|---|---|
| `Eq` | `==` `!=` | values, enums, tuples |
| `Hash` | Use as a map key or set element | values, enums, tuples |
| `Show` | Interpolation and `print` | every type |
| `Ord` | `<` `<=` `>` `>=`, sorting | on request with `@Derive(Ord)` |
| `Iterable<T>` | `for x in ...` | |
| `Iterator<T>` | `next(): T?` | |
| `Closeable` | `use`, and closing when the last reference goes | |
| `Default` | `T.default()` | on request |
| `From<T>` | `Target.from(x)`, and error conversion by `?` | |
| `Error` | Use as the error of a `Result` | |

### Operator traits

Operator overloading is part of the language. A type gets an operator by implementing its trait.

| Operator | Trait | Method |
|---|---|---|
| `a + b` `a - b` `a * b` `a / b` `a % b` | `Add` `Sub` `Mul` `Div` `Rem` | `add` `sub` `mul` `div` `rem` |
| `a ** b` | `Pow` | `pow` |
| `a @ b` | `MatMul` | `matmul` |
| `-a` | `Neg` | `neg` |
| `a & b` `a \| b` `a ^ b` `~a` `a << n` `a >> n` | `BitAnd` `BitOr` `BitXor` `BitNot` `Shl` `Shr` | |
| `a += b` and the other compound forms | `AddAssign` and the like, optional | `addAssign` |
| `a == b` `a != b` | `Eq`, or `Equal<Rhs, Out>` | `eq` |
| `a < b` `a <= b` `a > b` `a >= b` | `Ord`, or `Compare<Rhs, Out>` | `lt` `le` `gt` `ge` |
| `a[i]`, `a[i, j]` | `Index<I, Out>` | `get` |
| `a[i] = v` | `IndexSet<I, V>` | `set` |
| `x in a` | `Contains<T>` | `contains` |

- **Binary operator traits take the right operand and the result as parameters**, both defaulting to `Self`: `Add<Rhs = Self, Out = Self>`. A type may implement one several times with different right operands: `Mul<Matrix, Matrix>` and `Mul<f64, Matrix>`. An implementation is identified by the trait and its right operand; `Out` is determined by them and never tells two implementations apart, so `a * b` always selects exactly one. The members of the implementations share a name (`mul`). An operator selects by operand types, and a direct call such as `m.mul(x)` is resolved the same way, by the type of `x`.
- **The scalar may be on the left.** `2.0 * matrix` works when `f64` implements `Mul<Matrix, Matrix>`, which the package declaring `Matrix` is allowed to provide.
- **Compound assignment** uses `AddAssign` if the type implements it, and otherwise means `a = a + b`. For value types the compiler performs that in place when the storage is not shared.
- **Element-wise comparison.** `Eq` and `Ord` return `Bool`. A type such as a tensor implements `Equal` and `Compare` instead, with its own result type, so `a < b` gives a tensor of booleans. A type implements one family or the other, never both.
- **Several indices** form a tuple: `m[i, j]` calls `get((i, j))`. Ranges are valid indices, so `t[0..<3, .., 2]` is a slice.
- There are no user-defined operator symbols, and precedence is fixed.

[Chapter 14](14-numerics-and-ai.md) shows these in mathematical code.

## 2.15 The `dyn` type *(Locked as a feature)*

`dyn` holds any value and checks operations at run time.

```kotlin dovy
let x: dyn = loadConfig()
let port = x["server"]["port"] as Int       // fails at run time if it is not an Int
if x is String then print(x.upper())        // narrowed to String
```

- Any static value converts to `dyn` implicitly. Going back needs `is` or `as`.
- Member access, calls, indexing and operators on a `dyn` are resolved at run time and fail if the operation does not exist.
- `dyn` exists for code migrated from dynamically typed languages, for interop with them and for untyped data such as JSON.
- The compiler warns on `dyn` in packages not marked as migrated.

## 2.16 Type tests and casts

| Form | Result |
|---|---|
| `x is T` | `Bool`, and narrows `x` to `T` in the branch that follows |
| `x is not T` | The negation |
| `x as T` | `T`, or fails if `x` is not a `T` |
| `x as? T` | `T?` |

These apply to class hierarchies, trait objects and `dyn`. Numeric conversion uses the type name, not `as`.

## 2.17 Type inference

- Local bindings infer their type from the initializer.
- Lambda parameter types are inferred from the expected function type.
- Function parameters are always annotated. A return type may be omitted on an expression-bodied function, where it is inferred, and on a block body that returns `Unit`.
- A `pub` function writes its return type, unless it returns `Unit`, so a package's API never depends on a function body. A recursive function writes its return type.
- Inference is local to one function body. A change inside a function changes how another function type-checks only when it changes the inferred return type of a non-`pub` expression-bodied function, and then only for its callers in the same package. Errors stay near their cause and incremental builds stay fast.

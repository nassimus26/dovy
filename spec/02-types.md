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
| `f16` `bf16` | 2 bytes | IEEE 754 half precision and bfloat16, for storage, vectors and mixed-precision training ([14.4](14-numerics-and-ai.md#144-numeric-types), [25.9](25-semantics.md#259-floating-point)) |
| `Float` | 8 bytes | Alias of `f64`. The default float type |
| `Char` | 4 bytes | One Unicode scalar value |

Arithmetic rules:

- There are no implicit conversions between numeric types. Convert with the type's name: `f64(count)`, `u8(n)`. A conversion to an integer type fails if the value is not whole or out of range; `u8.wrapping(n)` and `u8.saturating(n)` are the explicit alternatives. Every integer type has both, and `n` is of any integer type: `wrapping` keeps the low bits of `n` (`u8.wrapping(300)` is 44, `u64.wrapping(-1)` is 18446744073709551615, `Int.wrapping` of that is -1), and `saturating` holds it at the nearest end of the type (`u8.saturating(-5)` is 0). Neither fails. A shift that fills with zeros, Java's `n >>> 2`, is `Int.wrapping(u64.wrapping(n) >> 2)`. A conversion to a float type rounds to the nearest representable value and fails only if the value is too large.
- Integer overflow fails in every build ([Q6](decisions.md#q6)). Every integer type has the explicit alternatives `a.wrappingAdd(b)`, `a.checkedAdd(b)` (null when the sum does not fit: `Int?` for an `Int`) and `a.saturatingAdd(b)` (held at the nearest end of the type), and the same three for `Sub` and `Mul`. The `wrapping` forms are one machine instruction; they never fail.
- Integer `/` truncates toward zero and `%` takes the sign of the left operand, as in C. `floorDiv` and `mod` give floored division and a modulus with the sign of the right operand.
- Integer division by zero fails. Float division follows IEEE 754.
- `Char` converts to and from integer types by name: `Int(c)` is its scalar value, and `Char(n)` fails unless `n` is a Unicode scalar value, from 0 to 0x10FFFF outside the surrogates 0xD800 to 0xDFFF. Floats do not convert to or from `Char`.

The standard library adds `BigInt` (unbounded integer) and `Decimal` (128-bit decimal, for money). Both are value types and support the arithmetic operators.

## 2.3 Strings

`String` is immutable UTF-8 text.

"How long is this string?" has three honest answers, and code that picks the wrong one breaks on emoji, accents and non-Latin scripts. So `String` has no `count` and no `length`: every measure names its unit.

| Measure | Unit | Cost |
|---|---|---|
| `s.byteCount` | UTF-8 bytes: storage, network and protocol limits | O(1) |
| `s.charCount()` | Unicode scalar values, the unit of `Char` | O(n) |
| `s.graphemeCount()` | Grapheme clusters: what a reader sees as one character, such as `é` or 👍🏽 | O(n) |

- `s[i]` is not defined, because no unit makes it O(1) and correct at once. Iterate with `s.chars()`, `s.graphemes()` or `s.bytes()`. Code that reads bytes (parsers, protocols, byte-level distances) uses `s.byteAt(i)`, a `u8` read in O(1) without copying the string, where `s.bytes()` copies it.
- Searching returns a `StrIndex`, a byte position that is always on a character boundary: `s.indexOf("@")`, `s.find(regex)`. Slicing takes a range of them and is O(1): `s[start..<end]`. `s.take(n)`, `s.drop(n)` and `s.prefix(n)` count characters and say so in their documentation.
- `+` concatenates. `StringBuilder` is for loops.
- A string of at most 7 bytes (3 on a 32-bit target) is stored inline, in the value itself, with no heap block and no reference count: making, copying and dropping one allocates nothing. Longer strings share an immutable heap buffer counted by reference (10.1). The choice is invisible to programs: `byteCount`, `byteAt`, `==`, hashing and every other operation give the same results either way, and a string passed to C is copied as before (15.2).
- `==` compares the code points, so it is exact and O(n) in the worst case. It does not normalize: text from outside the program is compared after `s.normalized(NFC)`, or with `s.equalsIgnoringCase(other)`, which uses Unicode case folding.
- Ordering with `<` is by code point, which is also UTF-8 byte order, so it is fast and stable. `s.compare(other, locale)` is the locale-aware collation for text shown to people.
- Case mapping, `upper()` and `lower()`, follows the Unicode default rules and never depends on the machine's locale; `upper(locale = tr)` is the explicit form. `reversed()` reverses grapheme clusters, so accents stay on their letters.

**Status.** Strings are done in every build and the reference interpreter. The compiler provides four byte operations, and the prelude writes the rest of 17.4 in Dovy over them.

- Measures, `chars()`, `bytes()`, `graphemes()` (every rule of UAX #29, emoji included) and `StrIndex` from `indexOf`.
- Search, slicing, `split`, `lines`, `trim`, padding, `repeat`, `reversed`, `replace`, `toInt`, `toFloat` and `StringBuilder`.
- Full case mapping and folding (`ß` to `SS`) and the four normal forms of UAX #15, from Unicode 15.1 tables.
- Slicing is `s.slice(from, until)` until the `Index` trait gives `s[start..<end]`.

Not yet: `compare(locale)`, `upper(locale = ...)`, `toDecimal`, `matches` and `find` with a `Regex`, and `prefix`.

## 2.4 Value types *(Locked)*

```kotlin dovy
value Point(x: f64, y: f64) {
    pub get length: f64 = sqrt(x * x + y * y)

    pub mut fun scale(k: f64) {
        x *= k
        y *= k
    }

    pub static fun origin(): Point = Point(0, 0)
}

var p = Point(1, 2)
var q = p          // copy
q.x = 10           // p is unchanged
```

- A value has no identity. `===` on a value is a compile error.
- A value is always stored inline: in locals, in fields of other types and in arrays. `List<Point>` is one contiguous block. This is guaranteed, not an optimization.
- Values have mutable value semantics. Assignment copies; mutation never affects another binding.
- A field of class type holds a reference. Copying the value copies the reference, not the object: in `value Wrapper(item: Account)`, `copy.item = other` changes only `copy`, while `copy.item.deposit(5)` changes the one `Account` both copies refer to.
- `Eq`, `Hash` and `Show` are generated. `copy` is generated: `p.copy(x = 5)`. `Eq` and `Hash` are generated when every field's type has them, and compare and hash every field. A value with a field of a class type without `Eq`, or of a function type, is still a valid value: it has no `==` and no `hash`, and using either, or using it as a map key, is a compile error at that use which says the value holds a type without `Eq`. The fix is to give the class `Eq` with `@Data` or `@Derive(Eq, Hash)`. `Show` has no such condition. A class gets the same members with `@Data` ([chapter 4](04-type-members.md#data-classes-data)).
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
    pub fun deposit(amount: Money) {
        balance += amount
    }
}

let a = Account(1, Money(100))
let b = a          // same object
b.deposit(Money(50))   // a sees it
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

    pub get area: f64 = match self {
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
- A recursive enum is allowed; the compiler boxes the recursive field. A field of a variant is boxed when its type holds the enum again, stored in place: the enum itself (`Add(left: Expr, right: Expr)`), a nullable one (`next: Chain?`), or a value or another enum that holds it (`Two(pair: Pair)` with `value Pair(a: Shape, b: Shape)`). The box is a counted block made when the variant is built and shared by copies, which is safe because an enum's fields never change; the field keeps its type, so patterns, `==`, hashing and `show` read through the box unseen. A field that holds the enum through a list, a map or a class is already a pointer and is not boxed. A cycle of values with no enum on the way is still an error: a value is stored in place, so it would have no size. *Status: implemented in both compilers and the reference interpreter, generic enums and constants included (`run/recursive_enum.dovy`); dropping a long chain does not grow the stack (10.12).*

An enum whose variants carry no fields may have a backing value:

```kotlin dovy
enum Level: Int {
    Debug = 0
    Info = 1
    Error = 2
}

Level.Info.raw        // 1
Level.fromRaw(2)      // Level?  (Error)
Level.all             // List<Level>
Level.Info.name       // "Info"
Level.parse("Info")   // Level?
```

`fromRaw` is not called `from`, because `From<T>` conversions always succeed and this one may not. `name`, `parse` and `all` exist for every enum whose variants carry no fields, with or without a backing value.

- The backing type is `Int`, a sized integer such as `i32` or `u8`, a `c.` integer such as `c.Int`, or `String`. It is written where a parent type would be, and it is not a trait the enum implements.
- An integer value left out is the previous one plus one, and the first is 0. A `String` value left out is the variant's name.
- Each value is a literal, fits the backing type, and differs from the others, so that `fromRaw` finds one variant.
- `all` is a static property: `Level.all`, in declaration order. A member the enum declares itself with one of these names replaces the generated one.
- A `@Layout(C)` enum with an integer backing type is stored as its backing value and crosses to C as that integer (10.9, 25.8). Any other enum stores its variant's index, whatever its backing values.

## 2.7 Tuples

```kotlin dovy
let pair: (Int, String) = (1, "one")
let (n, name) = pair
pair.0                // 1
```

A tuple is an anonymous value type. Tuples of more than three elements draw a lint that suggests a named `value`.

- A tuple has two to eight elements. `()` is `Unit`, and `(x)` is `x` in parentheses.
- `t.0`, `t.1` read the elements; `t.0.1` reads into a nested tuple, and `t?.0` reads through a nullable tuple. An element that is a function is called in place: `handlers.0(x)`.
- Tuples compare with `==`, hash, and show as `(1, one)`, so they serve as map keys. They have no order.
- A tuple's type is written `(Int, String)` everywhere, in messages and in `T.name` too; `T.kind` is `Tuple`.
- A tuple pattern `(a, b)` takes apart a tuple, a value by its fields in order, or a `@Data` class by its header fields, in `let`, `for` and `match` ([3.1](03-bindings-and-functions.md#31-local-bindings), [8.2](08-control-flow.md#82-match)). In `let` and `for` the pattern must always match.
- `for (key, value) in map` goes over `map.entries`, in insertion order; `list.indexed()` and `list.zip(other)` give lists of pairs.
- Status: implemented, with destructuring in `let`, `for`, `match` and assignment `(a, b) = (b, a)`.

## 2.8 Arrays

`Array<T, N>` is a fixed-size value type stored inline, with `N` a compile-time integer: `let m: Array<f64, 16>`. It is meant for numeric code and for C interop. `List<T>` is the general-purpose sequence.

```kotlin dovy
fun total<N: Int>(xs: Array<Int, N>): Int {
    var sum = 0
    for x in xs {
        sum += x
    }
    return sum
}

value Pixel(rgb: Array<u8, 3>, alpha: u8)

fun main() {
    var a: Array<Int, 4> = [1, 2, 3, 4]
    a[2] = 30
    let zeros: Array<f64, 16> = Array.filled(0.0)
    let (r, g, b) = Pixel([255, 128, 0], 9).rgb
    print("${total(a)} ${zeros.count} $r")
}
```

- A list literal makes an array where one is expected, and must have exactly `N` elements. `Array.filled(x)` makes one of any length; an array has no other constructor, so an element is never left unset.
- `a[i]` reads and `a[i] = x` sets an element, failing when `i` is out of range, as for a list. `for x in a` goes over a copy taken when the loop starts. A tuple pattern `(r, g, b)` takes an array apart, in `let` and in `match`.
- The length is part of the type: an `Array<Int, 3>` is not an `Array<Int, 4>`. A type parameter written `N: Int` stands for a compile-time integer. It is given where a size is expected, as in `Array<T, N>`, and in expressions it reads as the `Int` it stands for. Each length gets its own specialization, as each type does (21.5).
- An array is laid out as a value whose `N` fields are its elements, so it is copied, compared, hashed, shown and released as a value is, and costs no allocation.

**Status:** implemented in dev, release and mixed builds, the reference interpreter and compile-time evaluation, with literals, `Array.filled`, indexing, `for`, tuple patterns, generated equality and hashing, and `N: Int` parameters on functions and types. A size is written as an integer literal; computed sizes such as `N * 2` and shapes such as `[2, 3]` come with tensors (27.6). Releasing an array of counted references is written out per element, which a loop will replace for long arrays.

## 2.9 Nullable types *(Locked)*

`T` never holds null. `T?` may.

- `Point?` is stored inline with a tag and costs no allocation. A nullable class reference uses the null pointer and costs nothing.
- After a null check the compiler narrows the type, so there is no `!!` operator. A function that may be null is called like any other after the check: `if done != null { done() }`.
- Narrowing applies to `let` bindings and parameters. A `var`, and a field of any kind, is copied to a `let` first: a `var` field can change between the check and the use. Narrowing is one kind of fact about a value; [chapter 32](32-facts.md) gives the rules for all of them, and extends them to `var` locals and to fields that cannot change.
- Testing again a name that an earlier test made a `T` is a warning and not an error: the answer is known (`known-condition`, [32.13](32-facts.md#3213-messages)). `x != null` on a name declared as a `T` is an error, since its type leaves nothing to test.
- `T?` is a real sum type, so `T??` is representable. `?.` flattens: a call through `?.` to a method returning `U?` gives `U?`.
- `T??` is never written by hand in ordinary code; it appears when a generic type is used with a nullable argument, as in `Map<K, V?>.get`, which returns `V??`. Its two absent states are told apart with no extra syntax:
  - `null` is always the outermost absent state of the expected type. A value of type `T?`, null or not, is accepted where `T??` is expected and is then *present*.
  - A null check removes one level. After `if x != null`, an `x` of type `T??` is a `T?`, which is checked again.

  ```kotlin dovy
  let cache = Map<String, User?>()
  let hit = cache.get(id)                  // User??
  if hit == null then return load(id)      // no entry
  if hit == null then return notFound()    // hit is User? here: an entry that records "no such user"
  show(hit)                                // User
  ```
- `==` between a `T??` and `null` therefore tests the outer level only. A lint warns when `T??` is written out in a signature, since a small enum usually says it better.

```kotlin dovy
fun greet(name: String?) {
    if name == null then return
    print("Hello $name, ${name.charCount()} chars")     // name is String here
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

An alias is another name for the same type. For a distinct type, use a one-field `value`. An alias may add a condition its values satisfy, `type Port = Int where 1 <= it and it <= 65535` ([32.2](32-facts.md#322-types-with-a-condition)).

- An alias may take type parameters, `type Pair<T> = (T, T)`, and is used with exactly that many arguments. Aliases may name one another in any order; one that names itself, directly or through another, is a compile error, since an alias is not a new type (a recursive type is an `enum` or a `class`).
- Calling an alias of a type made by calling it makes that type: `Headers()` with `type Headers = Map<String, List<String>>` is an empty map.
- A static function is called through an alias, with the type arguments the alias gives: `Names.empty()` with `type Names = Stack<String>` is `Stack<String>.empty()`.
- Status: implemented (`run/type_aliases.dovy`, `run/alias_static.dovy`, `errors/type_aliases.dovy`).

## 2.13 Generics

```kotlin dovy
value Pair<A, B>(first: A, second: B)

fun max<T: Ord>(a: T, b: T): T = if a > b then a else b

fun index<K, V>(items: List<V>, key: (V) -> K): Map<K, V>
    where K: Hash + Eq { ... }
```

- Type parameters may have trait bounds, joined with `+`, either inline or in a `where` clause.
- Type arguments are inferred at call sites. They can be given explicitly: `parse<Int>(text)`. A method's own type arguments are given the same way, after its name: `box.map<String>(f)`, and `m.go<Int>(1)` for a method of a trait called through a bound; the type's or the trait's own parameters are not repeated there.
- A type parameter may have a default: `Result<T, E = any Error>`.
- Generic code is specialized per type in every build, so `List<Point>` is flat and calls are direct ([21.5](21-implementation.md#215-generics)).
- Because each type gets its own copy, a generic function cannot call itself with a larger type each time: `fun grow<T>(x: T, n: Int): Int = if n == 0 then 0 else grow(Wrap(x), n - 1)` would need a copy for `Wrap<T>`, `Wrap<Wrap<T>>` and so on without end. The compiler reports it once the type arguments nest 64 types deep, which no other program reaches; the growing value is passed as an `any Trait` value or a class instead.
- `Array<T, N>` shows the one kind of non-type parameter: a compile-time integer, declared `N: Int` (2.8).
- There are no associated types. A trait that needs a related type takes it as a parameter: `Iterator<T>`.

**Status:** defaults are implemented on the type parameters of types and traits. A default may name the parameters before it and, in a trait, `Self`: the implementing type where the trait is implemented, and the bounded parameter in a bound, so `T: Add` means `Add<T, T>`. A parameter after one with a default needs one too. Where `Self` means nothing, as in `any Add`, the arguments are written out. Defaults on a function's type parameters come with the operator traits, in Phase 3.

Variance:

- A generic class or trait is invariant unless a parameter is marked `out` (only produced) or `in` (only consumed): `trait Source<out T>`, `trait Sink<in T>`.
- Value-type collections are covariant when the conversion costs nothing: a `List<PremiumAccount>` is a `List<Account>`, because both hold the same pointers and copy-on-write keeps the original from receiving a plain account. When the element representation would change, the conversion is explicit, because it is O(n): a `List<Circle>` stores circles inline and a `List<any Shape>` stores boxed shapes, so the conversion is written `circles.map { it as any Shape }`. Dovy never hides a loop or an allocation behind an implicit conversion.

Output parameters:

- In the standard traits, some parameters are outputs: they are determined by the others, so a type cannot implement the trait twice with only an output differing. These are `Out` in the operator traits, in `Equal`, `Compare` and `Index`, and `T` in `Iterable<T>` and `Iterator<T>`. Conversion traits such as `From<T>` have no outputs: a type may convert from many others. A type may implement `Mul<f64, Vec>` and `Mul<Vec, f64>`, but not `Mul<f64, Vec>` and `Mul<f64, Matrix>`. This keeps `a * b`, `x[i]` and `for e in c` resolvable from the operand types alone, with no annotation at the use.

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

A trait used as a type is written `any Shape`, and means a box that holds some implementing type and dispatches through its method table ([Q12](decisions.md#q12)):

```kotlin dovy
fun render(shapes: List<any Shape>) { ... }           // any mix of shapes, boxed, dynamic dispatch
fun largest<T: Shape>(shapes: List<T>): T? { ... }    // one concrete type, flat, static dispatch
```

The bare name `Shape` is only ever a bound. The word `any` is required because the two forms differ in cost, by a box per element and an indirect call per method, and a reader must see that at the declaration. Languages that let the bare name mean the boxed form have had to add a marker later and migrate their users. A trait that mentions `Self` in a parameter or return type, or has static functions, cannot be used with `any`. `any Error?` reads as `(any Error)?`.

`some Shape` in a parameter type is the short form of a type parameter: `fun draw(s: some Shape)` means `fun draw<T: Shape>(s: T)`. Each `some` is its own anonymous parameter, so the static, flat form is as short to write as the boxed one, and choosing between them is a choice of cost, never of convenience.

- `some` may appear anywhere inside a parameter's type, `List<some Shape>`, and nowhere else: a result, a field or a local names its type or uses `any`. Messages name such a parameter `some Shape`.
- A value held as `any Shape` shows itself, in interpolation and `print`, when the trait extends `Show`: `trait Shape : Show`. The types that implement it keep the `show()` generated for them, or write their own. An error held as `any Error`, or as a trait that extends `Error`, shows its message. For any other trait, showing a held value is a compile error: a trait that does not say its values have text should not print an address in place of one.
- Status: `any` and `some` are implemented.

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
| `Finish` | `use` that completes the work on success, and abandons it otherwise ([9.7](09-errors.md#97-deterministic-cleanup)) | |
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
| `a < b` `a <= b` `a > b` `a >= b` | `Ord`, or `Compare<Rhs, Out>` | `compare` for `Ord`; `lt` `le` `gt` `ge` for `Compare` |
| `a[i]`, `a[i, j]` | `Index<I, Out>` | `get` |
| `a[i] = v` | `IndexSet<I, V>` | `set` |
| `x in a` | `Contains<T>` | `contains` |

- **Binary operator traits take the right operand and the result as parameters**, both defaulting to `Self`: `Add<Rhs = Self, Out = Self>`. A type may implement one several times with different right operands: `Mul<Matrix, Matrix>` and `Mul<f64, Matrix>`. `Out` is an output parameter (above), so `a * b` always selects exactly one implementation. The members of the implementations share a name (`mul`). Only the operator selects by the type of its right operand: where a type has several implementations, a direct call `m.mul(x)` is an error that says to write the operator or to name the trait ([4.7](04-type-members.md#47-extending-a-type)).
- **The scalar may be on the left.** `2.0 * matrix` works when `f64` implements `Mul<Matrix, Matrix>`, which the package declaring `Matrix` is allowed to provide.
- **Compound assignment** uses `AddAssign` if the type implements it, and otherwise means `a = a + b`. For value types the compiler performs that in place when the storage is not shared.
- **`Ord` has one member**, `compare(other)`, and `a < b` on a type with `Ord` is `a.compare(b) < 0`, likewise the three others ([4.8](04-type-members.md#ordering-deriveord)). A type that names `Ord` without writing `compare` is an error; `@Derive(Ord)` writes it from the fields. The floats are the exception: their operators follow IEEE 754 and their `compare` is the total order ([25.9](25-semantics.md#259-floating-point)).
- **Element-wise comparison.** `Eq` and `Ord` return `Bool`. A type such as a tensor implements `Equal` and `Compare` instead, with its own result type, so `a < b` gives a tensor of booleans. A type implements one family or the other, never both.
- **Several indices** form a tuple: `m[i, j]` calls `get((i, j))`. Ranges are valid indices, so `t[0..<3, .., 2]` is a slice.
- There are no user-defined operator symbols, and precedence is fixed.

**Status:** the operator traits `Add`, `Sub`, `Mul`, `Div`, `Rem`, `Pow`, `Neg`, `BitAnd`, `BitOr`, `BitXor`, `BitNot`, `Shl` and `Shr` are in the prelude and implemented: on a type that implements one, and on a type parameter bounded by one, the operator calls its method, the right operand is checked against `Rhs`, and the result has the type `Out`. `a += b` on a local or a field of one means `a = a + b`. The primitive types implement them built in wherever the operator applies, with `Rhs` and `Out` their own type: numbers have the arithmetic traits and `Pow` (on floats the C library's `pow`), integers also the bitwise traits and the shifts, `Bool` the bitwise traits, and `String` has `Add`. So `fun sum<T: Add>(xs: List<T>, zero: T)` runs on `Int`, `f16` or `String`, and in each specialization the operator is the machine instruction, with the same overflow checks as when written directly. Still to come: several implementations of one trait with different right operands (`Mul<Matrix>` beside `Mul<f64>`), the scalar on the left (`2.0 * m`), compound assignment to elements and the `AddAssign` family, `MatMul`, and `Equal`, `Compare`, `Index`, `IndexSet` and `Contains`.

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
- A package is marked as migrated by `migrated = true` under `[package]` in its manifest; `dovy migrate` writes it. The warning is given once per package.
- Status: implemented: conversion from any value (in generic functions too, which are then expanded per type like reflective ones), fields and elements reached by name or index on values, classes, lists and maps with `x.name` and `x[key]`, `is`, `as` and `as?` with narrowing, and showing a `dyn`. A missing field or element fails with a message. Method calls reach the public methods of the value held, by name, with the arguments converted to `dyn` and checked against the parameters' types when the call runs (arguments go by position; a method that is generic, `mut`, or takes a function, a nullable, `inout`, `lazy` or variadic parameter is not reached yet). Operators apply to the values held: numbers of one type combine as they do statically, an `Int` with a float gives a float, strings join with `+` and compare, `==` compares held values; anything else fails with both values shown.

## 2.16 Type tests and casts

| Form | Result |
|---|---|
| `x is T` | `Bool`, and narrows `x` to `T` in the branch that follows |
| `x is not T` | The negation |
| `x as T` | `T`, or fails if `x` is not a `T` |
| `x as? T` | `T?` |

These apply to class hierarchies, trait objects and `dyn`. Numeric conversion uses the type name, not `as`.

- A test names a type the program can tell at run time: a subclass of a class, a type that implements the trait of an `any` value, another trait that extends it, or the `T` of a `T?`. A test that can never hold, or that names a type parameter, is a compile error; one that always holds is a warning. `x as? T` gives `null` where `x as T` fails with the message `the value is not a T`.
- A test for a trait, `x as? any Scored`, `x as any Scored` or an `is any Scored` arm, asks whether the type of the value held implements the trait, whatever trait the value was held as: an `any Named` that holds a `Half`, which is `Scored`, gives the same value as an `any Scored`. A type with type parameters, a subclass that implements more than its class, a value held as `dyn` and a trait value inside another one count too. `x is any Scored` is not written outside a `match`.
- `x is Port`, `x as? Port` and `x as Port`, for a type with a condition ([32.2](32-facts.md#322-types-with-a-condition)), test the condition.
- After `x is T` in a condition, a `let` local or a parameter `x` is a `T` where the test holds, as after a null check; in a `match`, an `is T` arm narrows the subject the same way.
- Status: implemented for class hierarchies, `any` values, nullable values and `dyn` values.

## 2.17 Type inference

- Local bindings infer their type from the initializer.
- Lambda parameter types are inferred from the expected function type.
- Function parameters are always annotated. A block body with no return type returns `Unit`.
- A return type may be omitted only on an expression-bodied function, property or `const` that is not `pub`. Every `pub` declaration spells out its types, so the API of a library is read from its signatures and never changes because a body changed. A recursive function always declares its return type.
- Inference is local to one function body. A change inside a block-bodied function never changes how another function type-checks, which keeps errors near their cause and incremental builds fast. The one exception is visible at the declaration: the inferred type of a non-`pub` expression-bodied function is its signature. What the compiler infers about a body beside its type, such as whether it may park, is a summary: it never changes a type, and only answers a proof that was asked for ([21.3](21-implementation.md#inferred-summaries)).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

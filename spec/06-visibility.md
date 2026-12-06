# 6. Visibility

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 6.1 Levels

One rule applies to every declaration: types, traits, functions, constants, fields, methods, properties and constructors.

| Modifier | Visible to |
|---|---|
| `private` | The enclosing type, or the file for a top-level declaration |
| none | The package (the directory) |
| `protected` | The declaring type and the types that implement or extend it |
| `pub` | Everyone who imports the package |

```kotlin dovy
pub class Account(pub id: Int, pub(read) var balance: Money) {
    private var history: List<Entry> = []

    pub fun deposit(amount: Money) {
        balance += amount
        log(amount)
    }

    fun audit() = history.count          // package only

    private fun log(amount: Money) {
        history.add(Entry(amount))
    }
}

pub value Point(x: f64, y: f64)          // x and y are as visible as Point
```

## 6.2 Rules

- **Application code needs no modifiers.** Everything in a package sees everything else in it. `pub` marks the API of a library, so the public surface is always explicit and searchable.
- **A member is never more visible than its type.**
- **Fields of a `value` take the visibility of the value.** A value is plain data: anyone who holds one can already copy, compare and destructure it, so hiding its fields protects nothing. A single field can still be marked `private`, which also removes it from destructuring outside the type.
- **`pub(read) var`** makes a field readable by everyone and writable only inside its type. It replaces the private field plus getter pair. There are no getter and setter methods; see [chapter 4](04-type-members.md#no-getters-and-setters).
- **Names carry no visibility.** A leading underscore has no meaning to the compiler. Visibility is always a keyword, so changing it never renames a declaration or its uses.
- **`protected`** is allowed only on members of traits and `open` classes.
- **A constructor** has the visibility of its type unless a modifier is written before the header: `value Email private (raw: String)`.
- **A `pub` declaration cannot expose a less visible type** in its signature. The compiler reports it.
- **Extension functions and `extend` blocks** see only what is visible where they are written. They get no access to private members.
- **Nested types** see the private members of the type that contains them.
- **Tests** live in the package they test and see its package-level declarations, so nothing has to be made public or reached by reflection to be tested.
- **Compile-time code** attached to a declaration, such as `@Derive(Json)`, sees all of its members.

## 6.3 Packages and re-exports

`pub import` re-exports a name, so a package can present one flat API over several internal sub-packages:

```kotlin dovy
// http/api.dovy
pub import http.server.{Server, Route}
pub import http.client.Client
```

A sub-package is a separate package: it sees only the `pub` declarations of its parent and siblings.

## 6.4 Migration mapping

| Source | Dovy |
|---|---|
| Java, PHP `public` | `pub` |
| Java package-private | No modifier |
| Java, PHP `protected` | `protected` |
| Java, PHP `private` | `private` |
| Java private field with a getter only | `pub(read) var` or an immutable `pub` field |
| Python `__name` | `private` |
| Python `_name` | `private` when no other file uses it, no modifier otherwise |

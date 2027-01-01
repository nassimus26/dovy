# 6. Visibility

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 6.1 Levels

One rule applies to every declaration: types, traits, functions, constants, fields, methods, properties and constructors. **Everything is private unless it says otherwise.**

| Modifier | Visible to |
|---|---|
| none | The enclosing type, or the file for a top-level declaration |
| `internal` | The package (the directory) |
| `protected` | The declaring type and the types that implement or extend it |
| `pub` | Everyone who imports the package |

There is no `private` keyword: private is what a declaration is when nothing is written.

```kotlin dovy
pub class Account(pub id: Int, pub(read) var balance: Money) {
    var history: List<Entry> = []        // only Account sees it

    pub fun deposit(amount: Money) {
        balance += amount
        log(amount)
    }

    internal fun audit() = history.count  // the package

    fun log(amount: Money) {             // only Account
        history.add(Entry(amount))
    }
}

pub value Point(x: f64, y: f64)          // x and y are as visible as Point

fun main() {                             // the entry point needs no modifier
    let a = Account(1, Money(100))
    a.deposit(Money(5))
}
```

## 6.2 Rules

- **Private by default.** A declaration is seen only by its type or its file until a modifier widens it. Widening is a decision that is written down and can be searched for, and every declaration without a modifier has all of its users in one place, so the compiler can report it as unused, and renaming or changing it never breaks another file.
- **`internal`** opens a declaration to its whole package. `pub` marks the API of a library, so the public surface is always explicit.
- **A member is never more visible than its type.** `pub` on a member means "as visible as the type": a `pub` method of a file-private class is visible in that file.
- **Fields of a `value` take the visibility of the value.** A value is plain data: anyone who holds one can already copy, compare and destructure it, so hiding its fields protects nothing. Data that must stay hidden belongs in a class. The header fields of a `@Data` class follow the same rule.
- **Trait members take the visibility of the trait.** The methods and properties a trait declares are its contract, and `protected` restricts one of them to implementing types. Fields of a trait with state follow the general rule: private to the trait unless marked.
- **Implementing and overriding keep the visibility** of the member implemented or overridden, so no modifier is repeated. An `open` member with no modifier is `protected`.
- **Enum variants** take the visibility of the enum, and **members of an `extend` block** with no modifier are visible in the file where the block is written.
- **`pub(read)`** makes a declaration readable by everyone while changing it stays inside its type. On a `var` field, it can be read everywhere and assigned only inside its type; it replaces the private field plus getter pair. There are no getter and setter methods; see [chapter 4](04-type-members.md#no-getters-and-setters). On a type, everyone can use it, read its fields and destructure it, while only the type itself can construct it or change its fields (`copy` included): `pub(read) value Email(raw: String)`.
- **A `set` block** has the visibility of its property.
- **Names carry no visibility.** A leading underscore has no meaning to the compiler. Visibility is always a keyword, so changing it never renames a declaration or its uses.
- **`protected`** is allowed only on members of traits and `open` classes.
- **A constructor** has the visibility of its type, or is private to the type when the type is `pub(read)`.
- **A declaration cannot expose a less visible type** in its signature. The compiler reports it.
- **Extension functions and `extend` blocks** see only what is visible where they are written. They get no access to private members.
- **Nested types** see the private members of the type that contains them.
- **Tests** can use every declaration of the project, whatever its visibility, without widening it: test access belongs to the referring test code, exists only in test builds, and never changes a declaration's visibility or the public API ([19.2](19-testing.md#192-test-access-every-member-whatever-its-visibility)).
- **Compile-time code** attached to a declaration, such as `@Derive(Json)` or `@Controller`, sees all of its members, and the code it generates may call them.

## 6.3 Packages and re-exports

`pub import` re-exports a name, so a package can present one flat API over several internal sub-packages:

```kotlin dovy
// http/api.dovy
pub import dovy.http.server.{Server, Route}
pub import dovy.http.client.Client
```

A sub-package is a separate package: it sees only the `pub` declarations of its parent and siblings.

## 6.4 Migration mapping

| Source | Dovy |
|---|---|
| Java, PHP `public` | `pub` |
| Java package-private | `internal` |
| Java, PHP `protected` | `protected` |
| Java, PHP `private` | No modifier |
| Java private field with a getter only | `pub(read) var` or an immutable `pub` field |
| Python `__name` | No modifier |
| Python `_name` | No modifier when no other file uses it, `internal` otherwise |
| Python public names | `pub` when another package imports them, `internal` when another file of the package uses them, no modifier otherwise |
| Rust `pub`, `pub(crate)`, private | `pub`, `internal`, no modifier |

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

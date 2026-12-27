# 1. Lexical structure

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 1.1 Source text

- Source files are UTF-8 and end in `.dovy`. *(Locked)*
- Line endings are LF or CRLF. The formatter writes LF.
- Indentation is four spaces. Tab characters are rejected outside string literals.
- **What you read is what compiles.** Bidirectional control characters (U+202A to U+202E, U+2066 to U+2069, U+200E, U+200F, U+061C) are rejected anywhere in a source file, comments and string literals included; a string that needs one writes it as an escape, `\u{202E}`. This closes the attack in which a reviewer sees different code from the code the compiler builds.

## 1.2 Comments

```kotlin dovy
// line comment
/* block comment, /* which nests */ */
/// documentation comment, attached to the declaration that follows
```

Documentation comments are Markdown. Code blocks inside them are compiled and run by `dovy test`.

## 1.3 Identifiers

An identifier starts with a Unicode letter or `_` and continues with letters, digits or `_`.

| Kind | Convention | Example |
|---|---|---|
| Types, traits, enum variants | `UpperCamel` | `HttpServer`, `NotFound` |
| Functions, methods, variables, fields | `lowerCamel` | `readAll`, `userCount` |
| Constants | `UPPER_SNAKE` | `MAX_RETRIES` |
| Packages and files | `lower_snake` | `http_client.dovy` |

The conventions are enforced by a lint, not by the compiler, so migrated code with other names still compiles. A lone `_` is a discard: it can be assigned to and never read.

One rule is enforced by the compiler, because patterns depend on it ([8.2](08-control-flow.md#patterns)): a name that starts with an uppercase letter is never a new binding in a pattern.

Identifiers follow Unicode UAX #31 and are compared after NFC normalization, so `é` typed as one code point or as `e` plus an accent is the same name. A lint, following UAX #39, reports an identifier that mixes scripts in a confusable way, such as a Latin `a` next to a Cyrillic `а`, and two names in one scope that differ only by confusable characters.

## 1.4 Keywords

Reserved words, which cannot be used as identifiers:

```
and       as        assert    async     await     break     class     const
continue  else      enum      extend    false     for       fun       if
import    in        inout     internal  is        let       match     mut
not       null      or        override  protected pub       return    self
Self      static    super     then      trait     true      unsafe    var
weak      where     while
```

Contextual words, which are keywords only in the position where they are meaningful and are ordinary identifiers elsewhere:

```
value   type   shared   open   by   use   get   set   init   it
lazy    test   bench    comptime    annotation    on    select    after    from
seq     blocking    field    any    some    dyn    out     read
requires    ensures     fact     depends
```

`value` is contextual on purpose: it is one of the most common variable names in real code. There is no `interface` and no `abstract` keyword: `trait` covers both ([chapter 5](05-traits-and-inheritance.md)).

## 1.5 Literals

### Integers

```kotlin dovy
42        1_000_000        0xFF_FF        0b1010        0o755
```

An integer literal takes its type from where it is used: `let b: u8 = 200`. Where a float type is expected it is a float, so `let x: f64 = 1` and `Point(1, 2)` need no `.0`; this is a property of the literal, not a conversion, and a variable of type `Int` is never accepted there ([25.4](25-semantics.md#254-inference)). With no other information it is `Int`. A literal that does not fit its type is a compile error.

### Floating point

```kotlin dovy
3.14      1e9      6.022e23      1_000.5
```

A float literal is `Float` unless the context asks for another float type, such as `f32`. A digit is required on both sides of the point.

### Durations

```kotlin dovy
250ms     5s     2min     1h     7d     1h + 30min
```

An integer followed by `ns`, `us`, `ms`, `s`, `min`, `h` or `d` is a `Duration`. Write `200ms` for two hundred milliseconds and `8300us` for 8.3 milliseconds.

For a parameter of type `ByteSize`, import `memory.ByteSize` and write `ByteSize.kib(16)`. For an `Int` byte count, use `16 * 1024`. Size units are not numeric literal suffixes.

### Booleans and null

`true`, `false`, `null`.

### Characters

```kotlin dovy
'a'     '\n'     '\u{1F600}'
```

A `Char` is one Unicode scalar value.

### Strings

```kotlin dovy
"Hello $name, you have ${items.count} items"
"Price: ${price:.2}"                    // format specification after a colon
"A literal \$ sign"
```

| Escape | Meaning |
|---|---|
| `\n` `\r` `\t` | Newline, carriage return, tab |
| `\\` `\"` `\'` `\$` | The character itself |
| `\0` | Null character |
| `\u{...}` | Unicode scalar, 1 to 6 hex digits |

`$name` interpolates a single identifier. `${expr}` interpolates any expression, optionally followed by `:` and a format specification. So `"$user.name"` shows `user` followed by the text `.name`; when `user` has a field `name`, the compiler warns and suggests `${user.name}` (`run/interp_member.dovy`).

Multi-line strings use three quotes. The common leading indentation and the first and last line breaks are removed:

```kotlin dovy
let sql = """
    select id, name
    from users
    where active
    """
```

Raw strings have no escapes and no interpolation: `r"C:\temp\$file"` and `r"""..."""`.

### Collections and tuples

```kotlin dovy
[1, 2, 3]                    // List<Int>
["a": 1, "b": 2]             // Map<String, Int>
[]                           // empty list, type from context
[:]                          // empty map, type from context
(1, "one")                   // tuple
```

A list literal becomes a `Set` or a fixed-size `Array` when the context asks for one: `let s: Set<Int> = [1, 2, 3]`. A trailing comma is allowed in every bracketed list.

## 1.6 Operators and punctuation

```
+   -   *   /   %   **     arithmetic and power
@                          matrix product (binary); annotation (before a declaration)
&   |   ^   ~   <<  >>     bitwise
==  !=  === !==            equality and identity
<   <=  >   >=             comparison
??  ?.  ?[  ?              null and error handling
..  ..<                    ranges
=   +=  -=  *=  /=  %=  **=  @=  ??=  &=  |=  ^=  <<=  >>=      assignment
->  :   ,   .   ...    $
(   )   [   ]   {   }
```

Word operators: `and`, `or`, `not`, `in`, `not in`, `is`, `is not`, `as`, `as?`.

There is no `++`, `--`, `&&`, `||` or `!`. `?.` and `?[` are single tokens with no space inside.

## 1.7 Statement termination

There are no semicolons. A line break ends a statement unless one of these holds:

- the line ends with a binary operator, a comma, `=`, `->` or an opening bracket;
- the next line starts with `.`, `?.`, a closing bracket, or a binary operator that cannot also begin an expression or a pattern (so not `-`, `..`, `..<` or `is`);
- the break is inside `()` or `[]`;
- the next line starts with `requires` or `ensures` after a function's signature or another such clause, or with the `{` or `=` of the body after the last clause ([32.6](32-facts.md#326-across-functions-requires-and-ensures); a design, not built).

```kotlin dovy
let names = users
    .filter { it.active }
    .map { it.name }

let total = price +
    tax
```

A line starting with `-` always begins a new statement, so that `-x` on its own line is never read as a subtraction from the previous line. Since `let x = 100 + 20` followed by `- 5` on the next line would then silently give `120`, an expression statement whose value is dropped (an operator, a literal or a name, such as `- 5` or `x == 1`) is warned about, and the warning says how to continue the line before: end it with the operator, or put the expression in parentheses. `_ = ...` drops a value on purpose. The same holds for `..` and `..<` (an open range) and for `is` (a type-test pattern in a `match` arm). A line starting with `@` is always an annotation; the matrix product `@` must have its left operand on the same line. A line starting with `(`, `[`, `{` or `?` also begins a new statement: a call's parentheses, an index, a trailing lambda and postfix `?` stay on the line of what they apply to.

Identifiers may use any Unicode letter, so mathematical code can name things as the paper does: `let θ = α * Δt`.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

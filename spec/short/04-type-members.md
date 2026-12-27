# 4. Short versions

## Intro

What goes inside a type: fields, construction, methods, properties, static members and nested types.

## 4.3

{example}

- Use the members by name. `self.x` is needed only when a local has the same name.
- In a `value`, a method that changes it is written `mut fun`, and works only on a `var`.
- In a `class`, any method can change the `var` fields.

## No getters and setters

A field is read and written directly. Each need that a getter or a setter covers has a shorter form:

{table}

## 4.6

A type can be declared inside another: `Parser.Position`. Inside the outer type, use its short name. It is private unless marked `pub`, and holds no hidden link to an outer object.

{example}

## 4.7

`extend` adds methods, properties or a trait to an existing type, even a built-in one. It cannot add fields or see private members.

{example}

You can implement a trait for a type only in the package of one of the two, so that two libraries never disagree.

## Data classes: `@Data`

`@Data` makes a class compare, hash and print by its content, and gives it `copy`:

{example}

- Only the fields of the header count.
- On a `value` it is not needed: values have all this already.
- If the objects can form a cycle, mark `@Key` fields so that a comparison ends.

## Equality and hashing for identity classes

A customer stays the same customer when their address changes. Mark with `@Key` the fields that say who it is:

{example}

`==` and `hash()` then use those fields only. A `@Key` field should not change. `===` still tells whether it is the same object.

## Controlling `show()`

`@Hidden` on a field keeps it out of the printed text, so that a password never reaches a log. To print another way, write `show()` yourself.

{example}

## Builders: `@Builder`

Most objects are built in one call, with named and default arguments. When you need several steps, `@Builder` writes a builder:

{example}

`build()` returns a `Result`: an error if a field with no default was never set. A partly filled builder can be kept and used again.

## Columns: `@Soa`

`@Soa` stores a list of values as one list per field. A loop that reads one field then runs faster, because it does not load the others.

{example}

You use it like a normal list: `ps[i]`, `ps.add(p)`, `for p in ps`. Each column is also a list of its own, `ps.x`.

## Ordering: `@Derive(Ord)`

{example}

`@Derive(Ord)` gives a type `<`, `>` and sorting. Fields are compared in the order they are declared, the first difference decides, and `null` comes first. An enum is ordered by its variants.

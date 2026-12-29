# 13. Short versions

## Intro

Annotations such as `@Data` or `@Cached` add behaviour to your code, and some code can run while the program is compiled. Everything they do is checked by the compiler, so mistakes appear before the program runs.

## 13.2

| Annotation | On | What it does |
|---|---|---|
| `@Data` | A class | Compares, prints and copies it by its content |
| `@Derive(Ord, Json)` | A type | Writes the code of these traits for you |
| `@Builder` | A type | Lets you build it in several steps |
| `@Hidden` | A field | Keeps it out of the printed text and the logs |

## 13.3

{example}

- An annotation is declared like a value, and `on` says where it can be written.
- Alone, it only carries information that other code can read.
- Its arguments must be known when the program is compiled.

## 13.4

{example}

The compiler computes the value of a `const` and the content of a `comptime { ... }` block. The code there cannot read the clock or the network, so a build always gives the same result. `embed(path)` includes a file of the project in the program.

## 13.5

Code can look at a type, for example to list its fields. Dovy does this while compiling: a wrong field is a compile error, and the program carries nothing extra.

{example}

## Compile-time reflection

In a generic function, ask the type itself:

| Write | You get |
|---|---|
| `T.name` | Its name |
| `T.fields` | Its fields, to loop over |
| `T.kind` | Value, class, enum, and so on |
| `T.typeArgs` | For `Page<User>`, the type `User` |

{example}

## Runtime reflection: `@Derive(Reflect)`

When a type is known only while the program runs, mark it `@Derive(Reflect)`:

{example}

Only the marked types can be read this way. `TypeInfo.find(name)` finds one by its name.

## 13.6

An annotation with an `apply` function acts on what it is written on. It can check a declaration, register it, wrap a function, write methods, or implement a trait.

{example}

## Aspects: wrapping a whole type, and composed annotations

Write an annotation on a class to apply it to each of its methods:

{example}

You can also group several under one name: `annotation Service = [Component, Transactional]`. The editor shows every wrapper applied to a function.

## Changing what an annotation does

| You want | Write |
|---|---|
| One method left out | `@Unwrapped(A)` on it |
| Another behaviour under the same name | Your own annotation, imported in its place |
| On in production, off in development | A switch in the configuration |
| Off in a test | `replacing(A, with = B) { ... }` |

## 13.7

`@Derive` writes the usual code for a type: `Eq`, `Hash`, `Ord`, `Show`, `Default`, `Json`, `Row` for a database, `Args` for the command line. A package can offer its own.

## 13.9

You can write annotations as powerful as those of the standard library. They are ordinary Dovy code, tested like the rest.

## The declarations an annotation sees

`apply` receives the declaration as an object, with its `name`, its `annotations`, and `error(...)` to report a mistake at that place. A type gives its `fields` and `methods`; a function gives its `params` and `returnType`.

## Reading bodies and packages

An annotation reads the code of a function with a `for`: `target.body.calls` lists what it calls, `target.body.nodes` everything it does. `target.package.types` lists the types of the package.

{example}

## What an annotation may produce

It can add methods to the type, add declarations to the package, or write a file, such as an API description. It never changes the code you wrote.

## Seeing every use: `finish`

`finish` runs once, after all the uses of an annotation, and receives them all. A router uses it to refuse two identical routes.

{example}

## Testing an annotation

{example}

`assertCompiles` and `assertCompileError` compile a piece of code, and `assertExpands` compares the code the annotation wrote with a saved copy.

## Seeing generated code

`dovy expand <file>` prints the file with everything the annotations added. In the editor, point at an annotation to see what it wrote.

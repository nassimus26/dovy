# 8. Short versions

## Intro

`if`, `match` with patterns, loops, cleanup with `use`, and sequences made one element at a time.

## 8.2

{example}

- The arms are tried from top to bottom, and the first that matches is taken.
- **Every case must be covered.** Add a variant to an enum, and the compiler shows each `match` to update.
- For types with too many values, such as text, end with `else ->`.

## Patterns

{example}

- A lowercase name takes the value; an uppercase one names a type, a variant or a constant.
- Patterns nest: `Ok(Point(x, 0))`, `[first, ...rest]`.
- `a | b` matches either, and `1..9` a range.

## 8.6

{example}

`seq { ... }` makes elements one at a time: each `yield(x)` gives one, then waits until the next is asked for. The block can read a file or a database, so pages of results become an ordinary loop:

{example}

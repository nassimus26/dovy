# 22. Short versions

## Intro

The exact syntax of the language, for those who write tools for Dovy. To learn it, start with [the tour](00-tour.md).

## 22.8

When the same sign can mean two things, these rules decide:

- `{` after a call, on the same line, starts a lambda. After `if`, `for`, `while` or `match`, it starts the body.
- `(`, `[` or `?` at the start of a line begins a new statement.
- `<` after a name opens type arguments when a matching `>` follows; otherwise it compares.

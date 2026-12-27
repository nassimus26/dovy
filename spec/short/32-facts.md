# 32. Short versions

## Intro

After `if name != null`, the compiler knows that `name` is not null. That is a **fact**. Dovy already uses facts about null and about types.

The same works for numbers, text and lists, for example "this port is between 1 and 65535". The [language guide](../docs/08-language-guide.md#conditions-the-compiler-checks) shows it with programs you can run.

## 32.1

A condition is a simple test that the compiler can decide by itself: a comparison, a sum, a count, joined by `and`, `or` and `not`.

## 32.2

Give a name to a type with a condition:

{example}

A `Port` is still an `Int`. An `Int` becomes a `Port` only when the compiler knows that the condition is true, or after a check.

## 32.3

A fact can come from a type, from a constant, or from a test in your code:

{example}

## 32.4

In a loop, the compiler keeps what stays true at every turn:

{example}

## 32.5

A fact about a variable is lost when the variable changes. A field of a class can be changed by other code, so it keeps no fact: copy it into a `let` first.

## 32.6

`requires` says what the caller must respect. `ensures` says what the function promises:

{example}

## 32.7

Some properties are too complex for the compiler, such as "this list is sorted". You name them with a function, and the compiler remembers where they hold.

## 32.8

| The compiler finds that the condition | Result |
|---|---|
| Is always true | No check |
| Can never be true | An error when you build |
| May be false | A check when the program runs |

## 32.9

What is proved never depends on the machine or on the version of the compiler: the steps are fixed, and described here for those who write a compiler.

## 32.10

A proved condition makes the program faster and safer: no check of the index, of the division by zero, or of the size of a number.

{example}

## 32.11

Facts follow the same rules in generic code and in classes. After a call that changes a variable, only what the function promises is known.

## 32.12

`dovy check --facts` lists the conditions that are proved, and those that remain checks.

## 32.13

The error says what was needed, what is known, and where to add a test:

{example}

A test whose answer is already known gets a warning, in the build and in the editor: it can be removed.

## 32.14

A complete example: a sort that promises a sorted list, with the same elements as before.

{example}

## 32.15

There is no proof language to learn, and nothing that depends on luck or on a time limit. Conditions are ordinary Dovy.

## 32.16

- **Works today:** `where` on types, `requires` and `ensures`, conditions that call your own function, named facts, `dovy check --facts`, and the warning about a test whose answer is known.
- **Not yet:** in a `requires` or an `ensures`, the fields of the object a method is called on.

## 32.17

The time to check a function is limited by design, so facts must not make your builds slow.

## 32.18

Dafny and SPARK can prove more, but they ask you to write more. Dovy proves the simple things by itself, and checks the rest when the program runs.

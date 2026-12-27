# 16. Short versions

## Intro

`dovy migrate` translates a project into Dovy, then runs its own tests to check the result. It works for Python files today; Java, PHP and Rust are planned.

## 16.1

{example}

After a migration, the tests of the project still pass, and a report says what was tested, what was not, and how speed and memory changed.

## What "behaves the same" means

A migration is accepted only when:

- every test that passed before still passes;
- the old and the new program give the same results on the same inputs;
- everything that could not be translated is listed in the report.

## 16.2

1. **Read** the project with the tools of its own language.
2. **Run** its tests, to learn the types it really uses.
3. **Translate** one part at a time, with an AI model.
4. **Check** that each part compiles and behaves like the original. If not, try again.
5. **Report** what was done.

## 16.3

The tool looks at how the code is used to choose the right Dovy form:

| Question | Result |
|---|---|
| Is it plain data, or an object with an identity? | `value` or `class` |
| Can it be null? | `T` or `T?` |
| Is it used by several threads? | `class` or `shared class` |
| Can this exception leave the function? | `Result` |

## 16.4

When Dovy and the original language behave differently, the translated code first uses a type that behaves like the original. It becomes ordinary Dovy where that is proven safe.

## 16.5

{table}

## 16.6

Translated code can keep calling its original libraries at first. The best-known frameworks are then replaced one by one with their Dovy equivalent: PyTorch by `tensor` and `ml`, for example.

## 16.9

These are goals, not measurements:

{table}

## 16.10

Java first, because its types make the translation reliable. Then Python, where the gain is largest, then PHP and Rust.

## 16.11

The same tool will also be offered as a website, and as a service you install in your own network for code that must not leave it.

## 16.12

The porting kit is what the model reads to write good Dovy: the language, tables of equivalents, and pairs of original and translated code.

## 16.13

Dovy keeps the tests, the tables and the examples up to date, not a translator written by hand for each language.

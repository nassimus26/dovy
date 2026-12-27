# 26. Short versions

## Intro

How Dovy changes over time without breaking your programs.

## 26.1

| Thing | Version |
|---|---|
| The `dovy` tool and the standard library | `1.4.2`: a new minor version does not break your code |
| The language | An edition, such as `2027`. The tool compiles all of them |
| Packages | `1.4.2`: a breaking change needs a new major version |

## 26.2

A new version every eight weeks, and a new edition at most every three years.

## 26.3

From version 1.0, a program that builds with 1.x also builds with every later 1.y, and does the same thing. Only security and safety fixes can be an exception, and they are announced.

## 26.4

A function that will go away is marked `@Deprecated`. It still works, you get a warning, and `dovy fix` replaces it for you when it can.

## 26.5

A change of the language starts as a written proposal: why, how, and what happens to existing code. It may first be tried as `@Experimental`.

## 26.6

Report a security problem privately, at the address given in the repository. `dovy audit` tells you if one of your packages has a known problem.

## 26.7

- **The code** is free to use, under the MIT or the Apache 2.0 licence, as you prefer.
- **The documentation** is under CC BY-NC-ND 4.0.

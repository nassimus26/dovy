# 1. Short versions

## Intro

How a Dovy source file is written: names, keywords, literals, operators, and where a statement ends.

## 1.3

A name starts with a letter or `_`, and continues with letters, digits or `_`. Accents and any alphabet are allowed.

{table}

A lint checks these conventions; the compiler does not refuse other names. A lone `_` is for a value you do not need.

## 1.7

There are no semicolons: a statement ends at the end of its line. It continues on the next line when:

- the line ends with an operator, a comma, `=`, `->` or an opening bracket;
- the next line starts with `.` or `?.`;
- you are inside `()` or `[]`.

```kotlin dovy
fun main() {
    let names = ["Ada", "Alan", "Grace"]
        .filter { it.charCount() > 3 }
        .map { it.upper() }
    print(names)

    let total = 40 +
        2
    print(total)
}
```

```text
[ALAN, GRACE]
42
```

# Projects, packages and tests

**Level 9 · Intermediate.** Splitting a program into packages, making names public, and testing it with `dovy test`.

## A project with a package

A project is a directory with a `dovy.toml`. Every `.dovy` file in `src/` belongs to the root package, and each directory under `src/` is a package of its own, named by its path. Create a project and a `pricing` package:

```bash
dovy new shop
mkdir shop/src/pricing
```

```kotlin dovy
// file: shop/src/pricing/pricing.dovy
// The prices of a cart, with discounts.

pub value Item(pub name: String, pub cents: Int, pub quantity: Int = 1)

pub fun total(items: List<Item>): Int = items.sumOf { it.cents * it.quantity }

pub fun discounted(cents: Int, percent: Int): Int = cents - cents * percent / 100

test "a total counts every unit" {
    assert total([Item("pen", 150, 2), Item("book", 1200)]) == 1500
}

test "a discount takes a percentage off" {
    assert discounted(1000, 15) == 850
    assert discounted(0, 50) == 0
}
```

```kotlin dovy
// file: shop/src/main.dovy
import pricing.{Item, total, discounted}

fun main() {
    let cart = [Item("pen", 150, 2), Item("book", 1200), Item("lamp", 2999)]
    let sum = total(cart)
    print("total: ${sum / 100}.${sum % 100} EUR")
    print("with 10% off: ${discounted(sum, 10)} cents")
}
```

```text
shop$ dovy run
total: 44.99 EUR
with 10% off: 4050 cents
```

## Visibility

Everything is private by default: to its type for members, to its file for top-level declarations. `pub` makes a declaration visible to other packages, `internal` to the other files of the same package. Only what `pricing` marks `pub` can be imported by `main.dovy`. Here the `Item` fields are `pub` too, so other packages can read them.

`import pricing.{Item, total, discounted}` brings those names in; `import pricing` alone lets you write `pricing.total(...)`.

## Tests

A `test` block sits next to the code it checks, and `assert` checks a condition. Test code is left out of normal builds entirely. `dovy test` finds every test of the project, runs them in parallel, and reports:

```text
shop$ dovy test
test result: ok. 2 passed, 0 failed; 0.00 s
```

When an `assert` fails, the report shows the expression, the values on each side and the line. Tests can also go in `*_test.dovy` files or a `tests/` directory, and `dovy test --coverage` shows which lines the tests ran.

## Formatting

`dovy fmt` formats every file in the one standard style, and `dovy fmt --check` fails when a file is not formatted, which is what continuous integration runs. There are no options to argue about.

## Try it

Add `fun withTax(cents: Int, percent: Int): Int` to `pricing` with two tests, one of them on an empty cart.

Previous: [Closures and pipelines](08-closures-and-pipelines.md) · Next: [Dependencies](10-dependencies.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.

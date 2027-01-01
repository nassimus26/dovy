# Dovy for Python developers

This guide is for people who write Python and want to read or write Dovy. It is also part of the porting kit (spec [16.12](../spec/16-migration.md#1612-the-porting-kit)) that `dovy migrate kit --from python` writes for a model translating Python code, so every example here compiles with the `dovy` on `main` (the snippets are parts of programs: a statement belongs inside a function).

Dovy is compiled ahead of time, statically typed, and memory-managed by reference counting with a cycle collector. Most of what you write in Python has a direct form; the differences that matter are listed in section 9, with the `compat.py` function that keeps Python's behaviour where it differs.

## 1. A first program

```kotlin dovy
fun main() {
    let names = ["Ada", "Grace", "Linus"]
    for (i, name) in names.indexed() {
        print("${i}: ${name}")
    }
}
```

- `def` is `fun`; blocks use braces, not indentation; there is no `:` after a header.
- `let` binds once, `var` can be assigned again. Python's names are all `var`; a translation uses `let` wherever the name is never reassigned.
- f-strings are string templates: `"${expr}"`, or `"$name"` for a plain name.
- `enumerate(xs)` is `xs.indexed()`, which gives `(index, element)` tuples.

## 2. Types

| Python | Dovy |
|---|---|
| `int` | `Int` (64 bits, overflow fails instead of growing; `BigInt` when a value can exceed it) |
| `float` | `f64` (`f32`, `f16`, `bf16` for tensors) |
| `bool`, `True`, `False` | `Bool`, `true`, `false` |
| `str` | `String` (UTF-8; `byteCount`, `charCount()`) |
| `c.isalpha()`, `c.isnumeric()`, `c.isalnum()`, `unicodedata.category(c)`, `unicodedata.combining(c)` | `c.isLetter`, `c.isNumeric`, `c.isAlphanumeric`, `c.generalCategory`, `c.combiningClass` (properties of a `Char`) |
| `regex`'s `\p{L}`, `\p{N}` | the same in `Regex` (`re` has no `\p`) |
| `(?=...)`, `(?<=...)` look-around | the same in `Regex`; a look-behind has one width, as in `re` |
| `WORD = re.compile(r"\w+")` at module level | `lazy let WORD = Regex(r"\w+")` |
| `None`, `Optional[T]` | `null`, `T?` |
| `list[T]`, `dict[K, V]`, `set[T]` | `List<T>`, `Map<K, V>`, `Set<T>` |
| `tuple[A, B]` | `(A, B)`, fields `.0` and `.1` |
| `Any`, an untyped object | `dyn` |
| `typing.Protocol`, an ABC | a `trait` |
| `@dataclass(frozen=True)` | a `value` type |

Collections are values with copy-on-write: `let b = a` then changing `b` leaves `a` unchanged, unlike Python where both names share one list. Classes (`class`) keep Python's reference behaviour.

Where an object keeps a list it was given and changes it, and the caller reads its own list afterwards, both must hold one list: use `py.PyList<T>` from `compat.py`, a class with Python's `append`, `get` and `set` (negative indices from the end), `pop`, `addAll` for `extend`, and `clear`.

So a Python function that changes a list or dict it was given, for its caller to see, takes it `inout`, and the caller passes its variable with `&`:

```kotlin dovy
fun restock(stock: inout Map<String, Int>, name: String) {
    // Python: stock[name] = stock.get(name, 0) + 1
    stock[name] = (stock[name] ?? 0) + 1
}

fun pensInStock(): Int {
    var stock: Map<String, Int> = [:]
    restock(&stock, "pen")
    return stock["pen"] ?? 0
}
```

Function parameters and results are typed; local types are inferred:

```kotlin dovy
fun mean(xs: List<f64>): f64 = xs.sum() / f64(xs.count)

fun greet(name: String, greeting: String = "Hello"): String = "${greeting}, ${name}"
```

Named arguments work as in Python: `greet("Ada", greeting = "Hi")`. Variadic `*args` and `**kwargs` become a `List` or a `Map<String, dyn>` parameter.

## 3. None and errors

`None` checks become nullable types. `x?.field` reads through a possibly-null value, `a ?? b` gives `b` when `a` is null, and `?? return ...` leaves early:

```kotlin dovy
fun port(config: Map<String, String>): Int = config["port"]?.toInt() ?? 8080
```

Exceptions split in two:

- **Expected failures** (a missing file, bad input) return `Result<T>`; `?` passes the error to the caller, like letting an exception propagate. `.orFail("message")` turns an error into a failure, `.ok()` drops it.
- **Bugs** (an index out of range, an assertion) are failures: they unwind and end the task, and `runCaught { ... }` catches them where a program must keep going.

A `with` block is a `use` binding, closed when the block ends:

```kotlin dovy
import dovy.fs.{File}

fun check(path: String): Result<String> {
    use file = File.open(path)?
    Ok("opened")
}
```

## 4. Classes

The header of a class is its constructor; there is no `__init__` and no `self.` in front of fields:

```kotlin dovy
class Account(pub let owner: String, pub var balance: Int = 0) {
    pub fun deposit(amount: Int) {
        balance += amount
    }
}
```

- Members are private unless marked `pub`; `internal` makes them visible to the package. There is no `_name` convention.
- `@property` is `pub get name: T = ...`; a setter that checks is `set name(v) { ... }`.
- `__eq__` and `__hash__` are generated for `value` types; `__str__` is `Show`.
- One class has at most one superclass. Multiple inheritance of behaviour uses traits; a class hierarchy whose bases hold state and call `super()` cooperatively is translated with `compat.py` objects (section 9).

## 5. Collections and comprehensions

Comprehensions are chains of lambdas; `it` names a lambda's single parameter:

```kotlin dovy
let words = ["pear", "fig", "apple"]
let long = words.filter { it.charCount() > 3 }.map { it.upper() }
let total = words.sumOf { it.charCount() }
```

- `sorted(xs, key=f)` is `xs.sortedBy { f(it) }`, a stable sort like Python's, so `key=(a, b)` is `sortedBy { b }` then `sortedBy { a }`.
- `Map` keeps insertion order, as `dict` does.
- `d.get(k, default)` is `d[k] ?? default`; `d[k]` itself gives `V?`.
- `xs[-1]` and `xs[1:4]` are `xs.last` and `xs.drop(1).take(3)` when the indices are known to be in range; `py.at` and `py.slice` keep Python's rules for negative or out-of-range indices.

## 6. Concurrency

There is no `async def` and no event loop to manage: every function may block, and blocking parks a lightweight fiber, not a thread. `asyncio.gather` and threads become `async` blocks and `await`:

```kotlin dovy
let user = async { fetchUser(id) }
let orders = async { fetchOrders(id) }
show(await user, await orders)
```

Tasks are structured: a task never outlives the block that started it. Data shared between tasks lives in a `shared class`, whose methods take its lock; there is no global interpreter lock, so tasks run in parallel.

## 7. Modules

A file belongs to the package of its directory, whose name is a lowercase identifier (a folder of data files, such as `src/EN/`, may be named anything); `import x.y` and `from x.y import z` are `import x.y` and `import x.y.{z}`. A project has a `dovy.toml` (as `pyproject.toml`), and `dovy add` adds a dependency. Python packages stay usable from Dovy (spec chapter 15): `import py "numpy" as np`.

## 8. NumPy and PyTorch

`src/std/tensor` has `Tensor<T>` with NumPy's broadcasting and `@` for matrix products, and reads and writes `.npy` files. `src/std/ml` has layers, losses and optimizers named after PyTorch's (`Linear`, `Conv2d`, `MultiHeadAttention`, `crossEntropy`, `AdamW`), and saves checkpoints as safetensors with PyTorch's parameter names; the mapping is the table of spec 16.6.

## 9. Where Python and Dovy differ

These forms compile in both languages but give different results. A translation keeps Python's behaviour with `compat.py` (`import dovy.compat.py`) unless it can show that the operands make the two agree:

| Python | Dovy's own form differs because | Keep Python's behaviour with |
|---|---|---|
| `a or b`, `a and b`, `if x:` on any value | `or`, `and`, `if` take a `Bool` | `py.orValue(a, b)`, `py.andValue(a, b)`, `py.truthy(x)` |
| `a // b`, `a % b` | `/` and `%` round toward zero | `py.floorDiv(a, b)`, `py.mod(a, b)` (`floorDivFloat`, `modFloat` for floats) |
| `round(x)` | Python rounds ties to even (`round(2.5)` is `2`) | `py.round(x)` |
| `xs[-1]`, `xs[a:b:c]`, `range(a, b, c)` | indices must be in range | `py.at`, `py.slice`, `py.range` |
| `str(0.1)`, `repr(xs)`, `print(4.0)` | Dovy's text for floats and lists differs | `py.str(x)`, `py.repr(x)` |
| `f"{x:.2f}"`, `format(x, ",d")` | no format specifications in templates | `py.format(x, ".2f")` |
| `int(text)`, `text.split()` | `toInt()` also reads `0x10`; `split(" ")` keeps empty parts | `py.int(text)` (a `Result`), `py.split(text)` |
| `raise ValueError(...)` caught by `except` | errors are values | `Result<T, py.PyError>`, tested with `e.type == "ValueError"` |
| `int` past 64 bits | `Int` fails on overflow | `BigInt` |
| classes with cooperative `super()` and several stateful bases | one superclass only | `py.PyClass`, `py.PyObject` (C3 method resolution order) |
| untyped values that change type | static types | `dyn` |

The porting kit's pairs (`tests/porting/python/` in the repository) show each row in a complete program next to its Python original, and a test checks that both print the same.

## 10. Migrating a program

`dovy migrate` translates a Python program with a model of your choice and checks the result (spec 16.2):

```bash
# Run the original once under a tracer: the types it saw, and its calls as tests.
dovy migrate profile --from python app.py --tests recorded.dovy
# Translate unit by unit; the model is any command that reads a prompt and prints Dovy.
dovy migrate --from python app.py --out app-dovy --model-command "my-model-cli" \
    --types dovy-profile.json --tests recorded.dovy --compare
```

The result compiles, passes the recorded tests and prints what the original prints, or `dovy migrate` says which check failed. `--dry-run` writes the prompts instead, and `dovy migrate kit --from python` writes this guide, the specification, `compat.py` and the porting pairs for tools that drive a model themselves.

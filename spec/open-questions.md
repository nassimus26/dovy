# Settled questions

[Back to the index](../SPEC.md)

There are no open questions. Every question below was settled on 2026-12-06 on its recommended option, and is recorded in the [decision log](decisions.md). The options that were weighed are kept so the reasons stay visible. A settled question is reopened only by a new entry in the decision log.

## Syntax

| # | Question | Options weighed | Decision |
|---|---|---|---|
| Q1 | One-line `if` | (a) `if c then a else b`; (b) bare `if c a else b`; (c) braces always | **(a).** The bare form is ambiguous: `if a -b`, `if f (x)` and `if xs [0]` each parse two ways |
| Q2 | Comprehensions | (a) pipelines only; (b) also `[x * 2 for x in xs if x > 0]` | **(a).** Two ways to do one thing breaks the first design rule. The migrator turns comprehensions into pipelines |
| Q3 | Shorthand for a fallible return type | (a) `Result<T>` only; (b) also `T ! E` | **(a)**, until real code shows the need |
| Q13 | Function overloading | (a) none: one name, one function; (b) by number of parameters; (c) by parameter types | **(a).** Defaults, named arguments and generics cover the uses. It keeps inference fast and errors short. Cost: the migrator must rename overloaded functions |
| Q15 | Matrix product and power operators | (a) `@` and `**`; (b) methods only | **(a).** They are what numeric programmers already write, and they make wrapped numeric libraries read naturally |
| Q16 | Map literal | (a) `["a": 1]`, empty `[:]`; (b) `{"a": 1}` | **(a).** Braces already mean blocks and lambdas |
| Q17 | Computed properties | (a) `get area = w * h` and `set area(v) { }`; (b) parameterless methods only | **(a).** A field can become a property later without changing callers |
| Q20 | Waiting on several channels | (a) a `select { }` block; (b) a library function taking lambdas | **(a)**, as contextual syntax. It reads far better, and it is the one concurrency form that a library expresses poorly |

## Types and members

| # | Question | Options weighed | Decision |
|---|---|---|---|
| Q6 | Integer overflow | (a) fail in every build; (b) fail in dev, wrap in release; (c) always wrap | **(a).** Same behaviour in both modes; wrapping is available as explicit methods |
| Q7 | Default visibility | (a) visible in the package, `pub` to export; (b) private to the type or file, `internal` for the package, `pub` to export; (c) public by default | **(b)**, revised on 2026-12-06 (first settled as (a)). Exposure is always a written decision and unmarked declarations have all their users in one place; (a) exposes helpers to the whole package by accident; (c) makes library APIs accidental |
| Q11 | Inheritance between concrete classes | (a) `open class` with single inheritance, closed by default; (b) none: traits and delegation only | **(a).** Object-oriented code extends concrete classes everywhere, and migrated code must stay ordinary Dovy |
| Q12 | A trait used as a type | (a) the bare name means dynamic dispatch; (b) a marker such as `any Shape` | **(b)**, revised on 2026-12-06 from (a). The boxed form costs an allocation per value and an indirect call per method, and the bare name hid that cost at the declaration. Two mainstream languages that began with (a) later added a marker and migrated their users. `some Shape` gives the static form the same brevity |
| Q18 | Lambdas capturing `var` | (a) allowed, shared with the scope; rejected in `async`; (b) capture by copy only | **(a).** `var sum = 0` followed by a `forEach` that adds to it is too common to forbid |
| Q19 | Annotations that act | (a) an `apply` function limited to checking, registering, wrapping and adding trait implementations; (b) full syntax macros | **(a).** What a declaration does stays readable from the declaration |
| Q21 | Traits with state | (a) allowed, with one line of state per type; (b) traits stateless, plus a separate abstract class | **(a).** It is what merging interfaces and abstract classes means, and it lets values share state declarations too |

## Memory and concurrency

| # | Question | Options weighed | Decision |
|---|---|---|---|
| Q4 | Data-race model | (a) `shared class` with a per-object lock; (b) `Send`/`Sync` with ownership; (c) actors | **(a).** It is the familiar monitor model and needs no annotations in ordinary code. Deadlock remains possible, and the runtime detects it |
| Q5 | Cycles among `shared` objects | (a) require them to be acyclic or use `weak`, checked by the compiler; (b) a concurrent cycle collector | **(a)** for native code. **(b)** only in the compatibility runtime used by migrated code. This is the largest technical risk in the memory model |
| Q8 | Fiber stacks | (a) reserved virtual stacks; (b) small stacks copied on growth | **(a)** for the first release. It is simple and works with both backends. It costs at least one page per fiber |
| Q14 | Moving a non-shared object to another fiber | (a) not possible: copy a value or use a `shared class`; (b) a `Unique<T>` handle, checked to be the only reference | **(a)** first, **(b)** when real programs need to hand large mutable structures between fibers |

## Scope and implementation

| # | Question | Options weighed | Decision |
|---|---|---|---|
| Q9 | Order of PHP migration and C++ bindings | (a) after the first migration demo; (b) in 1.0 | **(a).** Both are required features; this only orders them |
| Q10 | Generics in dev builds | (a) one shared body with runtime type information; (b) specialize, with a cache | **(b).** (a) builds faster but doubles the work in code generation |
| Q22 | Fibers on WebAssembly | (a) transform the functions that can park into state machines; (b) rely on the engine's stack switching; (c) both, choosing per engine | **(c).** (a) works everywhere today at some cost in code size; (b) is cheaper where it exists |
| Q23 | Licence | (a) permissive; (b) copyleft; (c) source-available | **(a), MIT or Apache-2.0 at the user's choice** for the code; the specification and documentation later moved to CC BY-NC-SA 4.0 with a commercial licence ([decision log](decisions.md)), with their standard notice requirements. It is what companies adopting a language expect, and it keeps attribution to Dovy |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.

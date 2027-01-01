# 24. Built-in conveniences

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

This chapter covers what developers usually add a framework for: validating input, reading and writing data formats, loading configuration, wiring components, declaring HTTP endpoints, talking to a database, caching, scheduling, retrying, observing and reacting to events. In Dovy these ship with the language.

Three rules apply to everything here:

- **Built with the language, not beside it.** Every annotation in this chapter is an ordinary annotation from [chapter 13](13-annotations-and-comptime.md), written in Dovy and resolved by the compiler. Nothing uses runtime reflection, proxies or class-path scanning, so the cost at run time is the cost of the code you would have written by hand.
- **Errors at build time.** A missing dependency, a route that cannot be reached, a query against a column that does not exist, or a field that cannot be decoded is a compile error, not a startup failure.
- **No import needed.** The annotations in this chapter are in the prelude. Using one brings in its module.

The language server shows the code each annotation generates ([chapter 18](18-tooling.md#185-editor-support)).

## 24.1 Validation

```kotlin dovy
@Derive(Json)
value SignUp(
    @Length(3..30) @Pattern(r"[a-z0-9_]+") username: String,
    @Email email: String,
    @Range(13..130) age: Int,
    @Length(min = 12) @Hidden password: String,
    @Length(max = 5) tags: List<String> = [],
) {
    init {
        check(not password.contains(username), "must not contain the username", field = "password")
    }
}
```

| Constraint | On | Meaning |
|---|---|---|
| `@Range(a..b)`, `@Range(min = a)`, `@Range(max = b)` | Numbers, `Decimal`, `Duration` | Inclusive bounds |
| `@Length(a..b)`, `@Length(min = a)`, `@Length(max = b)` | Strings, collections | Number of characters or elements |
| `@NotBlank` | Strings | Not empty and not only whitespace |
| `@Pattern(r"...")` | Strings | The whole string matches; the pattern is checked at compile time |
| `@Email`, `@Url` | Strings | A syntactically valid address |
| `@Past`, `@Future` | Dates and times | Relative to the clock in context |
| `@PastOrPresent`, `@FutureOrPresent` | Dates and times | Like `@Past` and `@Future`, now included |
| `@Positive`, `@NonNegative`, `@Negative` | Numbers, `Decimal`, `Duration` | Above zero, zero or above, below zero |
| `@Digits(integer = i, fraction = f)` | Integers, `Decimal` | At most `i` digits before the point and `f` after it |
| `@NotEmpty` | Strings, collections, maps | At least one character, element or entry |
| `@Distinct` | Lists | No two elements equal |
| `@OneOf("eur", "usd")` | Strings, numbers | One of the constants listed; for a closed set, an enum is better |
| `@Uuid`, `@IpAddress`, `@Hostname` | Strings | A syntactically valid identifier or address |

- Every constraint also takes `message =` and `groups =` (below).
- A constraint on a field of type `T?` applies only when the value is not null. A nullable field is how a value is made optional.
- `check(cond, "message", field = "name")` in an `init` block states a rule that involves several fields.
- **Two ways to build, one set of rules.** A direct constructor call treats a broken constraint as a bug: it fails like `require`. `SignUp.checked(...)`, generated for every type with constraints, takes the same arguments and returns `Result<SignUp, ValidationErrors>` with every violation, not only the first.
- **Decoders validate.** `json.decode<SignUp>(text)`, an HTTP body, a configuration file and command-line arguments all check as `checked` does. The caller gets one `Err` that lists each violation with its path, such as `tags[3]: length must be at most 5`.
- **Constraints hold for the value's whole life.** The constructor checks its own fields once `init` and the field guards have run, on the values it stores, and reports every broken one. Assigning a constrained field runs its constraints, like a field guard ([4.4](04-type-members.md#44-properties)), and fails like `require`, before the field changes, so the old value stays. `x.f op= v` computes the result first. Constraints on private and inherited fields are checked alike.
- **What changes a constrained field in place works on a copy.** A `mut fun` called on the field (`x.tags.add(t)`, `x.tags[0] = t`) and an `inout` argument (`f(&x.tags)`) are copy-in, copy-out: the call changes its own copy, and when it returns normally the copy is checked and only then stored. If the check fails, or the callee fails or is cancelled, the field keeps the value it had. A value of a constrained type passed `inout` needs no copy: each write to its fields inside the callee is checked, so it is valid at every moment.
- **Rules over several fields.** A field that an `init` rule may read cannot be assigned on its own anywhere, nor changed in place: a compile error names the rule's type. The fields a rule may read are those named in the `init` block that calls `check`, and all of them when the block uses `self`. Such fields change through `copy(...)`, which runs every constraint and rule once on the new value. So `signUp.age = 200` fails, `signUp.password = "x"` does not compile, and `signUp.copy(username = u, password = p)` checks both together.
- **Time-relative constraints are checked when the value is made or written, not kept.** `@Past` and `@Future` compare with the clock in context at that moment; a booking that was in the future when it was validated stays valid as a value after its date passes. To re-check, call `validation.validate(x)`, which returns `Result<Unit, ValidationErrors>`.
- **While a decoder reads, nothing fails.** A decoder, `T.checked` and a form make their values where a broken constraint or rule is noted instead of failing, and report everything at the end. A decoder of your own does the same with `validation.decode<T, E>({ found -> error }) { ... }`, whose first block makes your error of the violations when there are any. A broken condition of a field's type ([32.2](32-facts.md#322-types-with-a-condition)) is noted like any violation, but no value is built. `validation.decoded<T, E> { ... }` gives the value together with its violations, so it is for types with no such field: a broken condition fails there, as in a constructor. `validation.attempted { Server(host, port) }`, which a form uses, gives the value, or null when a condition is broken, and everything broken in the order of the fields.
- **Constants are checked by the compiler.** A literal, a constant or a list of them given to a constrained field, by a constructor, a default or an assignment, is checked while compiling, and an assignment it proves right has no check left at run time. When every argument of a constructor is constant, its `init` rules are run too. `T.checked` is exempt, and what the compiler cannot run, such as `@Past`, is left to the program.
- **Generic types.** A constrained field whose type names a type parameter (`items: List<T>`) is checked by `validation.validate` and the decoders, where the type is known, and not by the constructor or an assignment.
- A rule that a whole program relies on deserves a type: `value Email(@Email raw: String)` is validated once, and every function that takes an `Email` can trust it.


### Inside lists, maps and nested values

```kotlin dovy
value Order(
    @NotEmpty @Length(max = 100) lines: List<OrderLine>,
    @Length(max = 10) notify: List<@Email String>,
    prices: Map<@Length(3..3) String, @Positive Decimal>,
)

value OrderLine(@NotBlank sku: String, @Range(1..999) quantity: Int)
```

- A constraint written on a type argument applies to each element, key or value: `List<@Email String>`, `Set<@Uuid String>`, `Map<@NotBlank String, @Range(1..10) Int>`. On `List<@Email String?>` it applies to the elements that are not null. Only constraints may be written on a type argument ([13.3](13-annotations-and-comptime.md#133-declaring-an-annotation), target `TypeArgument`).
- Such a constraint is written in the type of a field, on what a `List`, a `Set` or a `Map` holds, at any depth (`List<@NotEmpty List<@NotBlank String>>`). Anywhere else, such as a local, a type alias or an argument of another generic type, it is a compile error, since nothing would check it.
- It makes the field a constrained field: the constructor and an assignment check every element, and what changes the field in place works on a copy (above). Checking the elements allocates nothing when they are right.
- **Nested values are always checked.** A field whose type has constraints is validated with the value that holds it, at any depth: in lists, maps, nullable fields and enum variants. There is no `@Valid` to forget, as there is in Jakarta Validation. Since a constrained value stays valid for its whole life (above), an `Order` cannot hold an invalid `OrderLine`.
- Each violation names its place: `lines[2].quantity`, `notify[0]`, `prices["eur"]` for a value and `prices.keys["eu"]` for a key.

### Your own constraints

**Composed from others**, as Jakarta's composed constraints:

```kotlin dovy
annotation Username = [Length(3..30), Pattern(r"[a-z0-9_]+")]

@ReportAs("must be 3 to 30 lowercase letters, digits or _")
annotation Handle = [Length(3..30), Pattern(r"[a-z0-9_]+")]

value Account(@Username name: String, @Handle handle: String)
```

- `@Username` is the same as writing each constraint it lists (13.6, *composed annotations*), and each reports its own violation. With `@ReportAs`, a composed constraint reports one violation with its own message.
- Its parameters are passed on by name, as Jakarta's `@OverridesAttribute`: `annotation Code(size: Int) = [Length(max = size)]`. A composed constraint may list another; the outermost `@ReportAs` gives the message. What it brings is checked besides what is written beside it, so `@Length(min = 5) @Username` checks both lengths. It lists constraints only, on fields and type arguments.

**With a rule of its own.** A constraint is an annotation that implements `Constraint<T>` from the `validation` package:

```kotlin dovy
annotation MultipleOf(n: Int) on Field, TypeArgument : Constraint<Int> {
    comptime fun apply(target: Decl) {
        if n <= 0 { target.error("@MultipleOf needs a positive number") }
    }
    fun isValid(value: Int): Bool = value % n == 0
    fun message(): String = "must be a multiple of $n"
}

value Pack(@MultipleOf(6) bottles: Int, sizes: List<@MultipleOf(250) Int>)
```

- The compiler calls `isValid` wherever it checks the built-in constraints: in the constructor, on assignment, in `checked`, in decoders, for constants at compile time, and when a function is called (below). `message` has a default, `"is not valid"`.
- `T` decides where the constraint may be written: `@MultipleOf` on a `String` field is a compile error at the annotation. A constraint that accepts several types implements `Constraint` once for each (`Constraint<String>`, `Constraint<Bytes>`), as Jakarta registers one validator per type.
- **`isValid` is pure.** The compiler refuses I/O, the clock, tasks, C code and shared state in it, itself or through the functions it calls (a call through a trait or a function value is not followed), because it runs every time the value is made or changed. A rule that needs a database or another service is a `Check` (below).
- `apply` (13.9) can check the annotation's own arguments at compile time, so `@MultipleOf(0)` never builds.
- The body holds `isValid`, `message`, `field` and `apply` only. Inside them the annotation's parameters are read by name, so the value's parameter has another name.

**On a whole type.** A constraint written `on Type` receives the whole value, and reports against one of its fields:

```kotlin dovy
trait HasPeriod {
    fun start(): Date
    fun end(): Date
}

annotation ValidPeriod on Type : Constraint<some HasPeriod> {
    fun isValid(value: some HasPeriod): Bool = value.start() <= value.end()
    fun message(): String = "must not be before the start"
    fun field(): String = "to"
}

@ValidPeriod
value Booking(from: Date, to: Date) : HasPeriod {
    fun start(): Date = from
    fun end(): Date = to
}
```

- A rule for one type stays an `init` block with `check` (above). A constraint on a type is for a rule shared by several types: it names a trait, so it can only be written on a type that implements that trait, and it reads fields through the trait, not through names in strings.
- `some HasPeriod` is static, as everywhere: `isValid` is compiled for each type, and no value is boxed. The constraint is checked by the constructor as a `check` of `init` is, so no field of the type is assigned alone, and a class that extends it is checked too.

### Groups

One type sometimes serves several actions, such as a form used both to create and to update. Groups choose which constraints apply to an action:

```kotlin dovy
const OnCreate: Group = Group("create")
const OnUpdate: Group = Group("update")

value UserForm(
    @Range(min = 1, groups = [OnUpdate]) pub id: Int?,
    @NotBlank pub name: String,
    @Length(min = 12, groups = [OnCreate]) pub password: String?,
)

let found = validation.validate(form, [OnCreate])           // what always applies, and OnCreate
let made = validation.checked([OnUpdate]) { UserForm(id, name, null) }
```

- A group is a constant of the prelude's `Group`, so a misspelled group is a compile error. (Decided 25 December: Dovy has no `object` declaration, and a constant needs none.) A constraint without `groups` always applies. `validate(x, [G])` checks those and `G`'s; `validate(x, only = [G])` checks only `G`'s.
- Every built-in constraint takes `groups` but `@OneOf`. One of the program's own takes them when it declares the parameter, `annotation Even(groups: List<Group> = []) ...`, and a composed one passes them on, `= [Length(min = 12, groups = groups)]`.
- **Group constraints are not kept by the value.** The constructor and assignment check only what always applies, since a value does not know which action it is for. The others are checked where an action names them: `validate`, `violations`, `validation.checked([G]) { T(...) }`, `json.decode<T>(text, groups = [G])`, `@Validated(G)` on the `@Body` of a route, and `@Validated(G)` on a field, whose nested value is checked for `G` whenever the outer one is validated, as `@ConvertGroup` does. The OpenAPI document describes what always applies.
- **Sequences.** `validate(x, sequence = [Basic, Costly])` checks what always applies, then the groups in order, and stops after the first with violations, as Jakarta's `@GroupSequence` does, so a costly constraint never runs on a value already refused.
- When two actions differ by more than a field or two, two types (`CreateUser`, `UpdateUser`) are clearer than groups.

### Function parameters and results

Constraints can be written on the parameters and the result of any function, as Spring's method validation does for beans:

```kotlin dovy
pub fun transfer(
    @Length(max = 34) to: String,
    @Positive amount: Decimal,
    @Length(max = 140) note: String = "",
): @NotEmpty List<Receipt> { ... }
```

- **Parameters are checked when the function is called**, before its body runs, with every violation at once. A broken one fails like `require`, naming the function and the parameter (`transfer: amount: must be greater than 0`): the caller broke a precondition.
- If the function returns `Result<T, E>` and `E` is `ValidationErrors` or can be made from it (`From<ValidationErrors>`), the violations become an `Err` instead of a failure. A result that breaks its own constraint always fails: the function is wrong, not its caller.
- **The result is checked when the function returns**, in every build. The optimizer removes a check it can prove always holds, and a check on a parameter whose type already carries the constraint (an `Email`) costs nothing. A constant argument is checked at compile time.
- **No proxies.** The check is part of the function, so a method that calls another method of its own object is checked too. In Spring a call from the same bean bypasses method validation.
- **Traits.** Constraints on a trait method's parameters apply to every implementation. An implementation cannot add constraints to its parameters, since a caller through the trait could not know them, but it can add constraints to its result. Jakarta Validation has the same rule.
- **Where they are refused** (decided 25 December): on a parameter or a result whose type names a type parameter, since what it holds is not known where it is written; and on a C function, which could not check them. `@Validated(G)` on a parameter is for the `@Body` of a route.
- **Routes.** A controller checks the constraints of a route's parameters before it calls the route, and answers a broken one with the 400 of [Messages, translations and errors](#messages-translations-and-errors), after the rules of `@Allow`. A parameter whose type has a condition (`@Query port: Port`, [32.2](32-facts.md#322-types-with-a-condition)) is tested there too, with the same answer.
- **A route's `requires`** ([32.6](32-facts.md)) is tested after them: `fun list(@Query low: Int, @Query high: Int): String requires low <= high`. A request that breaks one is answered with the same 400, code `requires`, and the route is not called. The first one broken is told, since a clause may rest on those before it. A broken `ensures` is the program's mistake: a 500.

### Rules that need the outside world

Some rules depend on more than the value: a user name must not be taken, a product must exist. They are checks, not constraints:

```kotlin dovy
@Component
shared class UsernameFree(users: UserRepository) : Check<SignUp> {
    fun check(value: SignUp, errors: inout ValidationErrors) {
        if users.existsByUsername(value.username) { errors.add("username", "is already taken", code = "username.taken") }
    }
}
```

- A `Check<T>` may read a database, call a service or read the clock. It **never runs in the constructor, on assignment or in a decoder**, so making a value never does I/O.
- Checks run where they are asked for: an HTTP controller runs every `Check<T>` component of the parameter's type (found by injection, 24.4) after the constraints passed, and adds their violations to the same 400 response. Elsewhere, `validation.validate(x, checks = [usernameFree])` runs them.
- Checks run only on a value whose constraints passed, so a check never sees a blank user name. In a controller, several checks of one body run at once, each on its own fiber, under the request's deadline, and their violations are listed by `@Order`. `validate` runs its list one after the other, since those need not be safe to share, and stops at the first that finds something with `failFast`.
- **How a controller gets them** (decided 25 December). `wire` gives a controller the checks of the types its routes take as `@Body`, of any scope, built with what they need; a check that cannot be shared between fibers is a compile error there. Only the body's own type counts, not the values nested in it. A controller made by hand, `Accounts(users)`, runs none, which is what a test of its routes alone wants.

### Messages, translations and errors

- **`ValidationErrors`** is a list of `Violation`s, each with its `path`, a `code` (`length.min`, `email`, `username.taken`), the `message`, the constraint's `args` and the `rejected` value as text. `rejected` is left out for `@Hidden` fields, so a password never reaches a log, and no response holds it. The `path` in a `@Hidden` map tells the place of the entry, `tokens[0]`, and not its key.
- **Messages.** Each built-in constraint has an English message. `message = "between {min} and {max} characters"` replaces it; the braces name the constraint's arguments and are filled when the message is reported, in the reader's language. `messageKey = "signup.username"` takes it from the program's catalogue instead.
- **Translations.** A message is looked up by its code in the `i18n` catalogue for the locale in context (chapter 17). The `validation` package ships catalogues for the common languages, and a program's own catalogue overrides them. The catalogue is the program's own: `i18n.addMessages(locale, texts)`. The locale in context is set by `i18n.withLocale(locale) { ... }`, and is English otherwise.
- **HTTP.** A request that fails validation gets a 400 response in the Problem Details format (RFC 9457), with an `errors` list of path, code and message, translated for the request's `Accept-Language`.
- **Forms.** `errors.byField()` and `errors.of("email")` give what a form shows under each field; the UI's forms (chapter 30) use them.
- `validate(x, failFast = true)` stops at the first violation, for a hot path that only needs a yes or no.

### The rules outside the program

- `validation.rules<T>()` lists what a type's constraints ask, one `Rule` each: the path (`email`, `tags[]`, `scores.keys[]`, `address.zip`), the code, the message, the arguments and the groups, those of a `Violation`. Types that hold themselves are entered once. It is written by the compiler from the type, with nothing registered at run time. The rules `check` of an `init` are code, and are not in it.
- `json.schemaOf<T>()` is the JSON Schema (draft 2020-12) of the JSON of a `T`, and the OpenAPI document of each `@Controller` (24.5) is made of the same schemas: `minLength`, `maxLength`, `pattern`, `minimum`, `format: email`, and `x-dovy-constraint`, a list of codes, messages and arguments, for what JSON Schema has no keyword for: a constraint of your own, `@Digits`, `@Past` and its like, and bounds on what JSON does not write as a number. A `@Pattern` is anchored (`^[a-z]+$`), since `pattern` searches and `@Pattern` matches the whole text. A constraint of a group is left out, since it does not always apply.
- The same rules run in the browser: a type shared by a server and a WebAssembly front end (23.5) checks the same constraints on both sides, so the form and the server never disagree.

### In the language, and in a package

- The constraint annotations, `Constraint<T>`, `Check<T>`, groups and `ValidationErrors` are in the prelude and the `validation` package of the standard library. Decoders, configuration, HTTP and forms all rely on them, and a type's constraints must mean the same in every package.
- Rules tied to countries, or to data that changes, are in the registry package **`validators`**, written with `Constraint<T>` like any constraint of your own and updated on their own schedule: `@Phone(region = "FR")`, `@Iban`, `@Bic`, `@PostalCode("DE")`, `@VatId`, `@CardNumber`, `@Isbn`, `@Ean` and `@NationalId("ES")`. `dovy add validators` brings them in. They check the form, the length and the check digits, with no network: a phone number has a country code that exists and, for the countries the package knows, as many digits as that country's numbers have, not the finer ranges of libphonenumber. A country the package does not know is a compile error where the annotation is written. That an account or a number is in use is for a `Check<T>` to ask.

### Coming from Spring and Jakarta Validation

| Jakarta Validation, Hibernate Validator, Spring | Dovy |
|---|---|
| `@NotNull` | A non-nullable type |
| `@Size(min, max)` | `@Length` |
| `@Min`, `@Max`, `@DecimalMin`, `@DecimalMax` | `@Range`, also for `Decimal` and `Duration` |
| `@Positive`, `@PositiveOrZero`, `@Negative` | `@Positive`, `@NonNegative`, `@Negative` |
| `@NotEmpty`, `@NotBlank`, `@Pattern`, `@Email`, `@Digits` | The same names; the pattern is checked at compile time |
| `@Past`, `@PastOrPresent`, `@Future`, `@FutureOrPresent` | The same names |
| Hibernate's `@URL`, `@UUID`, `@Length`, `@Range` | `@Url`, `@Uuid`, `@Length`, `@Range` |
| Hibernate's `@CreditCardNumber`, `@ISBN`, `@EAN` | `@CardNumber`, `@Isbn` and the others in `validators` |
| `@AssertTrue` on a getter | `check(...)` in `init` |
| `@Valid` to cascade | Always on; nothing to write |
| Container elements, `List<@Email String>` | The same |
| `@Constraint` with a `ConstraintValidator` | An annotation implementing `Constraint<T>` |
| Composed constraints, `@ReportAsSingleViolation` | `annotation X = [...]`, `@ReportAs` |
| Class-level constraints | A constraint `on Type` over a trait, or `init` |
| Groups, `@GroupSequence`, `@ConvertGroup` | `const OnCreate = Group("create")`, `sequence = [...]`; `@Validated(G)` on a nested field |
| `@Validated` on a bean, method validation | Constraints on any function's parameters and result, with no proxy, calls from the same object included |
| A `ConstraintValidator` with injected beans | A `Check<T>` component |
| `ValidationMessages.properties`, `MessageInterpolator` | Message codes in the `i18n` catalogue, `{arg}` placeholders |
| `BindingResult`, `MethodArgumentNotValidException` | `ValidationErrors`; a 400 Problem Details response |
| `Validator.validate(obj, groups)` | `validation.validate(x, groups)` |

What Dovy adds: constant arguments are checked at compile time; a value is valid for its whole life, not only when a validator is called; and nothing is looked up by reflection at run time.

- **Errors as they are built** (decided 25 December). The codes are `range.min`, `range.max`, `length.min`, `length.max`, `digits`, `digits.fraction`, and the constraint's name with a small first letter for every other, the program's own included; `check(..., code = "stay.order")` gives one to a rule of `init`. Every built-in constraint takes `message` and `messageKey` but `@OneOf`, whose arguments are its values. A `{name}` in a `message` that is not an argument of the constraint, or not given to it, is a compile error. A message is looked up in the program's catalogue under its key for the full tag, then for the language, then among the package's own (French, German, Spanish, Italian, Portuguese, Dutch), then in English. `Violation.message` stays in English or in the words of `message = `; `messageIn(locale)` and `show()` translate. A constructor that fails says so in English whatever the locale. `rejected` is the text of a string, number, truth value, date or duration, and null for anything made of parts. Problem Details answer the parameters and the body that break a constraint and a route's `Err(ValidationErrors)`; what cannot be read at all stays a plain 400.
- **The bounds have the type of the field** (decided 25 December): `Int` for integers up to 64 signed bits, `u64` for a `u64`, `f64` for every float, `Duration` for a `Duration`. A bound of a `Decimal` or a `BigInt` is written as a number literal, and its shortest decimal text is what the check compares with, so `@Range(0.01..99.99)` on a `Decimal` means exactly those numbers. The constants of `@OneOf` have the type of the field too. `NaN` breaks every bound and every sign.
- **What the compiler refuses in a constraint**, at the annotation: a field of a type the constraint does not take, a `@Pattern` that is not a regular expression, `@Range` or `@Length` with no bound or with its `min` above its `max`, a negative `max` of `@Length`, a negative number of `@Digits`, and an empty `@OneOf`.
- `@Hostname` is RFC 1123 in ASCII, without a final dot; `@IpAddress` is IPv4 without leading zeros or IPv6 without a zone; `@Uuid` is the 36-character form in either case. A `Date` or a `DateTime` is compared with now in the system's time zone.
- Status: every constraint of the table is declared in the prelude and checked in both compilers (`run/validation_constraints.dovy`, `errors/validation_fields.dovy`, `errors/validation_arguments.dovy`), and the `validation` package checks them: `validation.validate(x)` returns `Result<Unit, ValidationErrors>` with every violation and its path, looking inside nested values, classes, nullable values and lists, and `validation.violations(x)` lists them. The decoders of `json`, `toml`, `yaml`, `csv` and `xml` validate what they read, and the OpenAPI document of a controller describes them. A value that meets its constraints is checked without allocating, but for `@Pattern`, a `Decimal` or `BigInt`, `@Distinct` on more than 16 elements, and a `Date` or `DateTime` compared with now, which looks up the time zone (measured with `perf.costOf`). Constraints are enforced where values are made in both compilers (`run/validation_enforced.dovy`, `errors/validation_constants.dovy`, `errors/validation_rules.dovy`): by the constructor, `copy`, assignment, calls that change a field in place, `T.checked(...)` and `check(..., field = )` in `init`, with constants checked at compile time. Constraints on type arguments are checked the same way in both compilers (`run/validation_elements.dovy`, `errors/validation_elements.dovy`, `errors/validation_element_constants.dovy`) and described in the OpenAPI document. A file that writes a constraint brings in the `validation` package with no import. Constraints of the program's own are implemented in both compilers: `Constraint<T>`, composed constraints with `@ReportAs`, and constraints on types over a trait (`run/validation_own.dovy`, `run/validation_own_types.dovy`, `run/validation_composed.dovy`, `errors/validation_own.dovy`, `errors/validation_own_values.dovy`). Errors have their codes, arguments, refused values, `{arg}` messages, translations and Problem Details responses in both compilers (`run/validation_messages.dovy`, `run/controllers.dovy`, `errors/validation_messages.dovy`), and groups, sequences and `@Validated` are checked in both (`run/validation_groups.dovy`, `errors/validation_groups.dovy`). Constraints on the parameters and the result of a function are checked in both, constants at compile time and with no allocation for a call that keeps them (`run/validation_functions.dovy`, `errors/validation_functions.dovy`, `errors/validation_function_constants.dovy`), and `Check<T>` components run in controllers and in `validate` (`run/validation_checks.dovy`, `errors/validation_checks.dovy`). The condition of a field's type is validated by `T.checked` and by every decoder in both (`run/type_condition_decoders.dovy`): JSON, TOML, YAML and configuration report every violation of the document with its full path, and CSV, XML, SQL, the command line and the binary formats those of the first value that could not be built. `validation.rules<T>()` and `json.schemaOf<T>()` give them to other tools in both (`run/validation_rules.dovy`). The `validators` package is in `src/packages/validators`, and passes its tests. A composed constraint is written on a whole type too, when all it lists are declared `on Type` (`run/validation_whole.dovy`): each reports against its own `field`, and with `@ReportAs` the one message is about the value.

## 24.2 Serialization

`@Derive(Json)`, `Toml`, `Yaml`, `Csv`, `Xml`, `Binary`, `Avro`, `Proto`, `Row` ([24.6](#246-databases)), `Args` ([chapter 17](17-standard-library.md)) and `Config` ([24.3](#243-configuration)) all read the same field annotations, so a type is described once for every format.

```kotlin dovy
@Derive(Json)
@Naming(Snake)
value Order(
    id: OrderId,
    @Name("customer") customerId: Int,
    placedAt: Instant,
    lines: List<Line>,
    @Skip cachedTotal: Money? = null,
    @Flatten audit: Audit,
)

@Derive(Json)
@Tagged("type")
enum Payment {
    Card(last4: String)
    Transfer(iban: String)
    Cash
}

let text = json.encode(order)                       // {"id":7,"customer":42,"placed_at":"2026-12-06T09:00:00Z",...}
let order = json.decode<Order>(text)?               // Result<Order, DecodeError>
let pretty = json.encode(order, pretty = true)
```

| Annotation | Effect |
|---|---|
| `@Name("x")` | The field's name in the format |
| `@Naming(Snake)` on a type | Names every field: `Snake`, `Kebab`, `Camel`, `Pascal`, `ScreamingSnake` |
| `@Skip` | Neither written nor read; the field must have a default |
| `@Flatten` | The fields of a nested value appear at this level |
| `@Tagged("type")` on an enum | A variant is written as an object with a `type` member. Without it, a variant with fields is written as `{"Card": {...}}` |
| `@Strict` on a type | Unknown fields are an error. By default they are ignored |
| `@AsObject` on a value of one field | Written as an object of that field, not as the field itself |

- A missing field takes its default from the header, and a missing `T?` field is null. Anything else missing is a `DecodeError` naming the path.
- An enum without fields is written as its variant name. A one-field `value` is written as its field, so `OrderId(7)` is `7`. A tuple is written as an array of its items: `(7, "seven")` is `[7,"seven"]`.
- Defaults that need no annotation: `Instant` and dates as ISO 8601, `Duration` as ISO 8601 (`"PT1H30M"`), `Decimal`, `BigInt` and `Uuid` as a string so no precision is lost, bytes as Base64, `Map<String, V>` as an object.
- `json.parse(text)` returns a `JsonValue` tree for data with no fixed shape. It can be used as `dyn`.
- Encoders and decoders are generated per type and stream: a large array is read element by element, never through an intermediate tree.
- Status: the `json` package is implemented: `json.encode` (with `pretty`), `json.decode<T>`, `json.parse`, `json.fromJson`, `json.toJson` and `JsonValue`, for numbers, `Bool`, `String`, `Char`, nullable types, `List`, `Set`, `Map`, tuples, values and classes, one-field values, and enums, a variant with fields as `{"Card": {...}}`, with `@Name`, `@Skip`, `@Naming` and `@Strict`. Not yet: `@Flatten`, `@Tagged` and bytes, validation while decoding (24.1), and streaming: a document is parsed into a `JsonValue` first. The `toml`, `yaml`, `csv` and `xml` packages are implemented too, each with `parse`, `decode<T>` and `encode`: TOML and YAML read into a `JsonValue` and decode through the same reflective reader, so a type reads alike in all three; CSV reads and writes a `List<T>` with a header row (`separator` chooses the separator); XML reads into `XmlElement`s, writes a field as an element of its name and reads it from an element or an attribute. Not yet in YAML: anchors, aliases, tags and several documents; in TOML, dates and times are read as strings.

### Compact formats

JSON is for readers outside the program. Between programs, and on disk, a binary format is several times smaller and faster to read. A type needs nothing more for one than for JSON: name the format in `@Derive`, and choose it again where the value is written.

```kotlin dovy
@Derive(Json, Binary, Avro, Proto)
value Order(id: String, lines: List<Line>, paid: Bool)

let text  = json.encode(order)                      // String, 89 bytes for an order of two lines
let small = binary.encode(order)                    // Bytes, 17 bytes
let back  = binary.decode<Order>(small)?            // Result<Order, BinaryError>
let rec   = avro.encode(order)                      // Bytes, 18 bytes
let msg   = proto.encode(order)                     // Bytes

let data  = encoding.encode(order, Format.Avro)?    // the format chosen while running
let again = encoding.decode<Order>(data, Format.Avro)?
```

| Format | `@Derive` | Package | Gives | Made for |
|---|---|---|---|---|
| JSON | `Json` | `json` | `String` | browsers, partners, anything a person reads |
| Dovy binary | `Binary` | `encoding.binary` | `Bytes` | two Dovy programs, caches, files; the smallest, and the format of [29.3](29-distributed-execution.md#293-what-may-cross-machines) |
| Avro | `Avro` | `avro` | `Bytes` | Kafka and data pipelines; `avro.schemaOf<T>()` is the schema, and a schema registry is supported |
| Protocol Buffers | `Proto` | `proto` | `Bytes` | services in other languages and gRPC ([24.5](#grpc)); `proto.schemaOf<T>()` writes the `.proto` text |
| TOML, YAML, CSV, XML | `Toml`, `Yaml`, `Csv`, `Xml` | `toml`, `yaml`, `csv`, `xml` | `String` | configuration, tables, older systems |

- **One shape.** Every package has `encode(x)` and `decode<T>(data)`, and `decode` returns a `Result`: damaged or cut input is an error value, never a crash and never a wrong value. `encoding.encode(x, format)` and `encoding.decode<T>(data, format)` take the format as a value of the `Format` enum, for a format read from configuration or from a request. Both return a `Result`: only the formats a type names in `@Derive` are compiled, and JSON, so another one is an `Err`. `encoding.formats<T>()` lists them, and `encoding.mediaType(format)` and `encoding.formatOf(text)` go to and from a `Content-Type`.
- **The annotation is the check.** `@Derive(Binary)` on a type that cannot be written in that format (a class with identity, a handle of this machine) is an error at the type, naming the field. The check follows the fields into the types they hold, and leaves out a field that `@Skip` keeps from the format. The functions also accept a type without the annotation and check it at the call, so a type from another package can be written without changing it.
- **Generated, not reflected.** Encoders and decoders are written per type at compile time and stream. A number of fixed size (`f64`, `f32`) is written as its bytes, and so is a `value` of them only: a list of such values is checked once against the data left, and its items are then read one after another without a check for each.
- **The field annotations are shared.** `@Skip` and `@Flatten` mean the same in every format, Dovy binary included; the wire form between nodes of 29.3 is the one exception, where every field of a transferable value crosses. `@Name` and `@Naming` apply where names travel (JSON, TOML, YAML, CSV, XML, and Avro's schema).
- **Fields have numbers where the format needs them.** Protocol Buffers and the wire form of Dovy binary identify a field by number. `@Id(n)` from `encoding.binary` fixes it. The database key annotation of 24.6 is a separate declaration. A primary key does not assign a wire number. Without it, Protocol Buffers numbers the fields in the order they are declared, and the wire form derives the id from the name (29.8). `@Id` is that of `encoding.binary`. A type sent to programs deployed apart should carry it on every field: `dovy check` warns when a `@Derive(Proto)` type exported with `proto.schemaOf` has none. For Protocol Buffers it is on every field or on none, and a number given to two fields is an error at the second.
- **A schema that changes.** `binary.encode` is the compact form for one build that writes and reads back. `binary.encodeWire`, Avro (the writer's schema resolved against the reader's) and Protocol Buffers accept added and removed fields: a reader skips what it does not know and gives a missing field its default.
- **Over HTTP.** A controller answers in the format the request's `Accept` header asks for, among those the result type derives, and reads a `@Body` in the format of `Content-Type`: `application/json`, `application/xml`, `application/yaml`, `application/toml`, `text/csv` for a list of rows, `application/x-protobuf`, `avro/binary`, `application/x-dovy-binary`. JSON stays the default, also when `Accept` names nothing the type derives. The highest `q` wins, then the first written, and an answer that depends on `Accept` says so with `Vary`. A body in a format its type does not derive is refused with a 415. `@Produces(Format.Csv)` on a route fixes the format, and one the result does not derive is an error at the annotation. OpenAPI lists every format of a route.
- **Two ways into Protocol Buffers.** `@Derive(Proto)` starts from a Dovy type, when Dovy owns the schema. `import proto "file.proto"` (24.5) starts from the schema, when another team owns it. Both give the same bytes for the same message.
- **What a Dovy type is in Protocol Buffers.** A value or a class is a message, and an enum an enum; an enum with fields is a message of one `oneof`, where a variant of one field is that field. `Int` is `int64`, the smaller integers `int32` or `uint32`, `f64` a `double`, a `List`, `Set` or `Array` a `repeated` field, a `Map` a `map`. A value of one field is that field, unless it is `@AsObject`. An entry of a map always has its key and its value, zero or not, as every official implementation writes it. `Instant` and `Duration` are `google.protobuf.Timestamp` and `google.protobuf.Duration`; other types that are `@EncodedAs(String)` are strings. A nullable field is `optional`, and so is one with a default, which is always written: a missing field is null, its default, or the zero of its type, and a missing list is empty. A list of lists or of nullable values is a list of messages that hold each. Anything but a message, given to `proto.encode` itself, is the field 1 of one.

Status: `binary.encode`, `binary.decode<T>`, `binary.encodeWire` and `binary.decodeWire` (with `@Id` and `UnknownFields`), and `avro.encode`, `avro.decode<T>`, `avro.decodeAs<T>`, `avro.schemaOf<T>()` with the registry framing, are implemented for values, enums, nullable types and collections, with `@Derive(Binary)` and `@Derive(Avro)` checked at the type (`run/compact_formats.dovy`). Integers are held to their type, values nest at most 512 deep, and an `Array` is written with its items. `encoding.encode` and `encoding.decode` with a `Format`, and controllers by `Accept`, `Content-Type` and `@Produces`, are implemented for all of these formats (`run/format_chosen.dovy`). Protocol Buffers is implemented both ways: from a schema file (`import dovy.format.proto`), and from a Dovy type, with `proto.encode`, `proto.decode<T>`, `proto.schemaOf<T>()` and `@Derive(Proto)` checked at the type (`run/proto_types.dovy`). Protocol Buffers is held against Google's own library: 400 random messages exchanged both ways have the same bytes, cut ones are refused by both, and Dovy binary takes less room for the same values (`serialization_reference.rs`, where the Python package `protobuf` is installed). Avro is held against the examples and fingerprints of its specification (`run/avro.dovy`). Lists of fixed-size values are read and written in one pass (`run/binary_fixed.dovy`).

### Your own encoding

The generated encoding is the default. A type replaces it when its natural form is not its fields: an amount written as `"12.50 EUR"`, a date in a partner's layout, a colour as `#ff8800`.

```kotlin dovy
import dovy.encoding.codec.{Codec, CodecError, Reader, Writer}

value MoneyCodec() : Codec<Money> {
    fun encode(x: Money, out: Writer) = out.text("${x.amount} ${x.currency}")

    fun decode(input: Reader): Result<Money, CodecError> {
        let text = input.text()?
        let money = Money.parse(text) ?? return Err(input.error("expected an amount and a currency"))
        return Ok(money)
    }
}

@Codec(MoneyCodec)                                   // every format, wherever a Money is written
value Money(amount: Decimal, currency: String)

value Invoice(
    id: InvoiceId,
    total: Money,
    @Codec(IsoWeek, format = Format.Json) due: Date, // this field only, in JSON only
)
```

- `Codec<T>` has two functions, the serializer `encode(x, out)` and the deserializer `decode(input)`, which returns a `Result`. They are ordinary Dovy code, called directly by the generated encoder of the enclosing type: no registry, and no lookup while running. A codec is a value: `@Codec(MoneyCodec)` makes it without arguments, and `@Codec(UnitCodec("kg"))` with its settings. An error of `input.error("...")` becomes the format's own, with the path of the field.
- `Writer` and `Reader` are the same for every format. A writer has `text`, `int`, `float`, `bool`, `bytes`, `nothing` (a null), a list (`beginList`, `endList`) and a record (`beginRecord`, `field(name, id)` before each value, `endRecord`); a reader has `text`, `int`, `float`, `bool`, `bytes`, `isNull`, `items()` and `field(name)`. Each format maps these to its own form: bytes are Base64 where people read, and numbers are read from their text in XML and CSV. One codec so serves JSON, Dovy binary, Avro and Protocol Buffers. `out.format` and `input.format` give the `Format`, for a codec that must differ.
- `@Codec(C)` on a type applies wherever a value of the type is written. On a field it applies to that field only and wins over the type's, which is how a type from another package gets its own form. `format = ...` limits either to one format; the others keep the generated encoding. A codec is written for the values: a null of a nullable field is written as the format writes one.
- A codec says what it writes with `override fun shape(): Shape`: `Shape.Text`, the default, `Int`, `Float`, `Bool`, `Bytes`, `List(of)`, `Optional(of)` or `Record(name, fields)`, each field a `ShapeField(name, shape, id)`. Dovy binary, Avro, Protocol Buffers and XML read by it, since their data does not say what a value is, and Avro's schema, the `.proto` text, JSON Schema and OpenAPI (24.5) are written from it. A codec that writes something else stops the program with the two shapes.
- The constraints of 24.1 are still checked after `decode`, so a codec cannot let in a value that the type refuses.
- For the common case, a type written as another type, no codec is needed: `@EncodedAs(String)` on a type with `show()` and a public static `parse` writes it as that text. On a field it does so for that field alone, whose type may come from another package.

```kotlin dovy
@EncodedAs(String)
value Money(cents: Int, currency: String) {
    fun show(): String = "${cents / 100}.${"${cents % 100}".padStart(2, '0')} $currency"

    pub static fun parse(text: String): Result<Money, String> { ... }   // or Money?
}
```

- `parse` gives a `Money?` or a `Result<Money, E>`, whose error is what the `DecodeError` says, with the path. A type without the two functions is an error at the annotation.
- It holds in the formats a person reads: JSON, TOML, YAML, CSV, XML, configuration, GraphQL (a `String`), JSON Schema and OpenAPI, and a parameter of a route. Dovy binary and Avro keep the fields, which are smaller, so an `Instant` there is still a number. Protocol Buffers write the text as a `string`, but for an `Instant` and a `Duration`, which are Google's `Timestamp` and `Duration`.
- The standard library's `Instant`, `Date`, `Time`, `DateTime`, `ZonedDateTime`, `Duration`, `Decimal`, `BigInt` and `Uuid` are written this way. JSON Schema gives them their `format`: `date-time`, `date`, `duration`, `uuid`.
- Code of your own asks with `comptime if T.asText`, and reads with `T.fromText(text)`, a `Result<T, String>` (`run/encoded_as_text.dovy`).

**What a field or a type can say.** Each of these is written on a field, or on a type for all its uses:

| Annotation | Effect |
|---|---|
| `@Skip` | The field is ignored: neither written nor read, in every format. A field that is not read must have a default |
| `@Skip(Format.Json, Format.Xml)` | Ignored in the formats named, written in the others |
| `@Skip(on = Encode)`, `@Skip(on = Decode)` | Ignored in one direction: a password that is read and never written back, a computed total that is written and never read. Both forms go together: `@Skip(Format.Json, on = Encode)` |
| `@SkipNull` | A null field is left out rather than written as null, in the formats where names travel; also on a type, for all its nullable fields |
| `@Name("x")`, `@Naming(Snake)` | The name in formats where names travel |
| `@Id(n)` | The number in formats where numbers travel |
| `@Codec(C)`, `@Codec(C, format = ...)` | Written and read by the codec `C` |
| `@EncodedAs(String)` | Written as its text |

**Your own serialization annotation.** A convention used in many places becomes one annotation of the program's own, in two ways.

```kotlin dovy
// 1. A name for annotations that exist: a composed annotation (13.6).
annotation Secret = [Skip(on = Encode)]
annotation Internal = [Skip(Format.Json, Format.Xml)]
annotation AsMoneyText = [Codec(MoneyCodec)]

// 2. An annotation that is the codec: it implements Codec<T>, and its parameters are its settings.
annotation Masked(keep: Int = 4) on Field : Codec<String> {
    fun encode(x: String, out: Writer) = out.text("*".repeat(x.byteCount - keep) + x.drop(x.byteCount - keep))
    fun decode(input: Reader): Result<String, CodecError> = input.text()
}

value Customer(
    name: String,
    @Secret password: String = "",
    @Internal riskScore: Int = 0,
    @Masked(keep = 2) card: String,
    @AsMoneyText balance: Money,
)
```

- An annotation that implements `Codec<T>` is a serialization annotation. The generated encoder of the enclosing type calls its `encode` and `decode` for the field it is written on, or, declared `on Type`, wherever a value of that type is written. It needs no `apply` and no registration.
- The compiler checks the use: `@Masked` on an `Int` field is an error at the field, because `Masked` is a `Codec<String>`. An `apply` in the annotation can check more and report with `target.error` (13.9).
- `format = Format.Json` in the annotation's use, or a `formats` parameter the annotation declares, limits it to some formats. The others keep the generated encoding.
- An annotation that only decides *whether* a field is written implements `FieldRule` instead: `fun include(format: Format, direction: Direction): Bool`, which the compiler evaluates with the annotation's arguments, so a program's own rule (`@AdminOnly`, `@Internal`) has the power of `@Skip`. A field has one such rule, and one that is not read has a default.
- When two apply, the nearest wins: an annotation on the field, then on the field's type, then the generated encoding. Two codecs on the same field for the same format are an error, and so is `@Skip` or `@Name` written on a field that a composed annotation already gives it.
- `dovy expand` shows the generated encoder with every codec and rule in place, and hovering a field lists what applies to it in each format.

**What each direction means.** The formats and the direction are named where the annotation is written, so they are known while compiling (`run/skip_forms.dovy`):

- A field with `on = Encode` needs no default where names travel: a sign-up without its password is refused. In Dovy binary and Avro, whose bytes hold the fields in order, it is not in the bytes and takes its default when read.
- A field with `on = Decode` is written, and what arrives for it is passed over.
- A patch (*Partial updates*, below) keeps the fields that the client does not see. It can set one that JSON reads and does not write, and it can neither `test` nor `copy` it; it cannot set one that JSON does not read. An element of a list keeps them when the patch leaves it as it was.
- JSON Schema and OpenAPI mark such fields `writeOnly` and `readOnly`. GraphQL shows a field only in the type, or only in the input, that has it.
- Configuration is not one of the formats: only a `@Skip` without formats applies to it, and `config.explain` masks a setting that is never written.
- A format of your own reads codecs with `T.hasCodec(Format.Json)`, `T.writeWith(Format.Json, x, out)`, `T.readWith(Format.Json, input)` and `T.codecShape(Format.Json)`, the same on a field of `T.fields`.
- Code of your own asks with `field.skips(Format.Json, Direction.Encode)` on a field of `T.fields`, or `field.skips(Direction.Encode)` for a format that is not in `Format`.

Status: `@Skip` in all its forms, `@SkipNull`, `@Name` and `@Naming` are implemented and read by JSON, TOML, YAML, CSV, XML, Avro (its schema included) and Dovy binary, and `@EncodedAs(String)` by the formats a person reads and Protocol Buffers. Implemented in every format too: `Codec<T>` and `@Codec` on types and fields, annotations that are a `Codec<T>` or a `FieldRule`, composed annotations that list `@Codec`, `@EncodedAs`, `@Skip`, `@SkipNull`, `@Name`, `@Naming`, `@Strict` or `@AsObject`, and `@EncodedAs(String)` on a field (`run/codecs.dovy`, `errors/codecs.dovy`). A field of an enum's variant takes the codec of its type.

### Partial updates

`json.Partial<T>` is a request body that changes only part of a `T`. It reads any JSON: an object is a JSON Merge Patch (RFC 7396), where each member replaces the field it names, `null` removes an optional field and a nested object is merged member by member; an array is a JSON Patch (RFC 6902), whose `add`, `remove`, `replace`, `move`, `copy` and `test` operations address fields and elements by JSON Pointers (RFC 6901).

```kotlin dovy
@Patch("/{id}")
fun edit(id: Int, @Body changes: Partial<Todo>): Result<Todo> = sql.patch(todos, id, changes)
```

- `json.applyPatch(x, p)` writes `x` as JSON, applies the patch and reads a `T` back, checking the constraints of 24.1. A patch can never leave a value that a whole body would have been refused for. A JSON Patch applies all of its operations or none, and a failed `test` refuses the patch.
- `data.patch(repo, id, p)` (also `sql.patch`) reads the row, applies the patch, checks it and updates the row. A patch that names the `@Id` field is refused.
- `p.fields()` lists the top-level fields a patch may change, for authorization checks before it is applied. `json.mergePatch`, `json.jsonPatch` and `json.pointer` work on `JsonValue` trees directly.
- OpenAPI (24.5) describes a `Partial<T>` body under `application/merge-patch+json` (the schema of `T` with every field optional) and `application/json-patch+json` (an array of operations).
- The type is `Partial`, not `Patch`, because `@Patch` already names the route annotation.

Status: implemented as described (`run/json_patch.dovy` runs the examples of both RFCs; `run/patch_routes.dovy` serves a `@Patch` route, its OpenAPI and a repository row). Not yet: patches of formats other than JSON, and a typed builder of patches for clients.

## 24.3 Configuration

A program's settings are an ordinary typed value. The compiler knows every configuration type of the program, so it checks the configuration files against them at build time, gives editors completion and errors inside those files, and turns every setting into a typed field the program reads without parsing anything.

```kotlin dovy
/// Settings of the shop service.
@Derive(Config)
value AppConfig(
    /// The port the HTTP server listens on.
    @Range(1..65535) port: Int = 8080,
    @Name("database_url") db: String,
    @Hidden apiKey: String,
    mode: Mode = Mode.Normal,
    pool: PoolConfig = PoolConfig(),
)

/// The connection pool.
@Derive(Config)
@ConfigRoot("pool")
value PoolConfig(
    /// Connections kept open at most.
    @Range(1..500) maxSize: Int = 20,
    idleTimeout: Duration = 5min,
    @Renamed("pool.max-idle") minIdle: Int = 2,
)

enum Mode {
    Normal
    ReadOnly
    Maintenance
}

let settings = config.load<AppConfig>()?
```

```toml
# config/app.toml
port = 9000
database_url = "postgres://db/shop"
api-key = "${env:SHOP_API_KEY}"
mode = "ReadOnly"

[pool]
max-size = 50
idle-timeout = "90s"
```

### Sources and their order

`config.load` reads these sources. Each one overrides the ones above it:

1. The defaults written in the type.
2. The configuration files: `config/app.<ext>`, then `config/app.<profile>.<ext>` for each active profile in order, then the files named by `DOVY_CONFIG` or `--config` (a comma-separated list; a name starting with `?` may be missing). Each file is read with what it imports (below).
3. A `.env` file in the project directory, in the `dev` profile only.
4. The secrets directory, when one is given: one file per setting (below).
5. Environment variables: `APP_PORT`, `APP_DATABASE_URL`, `APP_POOL_MAX_SIZE`. The prefix is the package name, or the one given by `@Prefix("SHOP")`. A list can also be given element by element, `APP_HOSTS_0`, `APP_HOSTS_1`.
6. Command-line options: `--port 9090`, `--pool.max-size 50`, `--pool.max-size=50`.
7. Overrides given in code, for tests: `Sources(overrides = ["port": "0"])`.

Every value remembers where it came from, so every message, `config.explain` and the editor name the file and line, the variable or the option that set it.

### Files and formats

- A configuration file is TOML (`.toml`), YAML (`.yaml` or `.yml`), JSON (`.json`) or Java properties (`.properties`). The format comes from the extension. A team migrating from Spring Boot keeps its `application.yml` by naming it: `Sources(name = "application")`.
- One name in two formats in the same place (`app.toml` and `app.yaml`) is an error, not a precedence rule to remember.
- **Imports.** A file lists other files in `dovy.import`, relative to itself: `dovy.import = ["shared.toml", "?local.toml"]`. An imported file overrides the file that imports it, as in Spring Boot; a name starting with `?` may be missing, and a cycle of imports is an error.
- **Profiles.** The active profiles come from `--profile`, then `DOVY_PROFILE`, as a comma-separated list read in order (`prod,eu`): each later profile overrides the earlier ones. The default is `dev` under `dovy run` and `dovy test`, and `prod` otherwise. `dovy.profiles.groups` in `app.<ext>` expands one profile into several (`prod = ["prod-db", "metrics"]`), and `dovy.profiles.include` adds profiles to every run. `config.profiles()` gives the active list, and dependency injection reads the same one ([24.4](#244-dependency-injection)).
- The table `dovy` is reserved for these keys; a configuration type cannot have a field of that name.

### Keys

- A setting's key is the field's name, or its `@Name`, under the field names of the values that hold it: `pool.maxSize`. `@ConfigRoot("pool")` binds a type to the table under that key, so a library's settings type can be loaded on its own, `config.load<PoolConfig>()`, from the same files as the application's.
- **Relaxed keys.** A key matches its field whatever its case and separators: `maxSize`, `max-size`, `max_size` and `MAX_SIZE` are the same key in files and options; kebab case is the recommended spelling in files. An environment variable is the key in screaming snake case after the prefix.
- **Renamed keys.** `@Renamed("pool.max-idle")` keeps reading an old key, in every source (`APP_POOL_MAX_IDLE` for a variable): the value is used unless the same source gives the new key, and a warning on standard error at start-up, and one in the editor, name the new key, with a quick fix that renames it in the file. `@Deprecated("...")` on a field warns the same way wherever the key is set.
- **Unknown keys.** A key that no configuration type of the program reads is an error at build time and in the editor, with the nearest known key suggested (`did you mean max-size?`). A file meant for something else can opt out with `dovy.ignore = ["legacy.*"]`. At run time `config.load<T>()` cannot know the other types, so it reports only the unknown keys under its own root.

### Values

- A value is read as the type of its field: `Bool` (`true`, `false`, and in variables and options also `yes`, `no`, `on`, `off`, `1`, `0`), integers and floats, `String`, enums by the name of a variant (relaxed like keys), `Duration` (`90s`, `5min`, `1h30min`, `250ms`, or a number of milliseconds), `memory.ByteSize` (`512KB`, `10MiB`, `1.5GB`, or a number of bytes; `KB` is 1000 bytes and `KiB` 1024), `http.Url`, `fs.Path`, `Regex` (its pattern; one that is not valid is refused with the reason), `Date` (`2026-12-09`) and `Instant` (`2026-12-09T10:15:30Z`), a list or set (an array in a file; JSON or comma-separated parts in a variable or option), `Map<String, T>` (a table, whose keys are kept as written), a nested value (a table), and any type that is `@EncodedAs(String)` ([24.2](#your-own-encoding)): the program's own `Endpoint` with a `show()` and a static `parse` is a setting written `db:5432`, and a text its `parse` refuses is reported with the source it came from.
- A nullable field may be left out; a field with neither default nor `?` is required.
- **Placeholders.** A string may refer to other settings and sources: `${pool.max-size}`, `${name:default}`, `${env:NAME}`, `${env:NAME:default}`, `${file:/run/secrets/db}` (the file's contents, without the final line break), and `${random.uuid}`, `${random.int}`, `${random.int(1,100)}`, computed once per load. `$${` writes `${`. Placeholders are resolved after every source is merged, so a later source changes what an earlier file refers to; a cycle is an error naming its keys.

### Secrets

- `@Hidden` marks a setting as a secret: masked as `****` by `show()`, `config.explain` and the observability endpoints (24.8), and never written to logs. When one is not of its type, in a configuration, a request, a row or a file of any format, the error names the field and does not quote what it held, nor the keys of its map. A recorded run holds a digest of it only ([33.4](33-costs-states-compatibility.md#334-recorded-runs)).
- `Sources(secrets = "/run/secrets")` or `DOVY_CONFIG_SECRETS` reads a directory of one file per setting, named by its key (`database-url`, `pool.max-size`) or by its environment variable name: the layout of Kubernetes secrets and Docker secrets. Every value read from it is hidden as well.
- Writing a `@Hidden` setting in plain text in a configuration file kept in the repository is a warning in the build and the editor, which suggests `${env:...}` or `${file:...}`.

### Checked at build time and in the editor

- `dovy check`, `dovy build` and `dovy test` check every file of the project's `config/` directory against the program's configuration types: unknown keys, values of the wrong type, enum names that do not exist, bounds of `@Range` and `@Length`, `@Pattern`, required settings that no committed file and no default provide for a profile (a warning, since an environment variable may provide them), placeholders that name nothing, renamed and deprecated keys, and plain-text secrets. A mistake in a committed configuration file stops the build, with the file, line and column, as a type error does.
- The language server (18.5) gives the same problems as you type in a configuration file, and in it:
  - completion of keys, for the table the cursor is in, each with its type, default and documentation, and of values: enum variants, `true` and `false`, the default, and the profiles for `dovy.profiles`;
  - hover on a key: its documentation (the field's `///` comment), type, default, bounds, environment variable and command-line option, and the value it has in each profile with where that value comes from;
  - go to definition from a key to its field, find references from a field to every file and line that sets it, and renaming a field renames its key in every configuration file;
  - quick fixes: the suggested key for an unknown one, the new key for a renamed one, and a missing required key added with a placeholder value.
  The VS Code extension and the IntelliJ plugin send `config/*.toml`, `.yaml`, `.yml`, `.json` and `.properties` files to `dovy lsp` for this.
- **Metadata for other tools.** `dovy config schema` writes a JSON Schema per configuration file (`target/config/app.schema.json`), so editors without the plugin (Taplo for TOML, the YAML language server) check and complete the files too; `dovy config metadata` writes every key with its type, default, documentation, environment variable and option as JSON.
- Spring Boot learns this from an annotation processor that runs on one module at a time, and its editors only warn. In Dovy the compiler sees every configuration type of the program and its dependencies, so a key read by a library is known, and a mistake is an error before the program runs.

### Loading, failures and changes at run time

- Values are validated as in 24.1. Every problem of every source is reported together, at start-up, each with its source: `pool.maxSize: must be at most 500 (from env APP_POOL_MAX_SIZE)`.
- `config.explain<AppConfig>()` prints every setting, its value and where it came from, with `@Hidden` values masked. `dovy run -- --config-explain` prints it and exits, for any program that loads its configuration through `config.load`.
- **Reloading.** `config.watch<T>()` gives a `Live<T>`: `live.current` is the last good configuration, `live.onChange { old, new -> ... }` runs after each change, `live.reload()` reads every source again now, `live.reloadIfChanged()` only when a file's time or size changed or a file appeared or went away, and `live.follow(scope, every = 2s)` does that in a task of the scope. The files and the secrets directory are watched; a new configuration that fails to load or validate is reported and the last good one stays. A field marked `@Fixed` (a port, a pool size) keeps the value it had at start-up, and a change to it is reported as needing a restart.
- **Injection.** A type with `@Derive(Config)` is provided to `wire` without a `@Provides` function: `config.load<T>()` builds it, so the wiring returns `Result` and fails with the configuration's problems. A `@Provides` function of that type, or a replacement given to `wire`, comes first. A component that takes `Live<T>` receives the watched configuration. `@Component(whenConfig = "search.enabled")` registers a component only when that setting is `true` as the program is wired (Spring Boot's `@ConditionalOnProperty`); a setting no source gives is `false`. Since configuration is read at run time, the graph is checked with and without it: what needs such a component takes it as `T?`, and taking it as `T` is a compile error that names the setting. What the component itself needs is built either way, so the rest of the graph shares it. The setting is one of the program's settings: configuration files that set it are checked and completed like the others, with `--search.enabled` as its option and `APP_SEARCH_ENABLED` as its variable.
- **The data layer.** `sql.DataSourceConfig` (`url`, `user`, `@Hidden password`, `pool`, `migrate`, `migrations`) is a configuration type with the root `datasource` (`migrations` names the directory of the migrations), and a program that wires a `Pool` without providing one gets it from `[datasource]`, as `spring.datasource` does. The database drivers, Dovy-DB's client, the cache and the broker clients ship configuration types of their own, so their keys are completed and checked like the program's.
- **Tests.** A configuration type is an ordinary value, so a test builds one directly. `Sources(dir = ..., profile = "test", env = [...], args = [...], overrides = [...])` loads from given sources, and `test.env` (19) sets variables for one test.

### Compared with Spring Boot

| Spring Boot | Dovy |
|---|---|
| `@ConfigurationProperties(prefix = "pool")` | `@Derive(Config) @ConfigRoot("pool")` on a value type; immutable, built through its constructor, so `init` checks run |
| `application.properties`, `application.yml`, `application-{profile}` | `config/app.toml`, `.yaml`, `.json` or `.properties`, and `app.<profile>.<ext>`; two formats of one name are an error |
| `spring.profiles.active`, profile groups, `spring.config.activate.on-profile` | `--profile`, `DOVY_PROFILE`, `dovy.profiles.groups`; one file per profile |
| `spring.config.import`, `optional:`, `configtree:` | `dovy.import` with `?`, and the secrets directory |
| Relaxed binding | The same, in files, variables and options |
| `${...}` placeholders, `${random.*}` | The same, plus `${env:}` and `${file:}`, with cycles reported |
| `@Validated` with Bean Validation | Validation is always on (24.1), every problem reported at once, with its source |
| Configuration metadata from an annotation processor, warnings in the IDE | Metadata from the compiler for the whole program; unknown keys and bad values are build errors; hover shows the value in each profile |
| `/actuator/env`, `/actuator/configprops` with sanitizing | `config.explain`, and the same over the observability endpoint, `@Hidden` masked |
| `spring-boot-properties-migrator` | `@Renamed`, with a warning and a quick fix |
| `@RefreshScope` (Spring Cloud) | `config.watch<T>()` and `Live<T>`, validated before it replaces the last good value, `@Fixed` for settings that need a restart |
| `@ConditionalOnProperty` | `@Component(whenConfig = ...)`, both graphs checked |

**Status.** The `config` package implements this: `config.load<T>()`, `config.explain<T>()`, `config.profiles()` and `config.watch<T>()` are its functions, used after `import dovy.config`. `dovy run` and `dovy test` build and run in the profile of `--profile`, else `DOVY_PROFILE`, else the manifest's `[inject] profile`, else `dev`, and pass it to the program as `DOVY_PROFILE`; the profile is part of the build's fingerprint, so changing it builds again (`tests/cache.rs`). `dovy build` with no profile chosen builds with none (every `!prod` component), and the built program then defaults to `prod` at run time.

- **Sources:** TOML, YAML, JSON and properties files, `dovy.import`, profiles (`--profile`, `DOVY_PROFILE`, groups and includes), extra files (`DOVY_CONFIG`, `--config`), a secrets directory masked in `explain`, and environment variables with relaxed keys.
- **Values:** placeholders (`${key:default}`, `${env:...}`, `${file:...}`, `${random.uuid}`...), enums, durations and lists; `memory.ByteSize`, `Date`, `Instant`, `Url` and every type that is `@EncodedAs(String)`, from files, variables and options (`run/config_values.dovy`); `@Renamed`, `@ConfigRoot`, `@Prefix` and `@Fixed`.
- **Live reload:** `Live<T>` with `current`, `reload()`, `follow(scope, every)` and `onChange`; `@Fixed` settings are reported as needing a restart.
- **Checked at build time:** `dovy check`, `build` and `test` check every file of `config/` against the program's `@Derive(Config)` types: syntax, unknown keys (with the nearest one suggested), types, ranges, secrets in plain text, and the text of a byte size, a date, an instant and a URL.
- **In the editor:** diagnostics, completion, hover, go to definition, find references, rename and quick fixes in configuration files, in VS Code and IntelliJ.
- **Injection:** a `@Derive(Config)` type that nothing provides is loaded by `wire`, `Live<T>` is watched, and `@Component(whenConfig = "...")` components are built when their setting is `true` (`config.enabled(key)`), in both compilers (`run/inject_config.dovy`, `errors/inject_config.dovy`). The file that wires them imports `config`. A component under `whenConfig` is built once for the graph (not `Each`, `Request` or `Fiber`), is not held in a `List<any T>` or `Map<String, any T>` yet, and is closed through a `@Destroy` method, not `Closeable`.
- **The data layer:** `sql.DataSourceConfig` is the `[datasource]` table (`url`, `user`, `@Hidden password`, `pool` from 1 to 10000, `migrate`, `migrations`). The PostgreSQL and MySQL drivers each provide their `Pool` from it, so a program that wires a `postgres.Pool` or a `mysql.Pool` and provides none gets the one the table describes, the table's `user` and `password` coming before the URL's (`src/packages/drivers/postgres/checks/postgres_datasource.dovy`). With `migrate = true` the driver applies the pending migrations of `migrations` (`migrations` by default) with the `migrate` package, over a connection of its own that holds the lock, before the pool is given: `wire` fails when one fails, and two instances that start together apply each once (`products/db/server/src/pgwire_test.dovy`). SQLite has no pool: its database is opened from a path. The settings of a type of the standard library are checked, and asked for, only where a configuration file has their table: a program that imports `sql` for something else need not have a `[datasource]`.
- **Options of several types:** an option that names no setting is a problem for the type whose `@ConfigRoot` it is under (for every type without a root); a type with a root leaves the options of the others alone.
- **Tools:** `--config-explain`, `dovy config metadata` and `dovy config schema`.
- **Not yet:** unknown keys reported by `load` at run time, and `@Length` and `@Pattern` in files. A `Regex` that is not valid is found when the program loads its configuration, not by the build's check of the files.

### Feature flags

The `flags` package switches features with the configuration. The features are the variants of an enum, so one that does not exist does not compile:

```kotlin dovy
import dovy.config
import dovy.flags
import dovy.flags.{Flag}

enum Feature { NewCheckout, DarkMode }

value Settings(pub flags: Map<String, Flag> = [:])

let live = config.watch<Settings>()?
let features = flags.of<Feature>({ live.current.flags })
if features.isOn(Feature.NewCheckout, user.id) { ... }
```

```toml
[flags]
new-checkout = { on = true, percent = 10, users = ["ada"] }
```

- A flag is off unless the configuration turns it on; then it is on for the `users` listed and for `percent` of the others (all of them unless it says less).
- A user's share depends on the feature and the user only: the answer does not change between requests or processes, and whoever has the feature keeps it as `percent` grows.
- The switches are read at each question, so a configuration that is read again (`live.follow`, `live.reload()`) counts at once. A file with a mistake leaves the flags as they were.
- `features.unknown()` lists the names in the configuration that are no feature of the program.

Status: written in Dovy, in `src/packages/flags`.

## 24.4 Dependency injection

Components declare what they need in their header. The compiler builds the object graph; there is no container at run time.

```kotlin dovy
@Component
class OrderService(repo: any OrderRepo, mailer: any Mailer, clock: any Clock)

@Component
shared class PgOrderRepo(pool: Pool) : OrderRepo

@Component
shared class SmtpMailer(config: AppConfig) : Mailer

@Provides
fun pool(config: AppConfig): Result<Pool> = Pool.connect(config.db)

@Provides
fun appConfig(): Result<AppConfig> = config.load<AppConfig>()

fun main(): Result<Unit> {
    let service = wire<OrderService>()?
    ...
}
```

- `@Component` registers a type. Its header parameters are its dependencies. It is also registered under every trait it implements.
- `@Provides` registers a function's return type. A function returning `Result<T>` makes the wiring fallible.
- `wire<T>()` builds `T` and everything it needs. The compiler turns it into plain constructor calls in dependency order. It returns `T`, or `Result<T>` when any provider can fail.
- A missing binding, two bindings for the same type with neither marked `@Primary`, or a cycle not broken by `Lazy<T>` is a compile error that shows the chain of dependencies. When two things of one type are needed, the recommended way is to give each its own one-field `value` type, such as `value ReadPool(pool: Pool)`; `@Named` is there for traits with several implementations (below).
- By default `wire` creates one instance of each component and shares it. `@Component(scope = Each)` creates a new instance for every dependent. A component with the default scope is shared by every fiber that uses it, so `@Component` and `@Controller` make a class a `shared class` ([11.6](11-concurrency.md#116-shared-class)): its fields must be shareable, which the compiler checks, and a component with no `var` fields takes no lock, so this costs nothing. A `@Component(scope = Each)` class stays a plain class. Per-request data travels in context values, not in components.
- Components that implement `Closeable` are closed in reverse order of creation when the value returned by `wire` is released.
- Tests replace bindings: `wire<OrderService>(with = [mock<Mailer>(), fake<Clock>()])`. Each instance passed replaces the binding of its type.
- Injection is optional. `OrderService(repo, mailer, clock)` still works.

### Profiles, conditions, scopes and lifecycle

```kotlin dovy
@Component(profile = "dev")
shared class ConsoleMailer : Mailer

@Component(profile = "prod")
shared class SmtpMailer(config: AppConfig) : Mailer

@Component(when = Feature.enabled("search"))
shared class SearchIndex(pool: Pool)

@Component(scope = Request)
class RequestContext(user: User, traceId: TraceId)

@Component
shared class Warmup(cache: Cache, index: SearchIndex?) {
    @Init
    fun start(): Result<Unit> = cache.load()

    @Destroy
    fun stop() { cache.flush() }
}

@Component
class ReportJob(builder: Lazy<ReportBuilder>, exporters: List<any Exporter>)
```

- **Profiles.** `profile = "dev"` registers a component only in that profile; `!prod` means every profile but `prod`. The profile is chosen at build time with `dovy build --profile prod` or `[inject] profile` in `dovy.toml`, so a program built for `prod` contains none of the `dev` components, and every profile's graph is checked at once: a binding missing in one profile is a compile error that names the profile. `wire<T>(profile = env("APP_PROFILE"))` chooses among the checked graphs at run time instead, keeping every profile's components in the binary.
- **Conditions.** `when = ...` takes a compile-time condition (13.4): a feature from `[features]`, the target, or a constant. A component whose condition is false does not exist, and what needs it must take it as `T?` (`index: SearchIndex?` above) or the build fails with the reason.
- **Scopes.** `Shared` (the default) makes one instance per `wire`; `Each` makes one per dependent; `Request` makes one per HTTP request or message handled, held in the request's context and released with it, and `Fiber` one per fiber. A longer-lived component that depends on a shorter-lived one is a compile error (a shared component cannot hold a `Request` one); it asks for `Provider<T>` instead, whose `get()` returns the current one.
- **Lifecycle.** `@Init` runs after the component and its dependencies are built, in dependency order; returning `Err` makes `wire` fail and closes what was already built. `@Destroy` runs in reverse order when the wired graph is released, like `Closeable`. There are no `@PostConstruct` surprises: what runs at startup is visible in the generated code.
- **Optional, lazy and many.** `T?` is `null` when nothing provides `T`. `Lazy<T>` builds `T` at its first `get()`, which also breaks a dependency cycle the compiler would otherwise refuse. `List<any T>` and `Map<String, any T>` receive every component implementing `T`, in declaration order or by name; `@Order(n)` sets the order.
- **Choosing among several.** Where two components implement one trait, `@Primary` marks the one injected by default, and a parameter can name the other with `@Named("smtp")`; this complements one-field `value` types, which remain the recommended way for values such as pools.
- **Seeing the graph.** `dovy inject graph` prints the graph of each profile, and the editor shows, on a parameter, which component it receives.

**Status.** `@Component` (`scope = Shared` or `Each`), `@Provides`, `@Primary` and `wire<T>()` are implemented. Each `wire<T>()` becomes generated code of plain constructor calls in dependency order; a missing or ambiguous binding, or a cycle, is a compile error showing the chain.

- **Profiles:** `profile = "dev"`, `"!prod"`, chosen by `--profile` or `[inject] profile`; every profile's graph is checked.
- **Conditions:** `when` with features, `Target.os()`, `Target.arch()` and constants, evaluated at compile time.
- **Collections and names:** `List<any T>` (ordered by `@Order`), `Map<String, any T>`, and `@Named`.
- **Lifecycle:** `@Init` methods; `wireClosing<T>()` returns a `Closeable` that runs `@Destroy` methods and closes components in reverse order.
- **Scopes:** `Request` (each HTTP request or event handler) and `Fiber`, with `Provider<T>` to reach a shorter-lived component; holding one directly is a compile error.
- **Laziness and tests:** `Lazy<T>` (which also breaks cycles), and `wire<T>(with = [mock<Mailer>()])` to replace bindings.
- **Not yet:** replacements held in variables, `wire<T>(profile = ...)`, cleanup when an `@Init` fails, `shared class` components, and `dovy inject graph`.

## 24.5 HTTP endpoints and clients

### Controllers

```kotlin dovy
@Controller("/todos")
@Component
class TodoApi(repo: any TodoRepo) {
    /// Lists todos, newest first.
    @Get
    fun list(@Query done: Bool? = null, @Query @Range(1..200) limit: Int = 50): Result<List<Todo>> =
        repo.all(done, limit)

    @Get("/{id}")
    fun find(id: Int): Result<Todo?> = repo.find(id)        // null becomes 404

    @Post
    @Auth(role = "editor")
    fun add(@Body todo: NewTodo): Result<Created<Todo>> = Ok(Created(repo.add(todo)?))

    @Delete("/{id}")
    fun remove(id: Int): Result<Unit> = repo.delete(id)     // Unit becomes 204
}

fun main(): Result<Unit> = Server(port = 8080).serve(wire<TodoApi>()?)
```

- `@Get`, `@Post`, `@Put`, `@Patch`, `@Delete` declare a route. Path parameters bind by name. `@Query`, `@Header`, `@Cookie` and `@Body` bind the rest.
- Parameters are converted and validated (24.1). A request that does not fit gets a 400 response listing the violations, before the function runs.
- Return types map to responses: a value with a format derive becomes 200 with a body; `null` becomes 404; `Unit` becomes 204; `Created<T>` becomes 201; `Response` is sent as it is. An `Err` whose error implements `HttpError` uses its status. Any other `Err` becomes 500 and is logged: the body is a Problem Details object with the title `Internal Server Error` and nothing about the error, whose text is in the log under `web`. The same holds for gRPC (status 2, `internal error`, logged under `grpc`) unless the error is a `GrpcStatus`, and for GraphQL (`internal error` with the path, the text on the standard error) unless it is a `GraphQLFailure`. Tests: `run/web_unexpected_errors.dovy`.
- Two routes that match the same requests are a compile error.
- **OpenAPI is generated** from the same declarations at compile time, with documentation comments as descriptions. `Server(openapi = true)` serves it at `/openapi.json`, and `dovy doc --openapi` writes it to a file.
- Each request runs on its own fiber, as in [chapter 17](17-standard-library.md#175-a-web-service). The `Router` API there remains for code that builds routes dynamically. Both produce the same route table.

**Status.** Controllers are implemented in the `web` package. A `shared class` marked `@Controller("/path")` gets a generated `router()`, so `Server(...).serve(api.router())` serves it, and `wire` builds it with its dependencies.

- Routes come from `@Get`, `@Post`, `@Put`, `@Patch` and `@Delete`; parameters bind by name, `@Query`, `@Body` and `@RequestHeader("name")`.
- Two routes answering the same requests are a compile error.
- Every controller gets `openApi()`, an OpenAPI 3.1 document served at `/openapi.json`; `dovy doc --openapi` writes one for the whole project.
- **Not yet:** `@Cookie`, parameter constraints (bodies are validated) and middleware.

### Middleware

Middleware is a wrapping annotation on a controller or a route, or a value passed to `Server(middleware = [...])`:

| Middleware | Annotation |
|---|---|
| Authentication with bearer tokens, JWT, sessions or API keys | `@Auth`, `@Auth(role = "admin")`, imported from `security` (24.12) |
| Rate limiting | `@RateLimit(100, per = 1min)` |
| Request time limit | `@Timeout(5s)` |
| CORS | `@Cors(origins = ["https://app.example.com"])` |
| Request logging, request identifiers, compression, static files, cookies, CSRF protection | Configured on `Server` |
| Health and readiness | `/health` and `/ready`, on by default |

WebSocket and server-sent event endpoints use `@WebSocket("/path")` and `@Events("/path")` on a function that takes the connection.

### Typed clients

```kotlin dovy
@HttpClient
trait GitHub {
    @Get("/users/{name}")
    fun user(name: String): Result<GitHubUser>

    @Post("/repos/{owner}/{repo}/issues")
    fun openIssue(owner: String, repo: String, @Body issue: NewIssue): Result<Issue>
}

let github = HttpClient.create<GitHub>(baseUrl = "https://api.github.com", auth = Bearer(token))
let ada = github.user("ada")?
```

Status: a trait marked `@HttpClient` gets a generated class `<Trait>Client(base, headers)` that implements it, so `let github: any GitHub = GitHubClient("https://api.github.com", headers)` stands for `HttpClient.create`. Each method must return a `Result`. A status of 400 or more is an `Err` with the status and body, and a 404 is `null` for a nullable result. An answer that breaks the condition of its type (32.2), as 0 for a `Result<Port>`, is an `Err` too, which says where: `$[1]: must be between 1 and 65535`. Not yet: `HttpClient.create<T>`, `auth`, retries and timeouts.

The implementation is generated at compile time. Clients honour `@Timeout`, `@Retry` and `@CircuitBreaker` (24.7), and propagate trace context.

### An API gateway

The `gateway` package puts one address in front of several services:

```kotlin dovy
import dovy.gateway.{Gateway, Path}
import dovy.security.{Rule, Security, bearer}

let gate = Gateway([
    Path("/admin/{rest...}", ["http://admin:8080"], rule = Rule.withRole("admin")),
    Path("/catalog/{rest...}", ["http://catalog:8080/api"], rule = Rule.public(), strip = "/catalog"),
    Path("/orders/{rest...}", ["http://orders-1:8080", "http://orders-2:8080"], limit = 100, per = 1min),
])
Server(port = 8080).serve(Security([bearer(tokens)]).protect(gate))
```

- **Routes.** The first path that matches takes the request. The service is asked for the path as the router read it, encoded again, so the path whose rule was checked is the one the service sees; one with `.` or `..` in it is refused.
- **Sign-in.** A path needs a caller who has signed in unless its `rule` says otherwise (24.12). The service receives the caller in `X-User-Id` and `X-User-Roles`; those headers, `Forwarded` and `X-Forwarded-*` are dropped when they come from the client. A service that trusts them must be reachable from the gateway only.
- **Limits.** `limit` requests per `per` for each caller, then 429 with `Retry-After`. Callers who have not signed in share one count, unless `caller` tells them apart.
- **Failures.** Addresses take turns. One that fails `failures` times in a row is left alone for `reset`. A `GET`, `HEAD`, `PUT`, `DELETE` or `OPTIONS` goes on to the next address; another method is sent once only. No answer within `timeout` is a 504, no connection a 502, no address left a 503.
- **Bodies** pass through as they arrive, both ways, over connections that are kept. A request goes on to the next address only while none of its body has been sent. An upload cut short is never passed on as a whole one, nor is an answer.
- **WebSockets** are carried to the service after the rule, the limit and the breaker. No other protocol is.
- **Limits of the package.** The services are spoken to over HTTP/1.1, so gRPC is not carried; a WebSocket must arrive over HTTP/1.1, and over TLS 1.3 when it is encrypted.

Status: written in Dovy, in `src/packages/gateway`.

### Links in responses

The `hypermedia` package writes what a client can do next into the response, as HAL (`application/hal+json`):

```kotlin dovy
import dovy.hypermedia
import dovy.hypermedia.{Link}

hypermedia.resource(order, [
    Link("self", "/orders/${order.id}"),
    Link("cancel", "/orders/${order.id}/cancel"),
])
// {"id": 7, "total": 30, "_links": {"self": {"href": "/orders/7"}, "cancel": {...}}}
```

`collection` writes a list with the links of each item, `pageLinks` makes `self`, `first`, `prev`, `next` and `last` for a page, and `linkHeader` writes links as a `Link` header (RFC 8288) for a response whose body stays as it is.

Status: written in Dovy, in `src/packages/hypermedia`.

### Tools for AI agents

An agent that works for someone calls tools: functions it is told the name, the purpose and the parameters of. The `mcp` package offers the methods of a service as tools, over the Model Context Protocol, beside the routes the same service may have:

```kotlin dovy
import dovy.mcp.{About, McpServer, Tool, ToolError}

@Controller("/items")
shared class Stock(items: Items) {
    @Get("/{item}/stock")
    @Tool("Get the number of units of an item in stock", readOnly = true)
    pub fun unitsOf(@About("The item's name") item: String): Int = items.count(item)
}

let agents = McpServer("shop").offer(stock)
Server(host = "127.0.0.1", port = 8080).serve(stock.router().include(agents.router()))   // agents at /mcp
```

- **What the agent is told** is the method's name (or `name = "..."`), the description, and JSON Schemas of the parameters and of the result, made from their types (24.1). A nullable parameter may be left out; one with a default that is not nullable is a compile error. A type with a condition goes in a field of a parameter, where JSON checks it.
- **Hints**: `readOnly`, `destructive` and `idempotent` are for the program the agent runs in, which may ask its user first. Nothing checks them.
- **Errors.** The agent reads what it can correct: a missing argument, a constraint that does not hold, the message of a `ToolError`, and what a route would tell with a status under 500. Any other error (the text of a `Result<T, String>` too), or a failure, is "the tool failed", and goes to the log with the tool's name.
- **Who may call.** Everyone who can reach the server, unless a rule says otherwise. `Routes().with(agents, Rule.signedIn())` asks for a caller who has signed in, and `@Auth` on a method that a tool calls is checked against that caller. `@Allow` is checked on a route only: `@Tool` beside it is a compile error, and a tool must not call a method that relies on it. A parameter that holds a `Principal` or a `Request`, at any depth, is a compile error, since the agent would say who calls: read `Principal.current()`. A web page of another site may call the server only when its origin is in `origins`, and reads the answer only when `Defences(cors = ...)` allows it.
- **A route that is a tool.** `@Body`, `@Validated` and `@RequestHeader` beside `@Tool` are compile errors: the checks of a route (a group of constraints, a `Check` component) do not run for an agent.
- **Started by the agent.** `agents.serveStdio()` answers on the standard input and output, one call at a time. The program must print nothing else there.
- **Versions.** It speaks the revision 2026-07-28 of the protocol, where each request stands alone, and 2025-11-25 and 2025-06-18. The protocol's prompts and resources are not offered.

The protocol is young and changes, so it is in a package with versions of its own and nothing of it is in the language.

Status: written in Dovy, in `src/packages/mcp`. With Dovy 0.5.4, a method that another annotation wraps (`@Auth`, `@Transactional`, `@Retry`...) is not offered, and nothing says so but `agents.toolNames`, which a test should compare with the list expected, and the log: put `@Tool` on a method that calls it. Dovy 0.5.5 and later offer it, with what is around it (13.5, `run/reflect_wrapped.dovy`).

### What a service speaks

| Style | How it is declared | Wire format |
|---|---|---|
| REST | `@Controller` classes and `@HttpClient` traits (above) | JSON by default; any format with a derive (24.2): CBOR, MessagePack, XML, form data, chosen by `Content-Type` and `Accept` |
| OpenAPI | Generated from controllers; `import openapi` turns a document into client traits or controller traits to implement (18.8) | OpenAPI 3.1 |
| GraphQL | `@GraphQL` classes and `@GraphQLClient` traits (below) | GraphQL over HTTP, subscriptions over WebSocket |
| gRPC | `import dovy.format.proto`: messages become values, services become traits (below) | Protocol Buffers over HTTP/2, gRPC-Web for browsers |
| Streams | `WebSocket` and server-sent events in `http` (17.5) | As written |

One service may serve all of them from the same components: `Server(...).serve(todos, todoGraph, orderService)`.

### GraphQL

```kotlin dovy
@Derive(GraphQL)
value Todo(id: Int, title: String, done: Bool, authorId: Int)

@GraphQL
@Component
class TodoGraph(repo: any TodoRepo, users: any UserRepo) {
    /// All todos, newest first.
    @Query
    fun todos(done: Bool? = null, @Range(1..200) first: Int = 50): Result<List<Todo>> =
        repo.all(done, first)

    @Mutation
    @Auth(role = "editor")
    fun addTodo(input: NewTodo): Result<Todo> = repo.add(input)

    @Subscription
    fun todoAdded(): Seq<Todo> = repo.added()

    /// A field of `Todo` computed here; the calls of one request are batched.
    @Field(of = Todo)
    @Batch
    fun author(todos: List<Todo>): Result<Map<Int, User>> =
        users.byIds(todos.map { it.authorId })
}

fun main(): Result<Unit> = Server(port = 8080, graphql = "/graphql").serve(wire<TodoGraph>()?)
```

- **The schema comes from the types.** A type with `@Derive(GraphQL)` is an object type, its fields are fields, `T?` is nullable and `T` is non-null, an enum is an enum, a sum type is a union, and a trait implemented by such types is an interface. Inputs are the parameters' types. Documentation comments become descriptions, `@Deprecated` becomes `@deprecated`. The schema is built at compile time; nothing is read by reflection while serving.
- **Root fields** are the methods marked `@Query`, `@Mutation` and `@Subscription`. On a method of a `@GraphQL` class `@Query` declares a query field; on a parameter of a controller it binds a query parameter, as above. A subscription returns a `Seq<T>` and is served over WebSocket (the `graphql-transport-ws` protocol) or server-sent events; the stream ends when the client unsubscribes or the request scope closes.
- **Arguments are validated** by the constraints of 24.1 before the method runs; violations are GraphQL errors with their paths and an `extensions.code`.
- **No N+1 queries.** `@Field(of = T)` adds a computed field to `T`. With `@Batch`, the method receives every parent of one request at that level in one call and returns a map by key, so a list of 50 todos costs one query for their authors.
- **Queries are bounded.** `Server(graphql = ...)` rejects queries deeper or costlier than its limits (`maxDepth`, `maxCost`, each field costing 1 unless `@Cost(n)` says otherwise), supports persisted queries by hash, and turns off introspection in production profiles unless asked.
- **Errors.** An `Err` becomes an entry of `errors` with the field's path, its value `null`; an `Err` of an error implementing `GraphQLError` sets its message and extensions. Other errors are logged and reported as an internal error, without their text.
- **The schema as a file.** `dovy doc --graphql` writes the SDL, and a test can compare it with the committed one, so a breaking change to the schema fails the build.
- **Typed clients.** A trait marked `@GraphQLClient(schema = "api/shop.graphql")` declares operations as methods, each with its query as an annotation; the compiler checks every query against the schema, and the result types against the selected fields:

```kotlin dovy
@GraphQLClient(schema = "api/shop.graphql")
trait Shop {
    @Operation(r"query($id: ID!) { order(id: $id) { id total lines { sku quantity } } }")
    fun order(id: String): Result<Order?>
}
```

**Status.** A `shared class` marked `@GraphQL` gets `execute(...)`, `graphqlRouter()` and `subscribe(...)`, and a schema derived from its types.

- **Serving:** queries and mutations over POST and GET; subscriptions over WebSocket (`graphql-transport-ws`) and server-sent events.
- **Schema from types:** values and classes are object types, enums are enums, `T?` is nullable, `any Trait` is an interface, an enum of objects is a union. `dovy doc --graphql` writes it.
- **Queries:** variables, fragments, aliases, `@skip`, `@include`, `__typename` and introspection; each operation is checked against the schema before it runs, and depth and cost limits refuse heavy queries.
- **Batching:** `@Field` resolvers, with `@Batch` answering a whole level in one call.
- **Client:** a trait marked `@GraphQLClient(schema = "file.graphql")` gets a generated client, and each `@Operation` is checked against the schema at compile time.
- **Not yet:** `@Cost`, persisted queries, descriptions from comments, constraints on arguments, and turning introspection off in production.

### gRPC

```kotlin dovy
import proto "proto/orders.proto"

@Component
class Orders(repo: any OrderRepo) : orders.OrderService {
    override fun place(request: orders.PlaceOrder): Result<orders.OrderPlaced> = repo.place(request)
    override fun watch(request: orders.Watch): Seq<orders.OrderEvent> = repo.events(request.customer)
}
```

- `import dovy.format.proto` compiles the `.proto` file at build time: each message is a value type with its binary encoding and its JSON mapping, each enum an enum, each `oneof` a sum type, and each service a trait with one method per call. Unary, server-streaming, client-streaming (`Seq<T>` as a parameter) and bidirectional calls are supported.
- `Server(...).serve(orders)` serves the service over HTTP/2 with deadlines, cancellation, metadata, compression and status codes; gRPC-Web is served on the same port for browsers, and reflection and health checking are on by default.
- `grpc.client<orders.OrderService>(target)` gives a typed client with deadlines, retries (24.7), load balancing over the addresses DNS returns, and trace context.

**Status.** `import dovy.format.proto` reads proto3 files (and proto2's `optional` and `required`):

- each message is a value with `encode()` and `decode()`; each enum an `enum`; each oneof an enum held as `T?`;
- each service is a trait, with a generated `<Service>Client` over HTTP/2 and a `<service>Router` that serves an implementation, streams in both directions included;
- gRPC-Web over HTTP/1.1, the health check, and server reflection, so `grpcurl` can list, describe and call a Dovy server without its `.proto` files.

**Not yet:** compression, the JSON mapping, the well-known types, gRPC-Web's text encoding, and extensions in reflection.

## 24.6 Databases

### Checked queries

```toml
[sql]
dialect = "postgres"
schema = "migrations/"
```

With a schema declared, every SQL literal passed to `sql` is checked at compile time against the schema built from the migration files: table and column names, the number and types of parameters, and the columns returned against the row type. No database is needed for the check.

Status: in a project with a `migrations/` directory, the schema is built from its `.sql` files in name order (`create table`, `drop table`, and `alter table` adding, dropping or renaming a column or renaming the table), and repositories are checked against it at compile time: each row type's `@Table` must be a table the migrations create and each of its fields a column of it, and each `@Query` may name only tables that exist and their columns (through aliases and `table.column`), with the nearest name suggested. Not yet: SQL literals passed to `sql` functions outside repositories, the types of parameters and columns, and the columns a query returns against its result type. A single file has no migrations and is not checked against a schema. An `@Query` naming a table or a column the migrations do not create is reported on that word, in the query's text; the language server is given the same schema, so an editor underlines the word as it is typed, before anything is built (Rust compiler; the one written in Dovy reports it on the method's name).

### Migrations

Migration files live in `migrations/`, named `0001_create_todos.sql`, `0002_add_due_date.sql`, and so on. `Migrator(db, "migrations").migrate()?`, from the `migrate` package (below), applies the pending ones, each in a transaction, and records them in the database. `dovy db new <name>`, `dovy db migrate` and `dovy db status` do the same from the command line.

A migration may end with a line `-- down` followed by the statements that undo it; only the part before it is applied and checksummed. The file is split into statements as its database reads it: at each `;` outside quotes, comments and the body of a trigger or a procedure, with a line that ends at `\n`, `\r` or both; a comment the database runs (MySQL's `/*! ... */`) is sent. `R_name.sql` is a repeatable migration, applied after the versioned ones and again whenever its checksum changes. `0008_backfill.dovy` is a code migration: `fun up(db: Database): Result<Unit>` and an optional `fun down`, run in the same order and transaction. A file in `migrations/<dialect>/` (`postgres`, `mysql`, `sqlite`, `dovydb`, `memory`) replaces the file of the same name on that dialect. Comment lines at a file's top control it: `-- context: a, b` (applied only when one of them is active), `-- precondition: QUERY` with `-- on-fail: halt|skip|mark-ran`, and `-- transaction: none`.

**The `migrate` package.** The engine is the `migrate` package of the `db-drivers` group. `Migrator(db, dir, outOfOrder, contexts, code)` has `status()`, `migrate()`, `validate()`, `baseline(version)`, `repair()` and `undo(n)`. The history is the table `dovy_migrations` (name, version, description, kind, checksum, installed_on, execution_ms, success). A migration edited after it was applied is refused, and so is a version below one already applied unless `outOfOrder = true`. Each migration is applied under a lock, and the history is read again under it, so instances starting together apply each migration once: a PostgreSQL advisory lock taken in the migration's transaction, MySQL's `GET_LOCK`, and for every other driver a row in `dovy_migrations_lock`, taken over once stale. Each driver's part sits behind the `Dialect` trait (`dialectFor(driver)`, from `Driver.dialect()`). `db.schema(mode)` (and `db.schemaFromConfig()`, from `[sql] schema`) brings the schema to a startup mode: `Validate` compares the live schema with the migrations and the history and stops with the differences; `Migrate` applies, then validates; `Create` and `CreateDrop` build the schema from `Tables().add<T>()` or the migrations, `CreateDrop` dropping it when its session closes, both refused on a database on another machine unless `allowRemote`; `None`. A file and the database in memory are on this machine, and so is an embedded Dovy-DB; PostgreSQL and a Dovy-DB server are asked the address the connection reached them at (`inet_server_addr()`) and are local at `127.0.0.1` or `::1`, or over a socket of the machine; a server that does not answer, and MySQL reached from another host, are remote. Without `[sql] schema` the mode follows the profile: dev `Migrate`, test `CreateDrop`, prod `Validate`. In `src/std/sql`, `db.apply(migrations)` and `db.migrate(dir)` keep their behaviour for one release, marked deprecated: the standard library cannot depend on a package, so they are not forwarders but use the same `dovy_migrations` table.

**The commands.** `dovy db new <name>` writes the next numbered file. `dovy db migrate|status|validate|baseline VERSION|repair|undo [n]` work, without a URL, on a development ledger in `target/db/applied` (each applied migration's name and checksum), and with `--url`, or the `[datasource] url` of `config/app.toml` and the active profile's file, on that database (`postgresql://`, `mysql://`, `mariadb://`, `sqlite:`, `dovydb://`): `dovy db` writes a small program in `target/db/runner` that depends on `migrate`, the driver and the project's code migrations, builds it once per content, and runs it with the URL in its environment. `dovyc db` does the same. `dovy db queries` lists every repository method with the SQL it runs. `dovy db diff [name] [--dialect D]` compares the `@Table` types with the schema the migrations build and writes the next migration in the dialect's types (`--dialect`, else `[sql] dialect` of `dovy.toml`, else portable types): a table for a type or `@ManyToMany` link that has none, with a generated identity key in the dialect's form; the columns added; a column renamed when the field says `@Renamed("old")`; a column no longer mapped as a commented `drop column`, since dropping data is written by hand; an index `ix_<table>_<columns>` on each relation's key columns that has none (a `@ManyToMany` link's two columns, a `@BelongsTo` key, a `@HasMany` or `@HasOne` key on the child's table). After a line `-- down` it writes the statements that undo them, newest first.

Status: all of the above is implemented in both compilers and tested on the in-memory driver, SQLite, PostgreSQL 16 (two processes migrating at once, undo, baseline, validate) and MariaDB 10.11. Dovy-DB's documents, key spaces, vector and geo indexes, graphs and time series are versioned by `dovydb_migrate` (below). A `dovydb://` URL goes through the `postgres` driver, whose dialect answers `dovydb` when the server keeps versions; it has not yet been run against a Dovy-DB server.

**Dovy-DB's documents.** Collections and their indexes live in Dovy-DB's storage layer, which SQL does not reach, so they are versioned by the `dovydb_migrate` package (`products/db/migrate`), on an embedded database ([decision of 2026-12-23](decisions.md)). `Embedded(db)` wraps a `dovydb.Database` as a `sql.Database` and runs the same `Migrator` on it: tables and documents share one `dovy_migrations` history, one order and one lock. A document step is a file `NNNN_name.dovydb` of one command a line, with a `-- down` section, run in the step's transaction:

```text
create collection posts
create unique index on posts (slug)
create index on posts (author.name)
rename field posts.body to text
remove field posts.draft
default field posts.tags = []
drop index on posts (slug)
drop collection posts
```

**Dovy-DB's other models** go through the same file, history, order and lock ([decision of 2026-12-26](decisions.md)):

```text
create key space sessions (ttl = 30min)
create index on sessions (user)
set ttl of sessions = 1h
create vector index posts_embedding (dims = 384, metric = cosine)
rebuild vector index posts_embedding (dims = 384, metric = cosine, m = 32, ef = 128)
create geo index shops_at (encrypted = true, precision = 10)
rebuild geo index shops_at
create shape index shops_area
create graph social
create node type social.Person (name)
create unique edge type social.KNOWS from Person to Person (since)
rename node type social.Person to Human
create series metrics (retention = 90d)
create rollup on metrics (1h avg) keep 365d
set retention of metrics = 30d
keep rollup on metrics (1h avg) for 730d
drop rollup on metrics (1h avg)
```

`drop` takes away any of them. Indexes and the `field` commands work on key spaces as on collections. A length of time is a whole number and a unit, and `0s` means for ever.

**What the types declare.** `Models().add<Post>().add<Person>()` lists the types; their annotations are the package's own:

| Annotation | Declares |
|---|---|
| `@Document("posts")`, `@KeySpace("sessions", ttl = 30min)` on a type | A collection; a key space and how long its values live. `@Indexed` or `@Indexed(unique = true)` on a field gives it an index |
| `@Vector(dims = 384, metric = Metric.Cosine, m = 16, efConstruction = 64)` on a field of any stored type, a `@Table` included | The vector index `<store>_<field>` |
| `@GeoIndexed` on a `GeoPoint` or `Shape` field; `@GeoIndexed(encrypted = true, precision = 10)` | The geo or shape index `<store>_<field>` |
| `@Node("Person", graph = "social")` on a type | A node type: every node with the label has the type's fields that are not nullable, its `@Id` apart |
| `@Edge("KNOWS", graph = "social", from = "Person", to = "Person", unique = true)` on a type | An edge type: the labels it joins, the properties each edge has, and whether it joins two nodes once |
| `@Series("metrics", retention = 90d, rollups = [Rollup(1h, Aggregate.Avg, keep = 365d)])` on a type | A store of time series, how long its points are kept, and what it rolls up |

`embedded.schema(mode, models = types)` checks them at startup under `Validate` and `Migrate` (a difference stops the program, naming each), and builds them under `Create` and `CreateDrop`. `writeDiff(types, dir, name)` writes the next `.dovydb` migration with its down section. What no type declares any more (an index, a node or edge type, a rollup) is written as a comment, never dropped. `versions(dir)` gives each object's version, that of the last applied step that changed it. A `.dovydb` step against any other database is refused with a message that names `dovydb_migrate`.

**When data must change too.** A `.dovy` code migration reaches the models of its step with `models(db)`: `reshape(name) { ... }` rewrites documents or the values of a key space, and `reembed(name, config) { id, payload -> ... }` makes a vector index again with new vectors. A change of dimension needs that, and so does leaving the cosine, whose index keeps its vectors normalized; `writeDiff` then fails with the call to write instead of emptying the index. Going to the cosine is a rebuild that cannot be undone, so its step has no down section. A node type, an edge type or a unique index that the data does not fit fails the step, naming the node, edge or key, and nothing of the step stays.

Not covered: a `gist` or `gin` index is created by SQL, in a `.sql` step (`Embedded(db, extensions = [Gis()])` when the step uses an extension's types), and is not diffed from the types.

**Schema versioning: the plan and its checklist** ([decision of 2026-12-20](decisions.md)). Flyway's model is the base (versioned plain-SQL files applied in order and recorded in a history table); Hibernate's generation from the model only writes files a developer reviews, never `ddl-auto=update` against a live database; Liquibase's rollback, preconditions and contexts are kept, without XML. The engine is the `migrate` package of the `db-drivers` group, not the standard library: a program links it only when it uses it. The toolchain keeps its integration: `dovy db` (and `dovyc db`) call it, the compiler builds the schema from the migrations to check queries, and `dovy db diff` writes migrations from the types.

- [x] Numbered files in `migrations/`, `dovy db new|migrate|status|diff` on a development ledger, `db.apply`, diff from `@Table` types with `@Renamed` and commented drops, queries checked against the migrations' schema, in both compilers.
- [x] 1. The history table: version, description, checksum, installed_on, execution_time, success; a migration edited after it was applied is refused; gaps are refused unless `outOfOrder = true`.
- [x] 2. The lock against concurrent startup: a PostgreSQL advisory lock, MySQL `GET_LOCK`, a lock row for SQLite, Dovy-DB and any other driver.
- [x] 3. The CLI on real databases: `dovy db migrate|status|validate|baseline|repair|undo` with `--url`, or the `config/` datasource and profile, for PostgreSQL, MySQL, SQLite and Dovy-DB; the development ledger stays the default without a URL.
- [x] 4. Startup modes, `db.schema(mode)` and `sql.schema` in config: `Validate` (the live schema against the types and the migrations, stopping with a diff; recommended in production), `Migrate` (apply, then validate), `Create` and `CreateDrop` (straight from the types, for tests and in-memory databases, refused on a non-local database unless allowed), `None`; defaults dev `Migrate`, test `CreateDrop`, prod `Validate`.
- [x] 5. `baseline` for an existing database and `repair` for failed rows and checksums after a reviewed edit.
- [x] 6. Rollback: a `-- down` section in a migration, `dovy db undo [n]`; `dovy db diff` writes it where it can.
- [x] 7. Repeatable migrations, `R_name.sql`, applied again when their checksum changes, after the versioned ones.
- [x] 8. Code migrations in Dovy, `migrations/0007_backfill.dovy` with `fun up(db: Database): Result<Unit>`, in the same transaction and ordering.
- [x] 9. Dialect overrides (`migrations/postgres/`, `migrations/mysql/`...), `dovy db diff` in the target dialect, indexes for relation keys.
- [x] 10. The `migrate` package in `db-drivers`, each driver's lock and dialect behind its small trait; `db.apply` and `db.migrate` kept in `src/std/sql`, deprecated, for one release (not forwarders: the standard library cannot depend on a package).
- [x] 11. Every data model under one history and one ordering, each with diff from its annotated types, migration steps (a typed step list or a `.dovy` code migration where SQL cannot say it) and startup validation: SQL tables (row and column storage); documents (`@Document`: collection versions, path indexes, reshaping); key-value (`@KeySpace`: key spaces, secondary indexes); vectors (`@Vector` dimension and metric, index rebuilds, re-embedding); geo indexes; graphs (`@Node`/`@Edge` types, edge constraints); time series (`@Series` retention and downsampling).

### Repositories

```kotlin dovy
@Derive(Row)
@Table("todos")
value Todo(@Id id: Int, title: String, done: Bool = false)

@Repository
trait TodoRepo : Crud<Todo, Int> {
    @Query("select * from todos where done = ? order by id desc limit ?")
    fun byStatus(done: Bool, limit: Int): Result<List<Todo>>

    @Query("update todos set done = true where id = ?")
    fun complete(id: Int): Result<Unit>
}
```

- `@Repository` generates the implementation of a trait, as a component (24.4).
- `@Query` methods run exactly the SQL written. Parameters bind by position, or by name with `:name`.
- `Crud<T, K>` adds `find(id)`, `all()`, `insert(x)`, `update(x)`, `delete(id)` and `count()` for a type with `@Table` and `@Id`.
- A method without `@Query` whose name reads as a query gets its SQL from its name and signature (below).
- Every query can be read before it runs: written in `@Query`, derived from a name, or built from relations (below), and shown by the tools. Nothing is loaded lazily and nothing is written without a call that says so.

**Status.** Implemented in the `sql` package. A `@Repository` trait extending `sql.Crud<T, K>` gets a generated `<Trait>Impl(db)` with `find`, `get`, `all`, `insert`, `update`, `save`, `delete`, `count`, `exists` and their bulk forms; `@Id(generated = true)` lets the database choose the key.

| Driver | Package | Notes |
|---|---|---|
| In memory | `sql.memory()` | For tests |
| SQLite | `sqlite` | The system's SQLite through C interop |
| PostgreSQL | `postgres` | Pools, binary parameters, pipelining |
| MySQL, MariaDB | `mysql` | TLS, `caching_sha2_password`, prepared statements, pools |
| MongoDB | `mongo` | BSON, cursors, aggregation, transactions, change streams |

The drivers live in the `db-drivers` group, outside the standard library, so a program links only the one it uses. **Not yet:** `@Document` repositories over `mongo`.

### Repository kinds

Repositories form one family, as in Spring Data, with a base every store shares and a kind for each data model. A repository trait extends the kind that matches where its type lives, and gets that store's operations on top of the shared ones:

| Trait | Package | For | Adds |
|---|---|---|---|
| `Repository<T, K>` | `data` | any store | nothing: a marker that allows derived queries and `@Query` |
| `Crud<T, K>` | `data` | any store | `find(id)`, `get(id)`, `all()`, `insert`, `update`, `save`, `delete`, `count()`, `exists(id)`, and their list forms (`insertAll`, `saveAll`, `deleteAll(ids)`) |
| `Paging<T, K>` | `data` | any store | `all(page)`, `all(sort)`, `all(page, sort)` |
| `SqlRepository<T, K>` | `sql` | tables, `@Table` | everything above, plus `upsert`, `lock(id, mode)` (`for update`, `for share`, `skip locked`), batched writes, `refresh`, relations and typed queries (below), and `@Query` in SQL |
| `DocumentRepository<T, K>` | `mongo.docs` (in `db-drivers`) | collections, `@Document` | `patch(id, changes)` for partial updates (`set`, `unset`, `increment`, `push`, `pull` on paths), `findByExample`, typed aggregation pipelines, text search, and `@Query` as a document filter checked against `T` |
| `KeyValueRepository<T, K>` | `kv` | key spaces, `@KeySpace` | `put`, `putIfAbsent`, `compareAndSet`, `expire(id, ttl)`, `scan(prefix)`, and derived queries on the key and declared secondary indexes only |
| `VectorRepository<T, K>` | `vector` | `@Vector(dims, metric)` fields | `nearest(v, k, filter)` and the `Near` operator in names, `findTop10ByEmbeddingNear(v)`, with the distance in the result when asked for |
| `GraphRepository<T, K>` | `graph` | `@Node` and `@Edge` types | `neighbors(id, edge, direction)`, `paths(from, to, edges, maxDepth)`, and `@Query` as a graph pattern checked against the node and edge types |
| `TimeSeriesRepository<T, K>` | `timeseries` | `@Series` types | `append`, `range(from, until)`, `aggregate(window, by)` with downsampling, `latest`, and retention from `@Series(retention = 90.days)` |

```kotlin dovy
@Derive(Row)
@Document("articles")
value Article(@Id id: String, title: String, tags: List<String>, author: Author, views: Int)

@Repository
trait ArticleRepo : DocumentRepository<Article, String> {
    fun findByTagsContaining(tag: String): Result<List<Article>>
    fun findByAuthorNameOrderByViewsDesc(name: String): Result<List<Article>>
}

@Derive(Row)
@Table("places")
value Place(@Id id: Int, name: String, @Vector(dims = 384, metric = Cosine) embedding: List<f32>, location: geo.Point)

@Repository
trait PlaceRepo : SqlRepository<Place, Int>, VectorRepository<Place, Int> {
    fun findTop5ByEmbeddingNear(query: List<f32>): Result<List<Place>>
    fun findByLocationWithin(center: geo.Point, radius: Distance): Result<List<Place>>
}

fun popular(articles: ArticleRepo, id: String): Result<Unit> {
    articles.patch(id, Changes<Article>().increment { it.views })?
    return Ok(Unit)
}
```

- **The type says where it lives.** `@Table`, `@Document`, `@KeySpace`, `@Node`, `@Edge` and `@Series` place a type in a data model, and a repository's kind must match it: a `DocumentRepository` of a `@Table` type is a compile error. A type can carry a vector or geographic field in any model that supports one, so one repository may extend a model's kind and `VectorRepository` together, as `PlaceRepo` does.
- **One name parser, each store's operators.** Derived names are parsed once by `data` into a query that names no store; each kind translates it to its own language and declares the operators it can run. On top of the operators above, documents add paths into nested values and lists (`findByTagsContaining`, `findByAuthorName`), vectors add `Near`, geography adds `Near`, `Within` and `Intersects` on `geo` fields in any model that indexes them, and time series add `Since` and `InLast`. A name the store cannot run is a compile error that names the store and the part: *`findByTitleLike`: a key-value store has no `Like`; declare a secondary index on `title` with `@Indexed`, or use a document collection*.
- **The same results everywhere.** The result types, `NotFound` and `NotUnique`, projections, `Page`, `Sort`, streams, `@Transactional` and the tools (`dovy db queries`, hover) behave alike in every kind. Code written against `Crud<T, K>` runs unchanged on any store; code that needs a store's own operations names its kind, so the dependency shows in the signature.
- **One database, several models.** Dovy's own database (Phase 5) holds every model in one transaction, so repositories of different kinds over it join the same `@Transactional` transaction: an order row, its document and its embedding commit together. Over separate stores, a transaction spans one store, and a call that would span two is a compile error when it is visible, as for `readOnly` below.
- **One trait for Dovy's database.** Over a multi-model database, listing kinds by hand is noise, so the database's package offers `dovydb.Repository<T, K>`: the compiler reads the type's annotations and fields and gives the repository the operations of every model the type uses. A `@Table` type with a `@Vector` field and a `geo.Point` gets the SQL operations, `nearest` and the geographic operators; a `@Document` type gets the document ones. Each type still has its own repository, since a repository is the access path to one aggregate; what it can do follows the type, and changing the type (adding an embedding) adds the operations without touching the trait. The specific kinds remain for other stores, and for code that wants its signature to say exactly which operations it depends on.

```kotlin dovy
@Repository
trait PlaceStore : dovydb.Repository<Place, Int> {
    fun findTop5ByEmbeddingNearAndNameContaining(query: List<f32>, part: String): Result<List<Place>>
}
```
- **Open to other stores.** A store is supported by implementing `data.Store` and the kind's trait for its driver; a third-party package (Cassandra, Elasticsearch, Redis) adds its own kind the same way, reusing `data`'s name parser, results and checks.

### Queries from method names

A method of a `@Repository` trait with no `@Query` is a query when its name reads as one. The compiler parses the name against the fields of the row type, writes the SQL for the project's dialect, and checks it against the schema like any other query (above).

```kotlin dovy
@Derive(Row)
@Table("products")
value Product(@Id id: Int, code: String, name: String, price: Decimal, stock: Int,
              category: String, active: Bool, createdAt: Instant)

@Repository
trait ProductRepo : Crud<Product, Int> {
    fun findById(id: Int): Result<Product?>                    // null when there is no row
    fun getById(id: Int): Result<Product>                      // Err(NotFound) when there is no row
    fun findOneByCode(code: String): Result<Product?>          // Err(NotUnique) when two rows match
    fun findByCode(code: String): Result<Product?>
    fun findByCategoryAndActiveTrue(category: String): Result<List<Product>>
    fun findByPriceBetweenOrderByPriceDesc(lo: Decimal, hi: Decimal): Result<List<Product>>
    fun findTop10ByCategoryOrderByCreatedAtDesc(category: String): Result<List<Product>>
    fun findByNameContainingIgnoreCase(part: String, page: Page): Result<Slice<Product>>
    fun streamByActiveTrue(): Seq<Product, DbError>
    fun countByStockLessThan(n: Int): Result<Int>
    fun existsByCode(code: String): Result<Bool>
    fun deleteByActiveFalseAndCreatedAtBefore(time: Instant): Result<Int>
    fun findByCategoryIn(categories: List<String>): Result<List<ProductSummary>>   // a projection
}

@Derive(Row)
value ProductSummary(id: Int, name: String, price: Decimal)
```

**The name.** A name is a verb, an optional limit, `By`, conditions, and an optional order:

| Part | Forms |
|---|---|
| Verb | `find`, `get`, `read`, `query`, `stream`, `count`, `exists`, `delete` (also `remove`) |
| Limit | `One`, `First`, `FirstN`, `TopN` (N a number), `Distinct`; none means every matching row |
| Condition | a field in UpperCamelCase, then an operator; conditions are joined by `And` and `Or`, and `And` binds tighter |
| Order | `OrderBy` then fields, each with `Asc` (the default) or `Desc`: `OrderByCategoryAscPriceDesc` |

`findAll()`, `countAll()` and `deleteAll()` take no condition. A field of a nested `@Embedded` value is reached with its path, `findByAddressCity` for `address.city`; joins across tables are written with `@Query`.

**Operators.** Each takes the parameters shown, in order, with the field's type unless said otherwise:

| Operator | SQL | Parameters |
|---|---|---|
| none, `Is`, `Equals` | `= ?` | 1 |
| `Not` | `<> ?` | 1 |
| `LessThan`, `LessThanEqual`, `GreaterThan`, `GreaterThanEqual` | `<`, `<=`, `>`, `>=` | 1 |
| `Before`, `After` | `<`, `>` on a time | 1 |
| `Between` | `between ? and ?` | 2 |
| `In`, `NotIn` | `in (...)`, `not in (...)` | 1, a `List` or `Set` of the field's type |
| `Like`, `NotLike` | `like ?`, `not like ?`, the pattern as given | 1 `String` |
| `StartingWith`, `EndingWith`, `Containing`, `NotContaining` | `like` with `%` added and the argument's `%` and `_` escaped | 1 `String` |
| `IsNull`, `IsNotNull` | `is null`, `is not null` | 0, on a nullable field |
| `True`, `False` | `= true`, `= false` | 0, on a `Bool` field |
| `IgnoreCase` after another operator, or `AllIgnoreCase` at the end | compares with `lower(...)` on both sides | none added |

Parameters bind by position to the operators that take them. A parameter may also be named after the field it binds, in any order, when every parameter is named that way.

**The result type** says how many rows are wanted, and is checked against the verb:

| Result | Meaning |
|---|---|
| `Result<T?>` | `find`, `read`, `query`, `findOne`: at most one row; two or more is `Err(NotUnique)`, never a silent first row. `findFirst` takes the first by the order given and never fails for more |
| `Result<T>` | `get`: exactly one row; none is `Err(NotFound)`, two or more `Err(NotUnique)` |
| `Result<List<T>>`, `Result<Set<T>>` | every matching row, limited by `TopN`/`FirstN` |
| `Seq<T, DbError>` | `stream`: rows read as they are consumed, inside the caller's transaction or a read-only one of its own; the one stream type of [28.6](28-collections-and-streams.md#286-sequences-lazy-pull-based-streams), with the database error in its type |
| `Result<Slice<T>>`, `Result<PageOf<T>>` | with a trailing `page: Page` parameter: `Slice` knows whether more follow, `PageOf` also runs the count |
| `Result<Int>` | `count`, and `delete`, which returns the number of rows removed |
| `Result<Bool>` | `exists` |

`T` is the row type, or a projection: any `@Derive(Row)` value whose fields are fields of the row type, by name and type. A projection selects only its columns. A trailing `sort: Sort` parameter adds an order at run time, checked against the row type's fields when the `Sort` is built from field references (`Sort.by(Product::price.desc())`).

**Errors at compile time.** A name that does not parse, a field the row type does not have, a parameter missing or of the wrong type, a result the verb cannot produce, or a `delete` outside a mutating repository is an error that names the part at fault and suggests the nearest field: *`findByCdoe`: `Product` has no field `cdoe`; did you mean `code`?*. When a field's name ends like another (`createdAt` and `createdAtDay`), the longest field that matches wins, and the method can be renamed with `@Query` if neither reading is meant. A name that does not start with a verb is not a query, and a method without `@Query` and without a query name is an error, so a repository never has a method the compiler cannot implement.

**Seeing the SQL.** The derived SQL is part of the program's interface, not hidden: hovering the method in the editor shows it (18.5), `dovy db queries` lists every repository method with its SQL and the plan's indexes when a database is reachable, and `@Query` can always replace a derived method without changing its callers. Derived queries are written at compile time and prepared once per connection, so they cost the same as a written `@Query`.

**Status.** The name parser and the relational kind are implemented for every verb, limit, operator and order above. Parameters are checked against the fields' types, the result type against the verb, and a misspelled field is reported with the nearest one.

- **Paging and sorting:** `Paging<T, K>` with `page`, `pageSorted` and `allSorted`; a trailing `page: Page` or `sort: Sort` on a derived query; `stream` for large results.
- **Documents:** `@Query` on the document kind takes a MongoDB filter in JSON with `:name` parameters, and every field path, operator and parameter is checked at compile time.
- **Shared model:** the `data` package holds `Repository`, `Crud`, `Paging`, `Page`, `Slice` and `Sort` for every kind, and one parser reads derived names for all of them.
- **Not yet:** parameters in any order, and `data.Store` for the kinds over other stores. The document, key-value, vector, graph and time-series kinds come with Dovy-DB's data-model modules.

### Relations and object mapping

Dovy's object mapping maps rows to values, relations to fields and changes to updates, like an ORM. It keeps an ORM's convenience and removes its three classic surprises: a query hidden behind a field read, N+1 queries, and writes nobody asked for.

```kotlin dovy
@Derive(Row)
@Table("customers")
value Customer(
    @Id id: Int,
    name: String,
    @Embedded address: Address,
    @HasMany(by = "customerId") orders: Rel<List<Order>>,
    @HasOne(by = "customerId") profile: Rel<Profile?>,
)

@Derive(Row)
@Table("orders")
value Order(
    @Id id: Int,
    customerId: Int,
    total: Decimal,
    placedAt: Instant,
    @Version version: Int,
    @BelongsTo(by = "customerId") customer: Rel<Customer>,
    @HasMany(by = "orderId", owned = true) lines: Rel<List<OrderLine>>,
)

@Repository
trait CustomerRepo : Crud<Customer, Int> {
    @Load("orders.lines", "profile")
    fun getWithOrdersById(id: Int): Result<Customer>
}

fun invoiceTotal(@Loaded("orders") c: Customer): Decimal =
    c.orders.sumOf { it.total }
```

**Relations.** `@HasMany`, `@HasOne`, `@BelongsTo` and `@ManyToMany(through = "table")` declare a relation by its foreign key; the compiler checks the key against the schema (24.6) and the related type's `@Table`. A relation field has the type `Rel<T>`: the related rows, or nothing loaded yet. `@Embedded` maps a value's fields to columns of the same table, prefixed by the field's name.

**Loading is in the type.** Whether a relation is loaded is known at compile time, as the fact `sql.Loaded` on the value's type (13.6). A value read by a method with `@Load("orders.lines")`, by `repo.load(c, "orders")`, or by a query that names the relation, has a type that records the loaded paths (shown as `Customer[orders.lines, profile]` in messages and the editor). Reading a loaded relation gives the value itself: `c.orders` is a `List<Order>`. `c.orders.value` gives the same rows, with a warning that says to drop `.value`, which `dovy fix` does; a later version refuses it. Reading one that is not loaded is a compile error, never a hidden query: *`orders` is not loaded here: add `@Load("orders")` to `findById`, or call `customers.load(c, "orders")`*. A parameter asks for what it reads with `@Loaded("orders")`, so the requirement shows in the signature and is checked at each call; `c: Customer[sql.Loaded("orders")]` says the same, and a result type may name it too: `Result<Customer[sql.Loaded("orders")]>`. Loading never runs one query per row: each level of a path is one query with `where key in (...)`, so `orders.lines` for 500 customers is three queries, whatever the data. The loaded paths flow through `let`, `if`, `match` and collections like a narrowed nullable type does (2.9), and `copy` keeps them. `load(c, "orders")` reads the orders again: what was loaded below them, their lines, is loaded again only when the path names it, and the other relations of `c` stay. A repository written by hand, such as one that keeps its rows in a list for a test, promises the same: what it gives in place of `insert`, `save`, `load` or a method with `@Load` is tested where the method returns, unless the compiler knows it has the relations, and a row without one stops the program there, naming the method and the relation. Where the row given holds an empty list, nothing tells which relations its rows would have had, so the rows given in its place need all of theirs.

**Writing.** Values are immutable, so a change is a new value: `customers.save(c.copy(name = "Ada"))`. A value read from the database carries a snapshot of the columns it was read with, and `save` updates only the columns that differ, and only when something differs; a value never read (no snapshot) is inserted. A `@Version` field makes the update optimistic: it adds `where version = ?`, increments the field, and returns `Err(Conflict)` when another writer got there first. A relation with `owned = true` is part of its parent's aggregate: `save` inserts, updates and deletes its rows to match the list, and `delete` removes them first. A relation without `owned` is never written through its parent; it is saved by its own repository. The row that `insert` or `save` gives back has the relations of the row it was given, also when the database gave its key. Nothing is flushed at the end of a transaction: what is written is exactly what `save`, `insert`, `update` and `delete` were called with.

**Typed queries.** For queries that a name cannot express, `query<T>()` builds one from lambdas, checked like the rest:

```kotlin dovy
let big = customers.query()
    .filter { it.address.city == city and it.orders.any { o -> o.total > limit } }
    .orderBy { it.name }
    .load("orders")
    .limit(50)
    .list()?
```

The lambdas are not run: the compiler reads them at compile time (13.5) and writes the SQL, turning a relation into a join or an `exists`, so `it.orders.any { ... }` becomes `exists (select 1 from orders ...)`. Only fields, relations, comparisons, `and`, `or`, `not`, arithmetic, string matching, `in`, `any`, `all`, `count` and the values captured from the surrounding code are allowed inside; calling another function is a compile error that names it. Captured values become parameters, never text in the SQL.

**Alternatives.** A closed set of row kinds is an enum (5.8), as in the rest of Dovy: `@Table("payments") @Discriminator("kind") enum Payment { Card(...), Transfer(...), Cash }` maps to one table, with a discriminator column holding the variant's name (or its `@DiscriminatorValue`) and the columns of every variant, nullable where a variant lacks them. A `match` over the loaded rows is exhaustive as usual. A class hierarchy with `@Table` on each class maps to one table per class, joined by the parent's key.

**The schema follows the model.** `dovy db diff` compares the mapped types with the schema built from `migrations/` and writes the next migration file for what changed (a new field, a new relation's key and index, a renamed field when `@Renamed("old")` says so); the build reports a model that the migrations do not match. The SQL of every relation load, `save` and typed query is listed by `dovy db queries` and shown on hover, like derived queries.

**Status.** Relations are implemented for the relational kind.

- **Declaring:** `@HasMany`, `@HasOne`, `@BelongsTo` and `@ManyToMany(through = ...)` on `sql.Rel<T>` fields, checked at compile time; `@Embedded` stores a value's fields as columns.
- **Loading:** `@Load("orders.lines")` on repository methods, or `repo.load(x, path)`; each level is one query. The compiler follows what was loaded, so `c.orders` reads as a `List<Order>` once loaded, and reading a relation that was not loaded is a compile error.
- **Aggregates:** `owned = true` makes related rows part of the parent: saving writes, inserts and deletes them, and deleting the parent deletes them first.
- **Optimistic locking:** `@Version` makes `update` return `Conflict` when the row changed.
- **Typed queries:** `repo.query().filter { it.total > 100 and it.status == Open }.orderBy { it.placedAt }.list()`; the lambdas are translated to SQL at compile time, relations included (`any` and `all` become `exists`), and anything that cannot be translated is a compile error.
- **Not yet:** partial updates, `count` of a relation inside a typed query, and `@BelongsTo` there.

### Versions, timestamps and lifecycle

The object mapping takes the features that every major ORM converged on, each in the form that fits immutable values and code that can be read: nothing happens behind the program's back, and what a write does is written in the type.

```kotlin dovy
@Table("accounts")
@SoftDelete                                       // delete marks the row; reads skip it
value Account(
    @Id(generated = true) id: Int,
    @TenantId tenant: String,                     // every query is scoped to the current tenant
    owner: String,
    balance: Decimal,
    @Version version: Int = 0,                    // optimistic locking
    @CreatedAt createdAt: Instant = Instant(0),   // set once, by `insert`
    @UpdatedAt updatedAt: Instant = Instant(0),   // set by every write
    @CreatedBy createdBy: String? = null,         // the auditor in context
    @UpdatedBy updatedBy: String? = null,
    @DeletedAt deletedAt: Instant? = null,        // when `delete` marked it
) {
    @BeforeWrite
    internal fun normalized(): Account = self.copy(owner = owner.trim())
}
```

**`@Version`: optimistic locking.** A field `@Version` of type `Int` makes every write of the row conditional on the version it was read with, as JPA's `@Version`, Entity Framework's concurrency tokens, Rails' `lock_version`, Ecto's `optimistic_lock` and GORM's `optimisticlock` do:

- `insert` writes the version given (0 by default). `update(x)` adds `where version = ?` with `x`'s version and sets it one higher; when no row matches, it returns `Err(Conflict)` if the row still exists (another writer changed it since it was read) and `Err(NotFound)` if it does not. `save(x)` does the same for a row that exists, and returns the row as written, with its new version, so a value saved twice in a row needs no read in between.
- `remove(x)` deletes the row `x` was read as: `where id = ? and version = ?`, `Err(Conflict)` when it changed since. `delete(id)` stays unconditional, since it has no version to compare.
- Owned rows (`owned = true`) are part of their parent's aggregate, so writing an aggregate bumps the parent's version whatever changed inside it: two writers changing different lines of one order conflict, as an aggregate requires.
- Bulk writes through a typed query (`query().filter { ... }.set { ... }.update()`, below) bump the version of every row they change, so a value read before them is refused afterwards.
- At most one field is `@Version`; it is an `Int`, not the `@Id`, and not inside an `@Embedded` value. Anything else is a compile error naming the field.
- A conflict is an ordinary error value: `@Transactional @Retry(on = ["Conflict"])` retries the whole transaction, re-reading the row, and `test.conflict(db)` in tests (24.10) makes the next writes through the database conflict, so the handling code is tested.

**Timestamps and auditing.** `@CreatedAt` and `@UpdatedAt` on `Instant` fields, as in Spring Data's auditing, Hibernate's `@CreationTimestamp`, Django's `auto_now_add` and `auto_now`, Rails' and Ecto's timestamps and GORM's `CreatedAt`/`UpdatedAt`: `insert` sets both, every update sets `@UpdatedAt` and never writes `@CreatedAt`, and the row returned by `insert` and `save` carries the values written. `@CreatedBy` and `@UpdatedBy` (a `String`, or nullable) take the auditor of the database (`db.asAuditor(user) { ... }`, a context value set for a request, for instance from its authenticated user, 24.5, and seen by the tasks it starts). The time is the clock in context (a `TestClock` in tests), so a test can assert the exact stamps. An `Instant` is written as its nanoseconds since 1970, a whole number, and read from a whole number, from those digits where a text column kept them (SQLite's `text`, a time column of Dovy-DB) and from the text a time column gives back: `2026-12-09 10:15:30.25+00`, a time without an offset, which is UTC, and ISO 8601 (`run/sql_instant_column.dovy`). The `postgres` and `mysql` drivers send that whole number as a time to a parameter the server says is one (PostgreSQL's `timestamptz` and `timestamp`, MySQL's `datetime` and `timestamp`): in UTC, to the microsecond, what is under one dropped, so the column `dovy db diff` proposes holds a time that SQL compares with `now()`. PostgreSQL says the types of a statement's parameters when it describes it, so the first time a statement with a whole number among its parameters runs on a connection, the driver asks for them before it binds: one more round trip, once. MySQL says them when it prepares (8.0.22 and later); MariaDB does not, and there the column of an `Instant` is a `bigint`, which also keeps the nanoseconds everywhere.

**Lifecycle hooks.** An `internal` (or `pub`) method of the row type marked `@BeforeInsert`, `@BeforeUpdate` or `@BeforeWrite` (both) takes no parameter and returns the row to write, `T` or `Result<T>`: the repository writes what it returns, and an `Err` stops the write. They replace JPA's `@PrePersist`/`@PreUpdate`, Rails' `before_save`, GORM's `BeforeSave` and Django's `pre_save` signal, without their mutation: the hook gives a new value, so the caller's value never changes under it. Since values check their constraints when they are made (24.1), a row that breaks one never reaches the database, which is what Ecto's changesets and Rails' validations add to those ORMs. After a write, events are the hook (24.9): a repository whose type is marked `@Events` publishes `Inserted<T>`, `Updated<T>` and `Deleted<T>` after the transaction commits, as Spring Data's `@DomainEvents` and Django's `post_save` do, never inside it.

### Soft deletes, tenants and filters

**Soft delete.** `@SoftDelete` on a type, with one field marked `@DeletedAt` (an `Instant?`), makes `delete`, `deleteAll`, `remove` and derived `delete...By` queries set that field to the current time instead of removing the row, and every read the repository generates (`find`, `get`, `all`, `count`, `exists`, derived queries, relation loads and typed queries) skips the rows that have it, as Hibernate's `@SoftDelete`, GORM's `DeletedAt`, Rails' `discard` and Entity Framework's query filters do. A soft-deleted type's repository also gets `restore(id)`, which clears the mark, `purge(id)`, which removes the row for good, and `allDeleted()`. A relation load skips soft-deleted children, while a parent named by `@BelongsTo` is loaded even once deleted, since the child's row still names it. An `@Query` runs exactly the SQL written, so it sees deleted rows unless its SQL says otherwise.

**Tenants.** A field marked `@TenantId` holds the tenant a row belongs to, as Hibernate's `@TenantId` and Entity Framework's tenant filters do. The tenant comes from the database's context, `db.forTenant(t) { ... }`: `insert` writes it into the row (whatever the value held), and every read, update and delete the repository generates is limited to it, so code cannot read or change another tenant's rows by mistake. A write or read of a tenant-scoped type with no tenant in context is `Err(Driver)` naming `forTenant`, never every tenant's rows. The versions of a row (`history(id)`) and the relations that load a tenant's rows are limited in the same way: another tenant's parent is an error, as a missing one is. A typed bulk `update` cannot set the tenant. In an aggregate (`owned = true`), a row is deleted only when it is the tenant's, its lines included; a line of another parent is not taken over; and below a row that tenants share, saving or deleting it leaves the other tenants' rows. Tests: `run/orm_tenants.dovy`. Like soft deletes, the filter applies to generated SQL; an `@Query` must name the tenant itself, and `dovy db queries` marks the `@Query` methods of a tenant-scoped type that do not.

**Named filters.** `@Filter("active", "status <> 'closed'")` on a type declares a condition every generated read adds, as Entity Framework 10's named query filters and Hibernate's `@Filter`; `db.without("active") { ... }` reads without it, in its fiber and the tasks it starts; typed queries add the condition too, and writes never do. A type has one named filter while annotations do not repeat. The condition is written into the SQL as it is, so checking it against the schema like an `@Query` is still to come.

### Bulk writes, aggregates and keyset pages

**Bulk writes.** A typed query writes every row it selects in one statement, as Entity Framework's `ExecuteUpdate`/`ExecuteDelete`, Django's `update()` and jOOQ's `update` do: `query().filter { it.stock == 0 }.delete()` and `query().filter { it.price > limit }.set { it.price }.to { it.price * 2 }.set { it.active }.to { false }.update()` give the number of rows changed. The column and the value are read by the compiler like `filter`'s: `set` names a field, and `to` gives an expression over the row or a value from outside, a parameter. The filters of the type apply (soft deletes, tenants), `@Version` is bumped and `@UpdatedAt` set, and `delete` on a soft-deleted type marks the rows.

**Aggregates.** `count()` and `exists()` are joined by `sum`, `avg`, `min` and `max` over a column, as Django's `aggregate`, Prisma's `aggregate` and SQLAlchemy's `func` do: `orders.query().filter { it.customerId == id }.sum { it.total }` is `select sum(total) ...`, giving a `Result<f64?>` (null over no rows; `sumInt` and `minInt`/`maxInt` give an `Int?` for whole numbers). Grouping is `groupBy { it.category }.count()` giving `Result<Map<K, Int>>`, and `groupBy { ... }.sum { ... }` a `Map<K, f64>`.

**Keyset pages.** `Page` reads by offset, which grows slower with each page and shifts when rows are added. A typed query ordered by a unique key reads by position instead, as Spring Data's `ScrollPosition`, Prisma's cursors and jOOQ's `seek` do: `query().orderBy { it.id }.after { lastId }.limit(50).list()` adds `where id > ?`, and a `Window<T>` (`scroll(size, after)`) gives the rows with the position of the next window.

### Converters, encrypted columns, history and caching

**Converters.** A field of a type the drivers do not know is stored through a converter, as JPA's `AttributeConverter`, Entity Framework's value converters, SQLAlchemy's `TypeDecorator`, Exposed's column types and Diesel's `ToSql`/`FromSql` do: a type that implements `sql.ColumnType` (`toColumn(): SqlValue` and `static fromColumn(v: SqlValue): Result<Self, DbError>`) is stored as the column `toColumn` gives, and read back by `fromColumn`, wherever the type appears: in a row, in a derived query's parameter, in a typed query. `@AsJson` on a field stores any value `json` can write as JSON text, and `@Separated(",")` a `List<String>` as one text, its items joined. A converter is chosen at compile time from the field's type and annotations, so it costs one call per value.

```kotlin dovy
value Money(cents: Int, currency: String) : sql.ColumnType {
    fun toColumn(): SqlValue = SqlValue.Text("$cents $currency")
    static fun fromColumn(v: SqlValue): Result<Money, DbError> {
        let text: String = sql.fromValue(v, "price")?
        let parts = text.split(" ")
        let cents = parts[0].toInt() ?? return Err(DbError(DbErrorKind.Mapping, "not an amount: $text"))
        return Ok(Money(cents, parts[1]))
    }
}

@Table("people")
value Person(@Id id: Int, price: Money, @AsJson prefs: Prefs, @Separated(";") tags: List<String>)
```

**Encrypted columns.** `@Encrypted` on a `String` field stores it encrypted with AES-256-GCM, as Rails' `encrypts` does: writes seal, reads open, and the column never holds the clear text.

- **Keys:** `sql.encryptWith(key, previous)` at start-up; the first key seals and every key opens, so keys rotate by putting the new one first.
- **Random by default:** equal values are stored differently, so queries on the field are a compile error.
- **Deterministic:** `@Encrypted(deterministic = true)` stores equal values equally, so equality queries work (`findByEmail`, `In`, `it.email == x`); any other comparison is a compile error, since ciphertext cannot answer it.
- Existing plain-text rows are still read, so a column can be encrypted gradually.

**History.** `@History` on a type keeps every version of its rows, as Hibernate Envers' `@Audited` and SQL:2011 system-versioned tables in Entity Framework do: the table `<table>_history` (made by a migration like any table) has the row's columns and `validFrom`, `validTo` and `changedBy`. Every write to the table through the database, whichever method made it (`insert`, `save`, `delete`, derived deletes, typed `update()` and `delete()`, `restore`), closes the open version of each row it touches and, unless the row was deleted, writes its new version with the auditor (`db.asAuditor`), in the same transaction (one of its own outside a transaction). The repository gets `history(id)`, every version of one row as `sql.Version<T>` (`row`, `validFrom`, `validTo`, null while it holds, `changedBy`), and `asOf(time)`, a typed query over the rows as they were at that time, which takes `filter`, `orderBy` and the rest, and refuses `update` and `delete`.

On a database that keeps row versions itself (Dovy-DB, whose driver says so with `keepsVersions()`), `@History` writes no copies and needs no `<table>_history`: the first write or read of the table runs `alter table <table> set history = on`, which makes the engine keep every version of the table's rows through flushes and merges, with each commit's wall-clock time (Dovy-DB's history, products/db/docs/history.md), and `history(id)` and `asOf(time)` read them with `for system_time all`, so they are exact to the commit, and no write the database sees can skip them, even one made by another program. The auditor (`db.asAuditor`) goes with the commit: the repository sets `dovy.changed_by` in the transaction that writes, and the engine keeps it beside the commit's time, so `changedBy` reads as on any database; a write by a program that names no writer has a null `changedBy`.

**Caching.** `@CachedRows(ttl = 5min)` on a type keeps the rows `find`, `get` and `exists` read by key in the database's cache for `ttl`, as Hibernate's second-level cache does, and `@CachedRows(queries = true)` every read of the table alone (Hibernate's query cache). Any write to the table through the database drops what the cache holds of it, and again when the transaction it ran in ends; a read inside a transaction is never cached, so a rolled-back write is never served. A write the database does not see (another program) is seen once `ttl` has passed. `@CachedRows(store = "name")` keeps the rows in the `cache.CacheStore` registered under that name (`cache.useStore`, a Dovy-Cache cluster through `dovycache.cacheStore(client)`), shared by every process of the service: a write moves the table to a new generation in the store, so every process stops reading the rows kept under the old one, which expire. Until a store is registered under the name, the database's own cache is used.

**Read replicas.** `sql.routed(primary, replicas, stickiness = 1s)` is a `Database` that sends reads outside a transaction to a replica, in turn, and `readOnly` transactions (24.6) to one replica from `begin` to `commit`, and everything else to the primary, as Django's database routers, Rails' `connects_to` and Prisma's read replicas do. A read within `stickiness` of a write through the database reads the primary, so a client sees its own writes. A `RequiresNew` or `NotSupported` method called inside a `readOnly` transaction reads from a replica that has no transaction waiting, and when each has one, from its second connection to the primary (`run/replicas_apart.dovy`).

**Composite and natural keys.** `@Id` on an `@Embedded` value makes the key composite, as JPA's `@EmbeddedId` and Diesel's composite keys do: `Crud<T, K>`'s `K` is that value. A relation to or from such a row names, in `by`, an `@Embedded` field of the key's type on the side holding the other's key: `@HasMany(by = "line") notes: Rel<List<LineNote>>` on the line, `@Embedded line: LineKey` on the note. `@NaturalId` marks a unique business key besides the generated one, as Hibernate's `@NaturalId`: the repository gets `getByNaturalId` and `findByNaturalId`, cached with the row when the type is `@CachedRows`.

**Compared with the ORMs it learns from.**

| Feature | Where it comes from | In Dovy |
|---|---|---|
| Optimistic locking | JPA `@Version`, EF concurrency tokens, Rails `lock_version`, Ecto, GORM | `@Version`, `Conflict`, `remove(x)` |
| Pessimistic locking | JPA `LockModeType`, `select for update` | `lock(id, mode)` on `SqlRepository` |
| Auditing | Spring Data `@CreatedDate`..., Hibernate timestamps, Django `auto_now`, Rails timestamps | `@CreatedAt`, `@UpdatedAt`, `@CreatedBy`, `@UpdatedBy` |
| Lifecycle callbacks | JPA `@PrePersist`, Rails callbacks, GORM hooks, Django signals | `@BeforeInsert`, `@BeforeUpdate`, `@BeforeWrite`, events after commit |
| Validation before writing | Ecto changesets, Rails validations, Django `full_clean` | constraints checked when a value is made (24.1) |
| Soft delete | Hibernate `@SoftDelete`, GORM `DeletedAt`, Rails `discard` | `@SoftDelete`, `restore`, `purge` |
| Multi-tenancy | Hibernate `@TenantId`, EF query filters | `@TenantId`, `db.forTenant` |
| Global filters | EF named query filters, Hibernate `@Filter`, Rails `default_scope` | `@Filter`, `without` |
| Bulk update and delete | EF `ExecuteUpdate`, Django `update()`, jOOQ | `query()...set { }.to { }.update()`, `delete()` |
| Aggregates and grouping | Django `aggregate`/`annotate`, Prisma `groupBy` | `sum`, `avg`, `min`, `max`, `groupBy` |
| Keyset pagination | Spring Data `ScrollPosition`, Prisma cursors, jOOQ `seek` | `after`, `scroll`, `Window<T>` |
| Typed query builder | jOOQ, Exposed DSL, SQLAlchemy Core, Diesel, LINQ | lambdas compiled to SQL (`query()`) |
| Compile-time checked SQL | Diesel, sqlx, jOOQ codegen | `@Query` checked against `migrations/` |
| Derived queries | Spring Data | method names, one parser for every store |
| Loading plans, no N+1 | JPA entity graphs, Prisma `include`, Ecto `preload` | `@Load`, `load`, loading in the type |
| Cascades, orphan removal | JPA `cascade`/`orphanRemoval`, Prisma nested writes | `owned = true` |
| Embedded values | JPA `@Embeddable`, EF complex types | `@Embedded` |
| Inheritance | JPA single table / joined | enums with `@Discriminator`, classes |
| Converters | JPA `AttributeConverter`, EF value converters | `sql.ColumnType`, `@AsJson`, `@Separated` |
| Encrypted columns | Rails `encrypts` | `@Encrypted`, deterministic or not |
| History | Hibernate Envers, EF temporal tables | `@History`, `history`, `asOf` |
| Second-level cache | Hibernate L2 cache and query cache | `@CachedRows` on a type |
| Read replicas | Django routers, Rails `connects_to`, Prisma replicas | `sql.routed` |
| Migrations from the model | Django `makemigrations`, EF migrations, Prisma migrate | `dovy db diff` |
| Projections, DTOs | Spring Data projections, MapStruct | projections (above), `@Mapper` (24.11) |
| Lazy loading | Hibernate proxies, EF lazy loading, Django | left out on purpose: a hidden query behind a field read |

**Status.** Implemented for the relational kind, in both compilers:

- **Versioning and auditing:** `@Version`, `@CreatedAt`, `@UpdatedAt`, `@CreatedBy`, `@UpdatedBy`, and the hooks `@BeforeInsert`, `@BeforeUpdate`, `@BeforeWrite`.
- **Soft deletes:** `@SoftDelete` with `@DeletedAt`; deleted rows are skipped by reads and relations, with `restore`, `purge` and `allDeleted`.
- **Multi-tenancy and filters:** `@TenantId` with `db.forTenant`, and `@Filter` with `db.without`.
- **Storage:** converters (`sql.ColumnType`, `@AsJson`, `@Separated`) and `@Encrypted`.
- **History and caching:** `@History` with `history` and `asOf` (on Dovy-DB's row versions), `@CachedRows` in a shared store such as Dovy-Cache, and read/write routing with `sql.routed`.
- **Keys:** composite keys (`@Id @Embedded`), `@NaturalId`.
- **Queries:** bulk `update()` and `delete()` in typed queries, aggregates (`sum`, `avg`, `min`, `max`), `groupBy`, and keyset paging with `scroll(size, after)`.
- **Transactions:** `@Retry(on = ["Conflict"])` on `@Transactional` methods; events published in a transaction wait for its commit.
- **Not yet:** typed `groupBy` keys, owned and many-to-many relations with composite keys, and composite keys under `@CachedRows`.

### Writing your own data layer

Repositories, derived queries and object mapping live in the first-party `sql` package (17.1): released with the toolchain, versioned on its own, and compiled into a program only when it uses them (23.7). They use nothing a third-party package cannot:

- **The same building blocks.** `@Repository`, `@Table`, `@Query` and the name parser are ordinary annotations and compile-time code (chapter 13): reflection over a trait's methods and a type's fields, implementing a trait's bodiless methods, facts for loaded relations (13.6), and compile errors with suggestions. The `sql` package is written with these public features only, and its test suite checks that it uses nothing else. Another ORM, a jOOQ-style query builder or a document mapper is written the same way and is as fast.
- **The same checks.** `sql.schema` is the schema model built from `migrations/` and `sql.check(dialect, schema, text)` the compile-time SQL checker, both callable from compile-time code, so another layer checks its queries against the migrations at build time without its own SQL parser. `sql.Dialect` writes SQL for each database, and drivers implement the public `sql.Driver` trait, so a new database works with every layer.
- **The same tools.** The editor's generated-code view, hover and `dovy db queries` read what any annotation generates; a package lists its queries by implementing `sql.QuerySource`.
- **Layers mix.** The driver, the connection pool and transactions, row mapping, and repositories with object mapping are separate modules: a third-party ORM can use `sql`'s pool and transactions (so `@Transactional` and `db.transaction` cover it) and replace the rest.
- **Names do not clash.** An explicit import hides the prelude's annotation in that file (12.2): after `import myorm.Repository`, `@Repository` is `myorm`'s.

### Transactions

`db.transaction { tx -> ... }` commits when the block returns `Ok` and rolls back on `Err`, on a failure and on cancellation. A transaction is a `Finish` ([9.7](09-errors.md#97-deterministic-cleanup)), so `use tx = db.begin()?` does the same for the rest of a block: `finish()` commits and reports a failed commit as an error, `close()` rolls back. `@Transactional` on a function does the same, and nested calls join the outer transaction. The transaction travels as a context value, so repositories called inside it use it automatically.

Status: `db.transaction { ... }` is implemented in the `sql` package without the `tx` parameter: it commits on `Ok`, rolls back on `Err` and on a failure, which then goes on, and a transaction inside another joins it. The open transaction is the context value `sql.openTransaction` ([11.9](11-concurrency.md#119-context-values)). Not yet: `begin`, and the `tx` parameter.

### `@Transactional`

```kotlin dovy
@Component
class Checkout(orders: OrderRepo, stock: StockRepo, audit: AuditRepo, events: Events) {
    @Transactional(isolation = Isolation.Serializable, timeout = 5s)
    @Retry(times = 3)                                    // retries the whole transaction on a serialization failure
    fun place(cart: Cart): Result<Order> {
        stock.reserve(cart.items)?
        let order = orders.insert(Order.from(cart))?
        record(order)?                                   // its own transaction: kept even if `place` rolls back
        afterCommit { events.publish(OrderPlaced(order.id)) }
        return Ok(order)
    }

    @Transactional(propagation = Propagation.RequiresNew)
    fun record(order: Order): Result<Unit> = audit.insert(AuditEntry.placed(order))

    @Transactional(readOnly = true)
    fun history(customer: Int): Result<List<Order>> = orders.findByCustomerIdOrderByPlacedAtDesc(customer)
}
```

| Parameter | Values | Default |
|---|---|---|
| `propagation` | `Required`: join the current transaction or start one. `RequiresNew`: suspend the current one and run in a new one, committed or rolled back on its own. `Nested`: a savepoint inside the current one, rolled back alone on `Err` (a new transaction when there is none). `Mandatory`: there must be one. `Supports`: join one if there is one. `NotSupported`: run outside, suspending the current one. `Never`: there must be none | `Required` |
| `isolation` | `Default` (the database's), `ReadCommitted`, `RepeatableRead`, `Serializable`; `ReadUncommitted` where the database has it. The transaction has the level asked for or a stronger one, or the call is an error and the method does not run | `Default` |
| `readOnly` | `true` starts a read-only transaction; a write inside it is an error from the database, and a repository method that writes, called inside it, is a compile error when the call is visible. It holds for the method also when it joins a transaction that writes, and for the methods it calls, except those that stand apart, `RequiresNew` and `NotSupported`: they write unless they are `readOnly` themselves (`run/transactional_apart_writes.dovy`) | `false` |
| `timeout` | a `Duration`: past it the transaction is cancelled and rolled back, and the call returns an `Err` of the kind `TimedOut` | none |
| `db` | which database, when the program has more than one (24.4) | the only one |

- **The result decides.** A function returning `Result` commits on `Ok` and rolls back on `Err`, on a failure and on cancellation, so there is no list of exceptions that roll back. A function that does not return `Result` commits unless it fails. `Err` from a `Nested` call rolls back only its savepoint, with the events and the `afterCommit` actions it left, so the caller can handle the error and go on; so do a failure and a cancellation.
- **A method that joined and failed dooms the transaction.** `Required`, `Mandatory` and `Supports` run inside the caller's transaction, so when such a method returns `Err`, fails, is cancelled or runs past its `timeout`, part of its work is in it. The caller may handle the error and go on, but the transaction can then only roll back: its commit is an `Err` that says which error doomed it and keeps that error's kind, so that `@Retry` sees a conflict. Half of a failed method's work is never kept. A method whose failure its caller means to survive is `Nested`. A joined method refused before its body ran (its `isolation`, a missing transaction) did nothing, and dooms nothing.
- **Outside means on a second connection.** `RequiresNew` and `NotSupported` called inside a transaction leave it open on its connection and run on another, which a pool gives or the driver opens; it is given back when the method ends, and the caller's transaction goes on. Such a method does not see what the caller has not committed, and what it commits stays though the caller rolls back; its failure does not touch the caller's transaction. Its events, `afterCommit` and `afterRollback` are its own, those of `NotSupported` at once. The caller cannot go on before the method returns, so no wait in it is without end: when the pool gives no second connection within its `patience` (5 seconds unless the pool says otherwise), when the pool has a `size` of 1, or when the database has one connection only (SQLite in memory), the call is an error, and the method does not run. A row the caller's transaction holds is an error of the kind `Conflict` after the same time. SQLite has one writer at a time: a write there is that error once the caller has written, so on SQLite call such a method first, or use `Nested`. Each caller inside a transaction uses two connections: give the pool more than the callers that may run together.
- **A transaction the database ended is over.** MySQL rolls the whole transaction back at a deadlock, and commits it before a `create table` or another change of the schema, even one that then fails; SQLite rolls it back at `insert or rollback`. A caller that drops that error writes nothing more: every statement after it is the same error, and so is the commit. A commit the database refuses is rolled back, and its error returned. `begin`, `start transaction`, `commit`, `end` and `rollback and chain` given to `db.execute` inside a transaction are errors, whatever comments stand before or in them, and do not reach the database; what a MySQL procedure or a prepared statement commits or begins out of sight ends the transaction: a part that is rolled back alone is a method with `Propagation.Nested`.
- **No proxies, so no self-call trap.** The annotation wraps the function itself (13.6), not a proxy around its class, so it applies to every call: from another component, from the same class (`record(order)` above opens its own transaction), from a lambda, and on a `private` function. In Spring, a call within the same class bypasses the proxy and silently gets no transaction; here that cannot happen.
- **Checked at compile time.** The compiler knows which functions run inside a transaction, the way it tracks parking under a lock (11.6). A call to a `Mandatory` function from code that cannot be inside a transaction is an error, and so is a call to a `Never` function from code that always is. Calling an `@Http` client, sending a message or sleeping inside a transaction is a warning that suggests `afterCommit`, since the transaction holds a connection and locks while it waits. A transaction cannot be passed to another fiber: a `spawn` inside one runs outside it, and a `Mandatory` function called there is an error.
- **The level asked for, or an error.** A database without the level refuses the transaction, and so does a driver that cannot set it: a method that asks for `Serializable` never runs at less. The level is chosen when a transaction begins, so a method that joins one (`Required`, `Nested`, `Mandatory`) needs a transaction known to have its level, and is an error in a weaker one: ask for the level on the method that starts the transaction. `Default` asks for nothing, and joins any. `isolation` and `timeout` on `Supports`, `NotSupported` or `Never`, which start no transaction, are compile errors.
- **A timeout covers the method's body**, from the moment the transaction has begun: the statement running is stopped on the server, and nothing the body did is kept. The commit is not cut short, since its outcome would then be unknown. A body that meets no cancellation point ([11.4](11-concurrency.md#114-cancellation-and-timeouts)) runs to its end and is rolled back then. In a method that joined a transaction, the time running out dooms the whole transaction, as any failure does; `Nested` rolls back its savepoint alone. With `@Retry`, each attempt has the whole `timeout`, and running out of it is retried only when asked (`on = ["TimedOut"]`).
- **However it is called.** A call through a trait, from a default method of the trait, in a subclass or through `super` runs in the transaction too, with its options. An `override` takes its superclass's place, and has the transaction it is marked with: one that is not marked has none, and is a warning when the method it replaces starts or needs one. The annotation goes on the method of the class, which has the database: on a method of a trait it is a compile error.
- **The signature stays.** The method is called as it is written: with values left out, with `T...`, with its type parameters. A parameter cannot be `inout`, since a rollback does not undo a change of the caller's variable: give the new value back in the result.
- **`requires` and `ensures`** ([32.6](32-facts.md)) stay too. A broken `requires` is found before the transaction begins. A broken `ensures` is a failure of the method, so what it wrote is rolled back.
- **Retries are whole.** `@Retry` on a `@Transactional` function retries the whole transaction, a new one each time, when the error `isTransient` (a serialization failure, a deadlock, a lost connection before commit). `@Retry` inside a transaction, on a function it calls, is a compile error, since retrying part of a transaction repeats work the transaction already holds.
- **After the outcome.** `afterCommit { }` and `afterRollback { }` register code to run once the outermost transaction ends that way, outside it; with no transaction, `afterCommit` runs at once. Events (24.9) published inside a transaction are delivered after commit, unless the listener says `@On(phase = Phase.BeforeCommit)`.
- **Tests.** `test.rollback { }` runs a block in a transaction that is always rolled back, so a test leaves the database as it found it (24.10).

Status: `@Transactional` is implemented on methods of a class with a `sql.Database` field: the method's body moves to a private `__tx_<name>` and the method runs it through `Database.run`, so calls from inside the class go through the transaction too. `Required`, `RequiresNew`, `Nested` (a savepoint), `Mandatory`, `Supports`, `NotSupported` and `Never` are honoured, and `readOnly` refuses writes with an error. The database is the first one the class can name, else one that its superclass keeps private (`run/transactional_private_db.dovy`). A function that is not a method, a class with no database and a method not returning `Result<T>` are compile errors. `db.afterCommit { }` and `db.afterRollback { }` run once the outermost transaction ends that way, outside it (`run/transactional_after.dovy`). `isolation` and `timeout` are applied (`run/transactional_isolation.dovy`). PostgreSQL takes the level with `begin` and MySQL just before it. SQLite and the database in memory run every transaction as serializable, unless SQLite was told to read uncommitted rows. Dovy-DB has the three levels from `ReadCommitted` up, and runs `ReadUncommitted` as `ReadCommitted`, as PostgreSQL does. A `Driver` sets the level in its `begin(isolation)`, and one without it starts transactions only at `Default`; its `transactionOpen()` says when the database ended a transaction by itself (`run/transactional_parts.dovy`). A PostgreSQL connection, alone or in a pool, serves the next statement after a timeout, as a MySQL connection of a pool does; a MySQL connection used alone is closed. A statement of SQLite runs to its end. The pools of PostgreSQL and MySQL open a new connection in place of one the server closed: one idle for more than half a second is asked for an answer before it is used, a transaction that could not begin on a closed connection begins on another, and a statement cut off by the closing is an error, since it may have run. Nothing of a transaction ever moves to another connection. `RequiresNew` and `NotSupported` run on a second connection, which a `Driver` gives in its `another()` and takes back in its `letGo()`; one without `another` refuses them inside a transaction (`run/transactional_outside.dovy`). The database in memory has it too: a row that the method and its caller both changed is the `Conflict`. Not yet: `db` (an unknown argument). `@Retry` on a `@Transactional` method retries the whole transaction, a new one each time, when the error `isTransient` (`sql.DbError` is for a conflict, 40001 and 40P01), and joins an outer transaction without retrying (`run/transactional_retry.dovy`); its `maxDelay` is not applied yet.

### Replicating between databases

With one database per service, a table owned by one service is often needed, whole or in part, in the databases of others. Dovy-DB keeps such copies itself: a replication keeps a table of another database equal to the result of a query over this one, whatever that query does (a whole table, some columns, computed columns, a filter, joins of several tables, groups with aggregates), from a backfill at one commit and then after every commit, exactly once and in commit order ([Replicating between databases](../products/db/docs/cross-database-replication.md), under CC BY-NC-ND 4.0 like this chapter).

```sql
create replication customers_for_billing
  to 'postgresql://sync@billing-db:5432/billing'
  into customers (key id)
  as select c.id, c.name, lower(c.email) as email, a.city
     from customers c left join addresses a on a.id = c.address_id
     where c.active
```

- **Results, not events.** For each source commit the replication finds the keys of the result the commit can change (the query restricted to each changed row, before and after the commit), computes those rows at the commit, and writes them, with the deletions of the keys that left the result, to the target. The target receives rows, never increments, so writing a batch twice gives the same table.
- **Exactly once, in order.** The source commit token is written to the target (its `dovy_replication` table) in the same transaction as the rows, and the replication goes on from the target's token after any crash; a slot on the source keeps the log and the row versions after it. After each target commit the target holds the query's result at one source commit, and those commits only move forward.
- **Schema changes** of the tables the query reads stop the replication at their commit, plan the query again, and resync the target (only the rows that differ are written); a result that gains columns adds them to the target (`on_schema_change = 'evolve'`), and a query that no longer runs stops it with state `failed` until `alter replication ... as select ...`.
- **Failures** never lose a row silently: a failure that may pass (a target or link down, a partition) is retried with backoff while the source's slot keeps the commits, up to retention limits after which the replication is `lost` and refreshed; one that cannot pass (a row the target refuses, a computation that fails, a key given twice, a schema change that breaks the query) stops it at that commit (`failed`) until it is fixed and resumed, or, with `on_row_error = 'quarantine'`, sets the row aside in `dovy_replication_rejects` in the same target transaction while the other keys go on. A publication's columns cannot change within a version. A restore of either side heals itself: a target restored from an old backup replays from its token when the source still holds it (slots keep a `restore_margin`) and reconciles otherwise (the whole result at the current commit, rows that differ written, keys it lacks deleted, in one transaction); a source restored from a backup is recognised by its history id, which every restore makes anew, and the copy is reconciled with it, so it never keeps rows its source no longer has.
- **Lag** is a view, `dovy_replications` (state, applied and newest source tokens, commits behind, `lag_ms`, rows written, the slot's retained bytes, the last error), and `Replications.status()` in a program.
- **In a program**, `dovydb_replicate.Replications.start(db)` runs the replications defined in a database's catalog; `Replication(...)` runs one without SQL and takes a `transform` function from each result row to the row written. Targets implement the trait `ReplicationTarget` (read the token held for a replication; write rows, deletions and the token at once): `DatabaseTarget` for a Dovy-DB database in the same program, `SqlTarget` for a Dovy-DB or PostgreSQL server through the `postgres` driver (24.6).

- **Between services, through contracts.** A consumer never sees the owner's schema. The owner publishes a named, versioned, keyed result, and its columns are the contract:

  ```sql
  create or replace publication customers version 1 (key id) to billing, shipping as select ...
  ```

  The consumer subscribes from its own database, selecting from the publication's columns only:

  ```sql
  create subscription s from 'url' publication customers version 1 into t as select ... from customers where ...
  ```

  A subscription may join several publications of one source. `create or replace subscription` replaces a changed definition. `dovy db contracts pull NAME --url URL` writes the owner's contracts package from a running source, and `dovy db contracts check NAME` fails when the source no longer offers a version.
- **Who decides what.** The owner decides who may copy; each consumer decides where its copy goes ([Sharing a table between services](../products/db/docs/sharing-tables-between-services.md)).
  1. The owner's configuration lists the databases it shares with, `[subscribers.<name>]`, each with its password.
  2. `to` on `@Published` names some of them; an unknown name fails the build, suggesting the nearest one.
  3. The consumer's `@Replicated(from = ...)` names the source; its local table is its own business.

  A publication is served only to connections authenticated as one of its roles. Revoking a role ends its stream within a second: its subscription becomes `failed`, its copy stays as it was, and its slot on the owner is dropped. The SQL forms are `grant subscribe on publication ...` and `revoke`. `dovy doc --data` draws every table, publication and copy as one zoomable page.
- **On the wire**, subscriptions use PostgreSQL's logical replication protocol (`START_REPLICATION ... LOGICAL`, `pgoutput` messages, standby status updates carrying the flushed token), so PostgreSQL's own `CREATE SUBSCRIPTION` and Debezium's PostgreSQL connector read Dovy-DB publications: the server answers the catalog queries they send (by their shape, from the publications the role may read; any other query runs as usual), a publication version being the PostgreSQL publication and the relation `public.<name>_v<version>`; a slot exports a snapshot (`dovy-<token>`) that `SET TRANSACTION SNAPSHOT` reads at, and serves the table copy of a subscriber at the slot's snapshot; a commit token is the LSN, and keepalives never claim a position the stream has not reached. For fan-out and replay, a replication can also write a compacted Dovy-Broker topic, one record per changed key, transactionally with its token.
- **Declared on types.** The owner writes `@Published("customers", version = 1, to = ["billing", "shipping"])` on a value: its fields are the columns and `@Id` the key. Its rows are those of its `@Table`, or of `query`, any `select` (joins, filters, computed columns, groups); `query`, like every string argument of these annotations, is a string literal (a `"""` one is dedented as anywhere else), a constant of the package, or `+` of those. The consumer writes `@Replicated(from = "accounts", publication = "customers", version = 1, filter = "...", maxLag = 5s)` on a `@Table` type. The compiler checks the two against each other: every field is a published column with a matching type, and the keys agree. A repository of a replicated type is read-only. Each type gets functions writing its SQL, run at start-up, and `replicationHealth` reports an error while the subscription is not streaming or lags past `maxLag`.
- **Into a topic.** `to 'dovy-broker://host:9092' into topic t` (or `kafka://`; `dovy-stream://`, the broker's name before 0.5.7, is the same) writes the result to a compacted topic, one record per key (the key's columns as JSON, the row as a JSON object, a tombstone for a key that left), each batch one Kafka transaction with the replication's state, kept in the compacted topic `dovy_replication_state`. The target is the package `dovydb_replicate_stream`, given to `Replications.start(db, kinds = streamTargets())`.

Status: replications, restores, quarantine, retention limits, publications to named and authenticated databases with revocation (2026-12-17), `dovy doc --data`, publications and subscriptions over `pgoutput` (Dovy-DB subscribers, joins of publications, PostgreSQL 16's own `CREATE SUBSCRIPTION`, Debezium's PostgreSQL connector), the Dovy-Broker target, `@Replicated`/`@Published` with their compile-time checks, replaced subscriptions and health, and `dovy db contracts pull` run (2026-12-16).

## 24.7 Caching, scheduling and resilience

```kotlin dovy
@Cached(ttl = 10min, size = 10_000)
fun exchangeRate(from: Currency, to: Currency): Result<Decimal> = ratesApi.get(from, to)

@Every(5min)
fun refreshCatalog() { ... }

@Cron("0 3 * * *", zone = "Europe/Paris")
fun nightlyReport() { ... }

@Retry(times = 3, delay = 200ms, backoff = 2.0)
@Timeout(2s)
@CircuitBreaker(failures = 5, reset = 30s)
fun charge(payment: Payment): Result<Receipt> = gateway.charge(payment, idempotencyKey = payment.id)
```

| Annotation | Effect |
|---|---|
| `@Cached(ttl, size, store)` | Keeps results per argument tuple. The arguments must implement `Hash`. Only `Ok` results of a `Result` are kept. Safe from every fiber. `cache.invalidate(exchangeRate)` clears it, in the process and in every shared store registered, for every process that uses it. With `store`, the results go to the external store registered under that name (`cache.useStore`), such as a Dovy-Cache cluster shared by every instance |
| `@Every(d)`, `@Cron(expr, zone)` | Runs a function of a component on a schedule, under the application's supervisor. A run that would overlap the previous one is skipped and logged |
| `@Retry(times, delay, backoff, on)` | Retries a function returning `Result` when the error reports `isTransient`, or with `on = ["Conflict", ...]` when its `kindName` is one of those named (an error type names its kinds by overriding `kindName`; the standard library's errors name the variant of their `kind` field); other errors return at once (`run/retry_on.dovy`). A retry repeats the call, so the function must be idempotent: a timeout does not mean the first attempt failed. Calls that change state elsewhere pass an idempotency key, as `charge` does above. |
| `@Timeout(d)` | Cancels the call after `d` and returns `Err(TimedOut)` |
| `@CircuitBreaker(failures, reset)` | After `failures` consecutive errors, returns `Err(CircuitOpen)` without calling, until `reset` has passed |
| `@RateLimit(n, per)` | Waits, or returns `Err(RateLimited)`, past `n` calls per period |

Each annotation is also a function in the `resilience`, `cache` and `schedule` modules, for use inside a body: `retry(times = 3) { gateway.charge(p) }`.

**Status.**

- **`resilience`:** `retry`, `withTimeout`, the circuit `Breaker`, `RateLimiter` and `Bulkhead`, all safe to share between fibers.
- **`schedule`:** `CronExpression` and a `Scheduler` for `every`, `after` and `cron` jobs, which skips overlapping runs and logs failures.
- **`cache`:** `Cache` with a size bound and a time to live, `getOrLoad` (each key loaded once at a time) and `memoize`.
- **Annotations:** `@Cached`, `@Retry`, `@Timeout`, `@CircuitBreaker` and `@RateLimit` on functions and methods, nesting in the order written; `@Every` and `@Cron` register jobs for `schedule.scheduled()`.
- **Shared caches:** `@Cached(store = "name")` keeps results in a registered `cache.CacheStore` such as Dovy-Cache, and `cache.invalidate(f)` clears them in every process sharing the store.
- **Not yet:** `@Every` and `@Cron` on methods, stores named in `dovy.toml`, and scheduled jobs started by the application's supervisor.

### Background jobs

A job is work a service wants done later, once, whatever crashes. Dovy-Flow, the `dovyflow` package, runs such work from a queue kept where the data is, so a service needs no second system for it:

```kotlin dovy
import dovy.db.{Database, DbError}
import dovy.db.flow
import dovy.flow
import dovy.flow.{Job}

@Derive(Json)
value Mail(to: String, subject: String)

@Job(queue = "mail", attempts = 8)
fun sendMail(mail: Mail): Result<Unit> = smtp.send(mail)

fun placeOrder(db: Database, order: Order): Result<Unit, DbError> = db.transact { tx ->
    orders.insert(tx, order)?
    dovydb_flow.enqueue(tx, Mail(order.email, "Your order"), sendMail)?
    Ok(Unit)
}

fun main() {
    dovyflow.Workers(dovydb_flow.backend(db), concurrency = 64).run()
}
```

- **A library, not a language feature.** `@Job` is an annotation of the package, written with a `Registry` and `target.reference` (13.6). It records the function under its qualified name; its arguments travel as JSON, so a program in another language can add a job too. A `@Job` function takes one argument and returns `Result<Unit>`: anything else does not compile.
- **One API, two kinds of queue.** The backend is a value. With Dovy-DB a job is added in the caller's transaction and exists only if it commits. With Dovy-Cache it does not depend on the database, and is as durable as the cache is. Workers and handlers do not change.
- **At least once, never twice at a time.** A worker holds a job by a lease it renews while the handler runs. A worker that dies stops renewing, and the job goes to another. Each claim has a fence, larger than the one before: the end of a job is refused under an older one, and so are the writes a handler makes under `dovyflow.fence()` (`fencing`, 29.4). The lease says how fast a dead process is noticed, not how long a job may take; `limit` does that.
- **Failures.** A failed job runs again after a delay that doubles, with jitter; after `attempts` tries it is kept as a dead job, with its last error, until someone retries or removes it.
- **Later and regularly.** `after` and `at` delay a job; a job that also has a schedule (`every`, `cron` on `Workers`) is added once per tick, however many processes run.
- **Fibers, not connections.** One fiber per queue claims jobs in batches and hands them to worker fibers in the process; none holds a connection or a transaction while a handler runs.

**Status:** written in Dovy, in `products/flow/flow`, with its backends `products/db/flow` (one database and a cluster) and `products/cache/flow` (Dovy-Cache, one node and a cluster). In 0.5 they were named `jobs`, `dovydb_jobs` and `dovycache_jobs`; these names go on and give the same types.

The engine features under it are Dovy-DB's own: rows that expire, waits woken by a commit, queue storage without bloat, and counters without a hot row ([Queues, expiry and counters](../products/db/docs/queues-expiry-counters.md)).

### Flows

A flow is work in several steps that wait for each other, with a history of what was done. It is the other half of the `dovyflow` package:

```kotlin dovy
import dovy.flow.{Flow, Flows}

fun sales(): Flow {
    let flow = Flow("sales", cron = "0 3 * * *", zone = "Europe/Paris")
    let orders = flow.step("orders") { run -> download(run.since, run.at) }
    let total = flow.step("total", after = [orders]) { run -> Ok(run.result(orders).sum()) }
    flow.step("mail", after = [total]) { run -> mail(run.result(total)) }
    return flow
}

Flows(db, [sales()]).run()
```

- **A graph the compiler checks.** `after` takes steps, not names, and a step exists only once it is made, so a flow has no cycle and no misspelt name. `run.result(step)` has the type that the step returned.
- **Any SQL database.** The state is in tables of a `sql.Database`: PostgreSQL, MySQL, SQLite or Dovy-DB. A change of a run first writes the run's own row, so two processes that end two of its steps do it one after the other, and each step is started once.
- **At least once, and exactly once in the same database.** A step is held under a lease and a fence, as a job is. `run.commit(db) { }` puts what the step writes and its end in one transaction.
- **A run has a date.** `run.since` and `run.at` are ticks of the schedule and never the clock's time, so a run for a past date, or a second one, covers the same period. `backfill` gives past ticks their runs.
- **An event starts one run.** `onFiles`, `onRows`, `onRunOf` and `on` look for events at an interval. How far they looked is kept in the transaction that adds the runs, under the lock of the flow's row, so a crash neither loses an event nor starts it twice. For a message, `start` takes a key and refuses a second run with it.
- **A step may be a person or a program.** `approval` keeps its question in the run's row and holds no worker while it waits; its result is an `Answer`. `program` gives a process JSON on its input and reads its last line as the result, typed like any other.
- **A run keeps its graph.** It goes on with the steps it started with after a new version is deployed; `restart` takes the graph of the new one.

**Status:** written in Dovy, in `products/flow/flow`, with web pages in `products/flow/flow-web` ([guide](../products/flow/flow/docs/flows.md)). `products/db/flow-check` runs it on the four databases while its processes are killed, and its machines cut off, at random.

### Batch jobs

The `batch` package does long work over many items in chunks, each a transaction that also records how far the step got:

```kotlin dovy
import dovy.batch

let report = batch.Job("import-customers", db, params = "2026-12.csv")
    .chunks("load",
        read = batch.lines("2026-12.csv"),
        process = { line -> parseCustomer(line) },
        write = { customers -> saveAll(customers) },
        size = 500, skipLimit = 20)
    .task("totals") { refreshTotals() }
    .run()?
```

- **Restart.** A run is known by the job's name and its `params`. One that failed, was stopped (`stopWhen`) or lost its machine goes on from its last chunk at the next `run`; steps that are done are not run again. What a chunk writes to the job's database is written exactly once, since the chunk and its record commit together. A run that is done is refused, unless `again = true`.
- **Reading.** A reader is a function from where the last page ended to the next page, so a restart does not read from the start again: `lines` of a file, `rows` of a query by a growing key, `items` of a list, or your own. `keep` leaves items out.
- **Errors.** An error that says it may pass (`isTransient`) is tried again, `retries` times. An item that still fails is skipped, up to `skipLimit` in the step and only for the errors `skips` accepts, and kept with its error (`job.skipped()`). When a chunk cannot be written, each of its items is tried alone and rolled back, to find which to skip.
- **One process at a time.** The runner renews a lease with each chunk. Another process takes the run over once the lease has passed, and a chunk of the one that lost it is rolled back.

Status: written in Dovy, in `src/packages/batch`, over any `sql.Database`: run on Dovy-DB, SQLite, PostgreSQL 17 and MySQL 8.4.

### The transactional outbox

A message to another system must be sent if, and only if, the change it speaks of is committed. The `outbox` package saves it in the same transaction, and a relay sends it after:

```kotlin dovy
import dovy.outbox

db.transaction {
    orders.insert(order)?
    outbox.add(db, "orders", OrderPlaced(order.id), key = order.id)
}?

outbox.Relay(relayDb, send = { m -> broker.send(m.topic, m.key, m.payload) }).run()
```

- **At least once.** A relay that stops between sending and recording it sends again, under the same `id`, by which the receiver knows it.
- **In order for each key.** A message that fails is tried again after a delay that doubles, and holds back the later ones of its topic and key, and no others. With `attempts`, one that keeps failing is given up (`outbox.dead`, `outbox.revive`) and those behind it go on.
- **One relay at a time** sends, whatever number of processes have one; another takes over when it stops.

Work for the program itself is a background job (above); the outbox is for systems outside it.

Status: written in Dovy, in `src/packages/outbox`, over any `sql.Database`: run on Dovy-DB, SQLite, PostgreSQL 17 and MySQL 8.4.

### Keys and values in a SQL database

The `kv` package gives the operations of a key-value store over any `sql.Database`, for a program that has a database and does not want a second store:

```kotlin dovy
import dovy.kv

let carts = kv.KeyValues<Cart>(db, "carts")
carts.put("ada", cart, ttl = 30min)?
carts.compareAndSet("ada", cart, bigger)?
let users = carts.scan("user:", limit = 50)?
```

- **In the caller's transaction.** A value is kept or undone with the rows changed beside it.
- **Expiry on read.** An expired key is missing for every operation from the instant it ends; `kv.purge` frees the rows.
- **One order everywhere.** Keys are compared byte by byte in each database, so case matters and `scan` gives the same pages. A prefix is a range of the primary key.
- **Compared as JSON.** `compareAndSet` compares the encoded value, so a type whose encoding changed is not equal to what was kept.

Status: written in Dovy, in `src/packages/kv`: run on the in-memory database, SQLite, a Dovy-DB server, PostgreSQL 17 and MySQL 8.4. The `KeyValueRepository` trait of 24.6, with derived queries, is not built on it yet.

### Vectors, places, graphs and time series in a SQL database

Four packages give Dovy-DB's other models over any `sql.Database`, in the caller's transaction, with ordinary tables and no extension of the server:

| Package | Keeps | Finds | How |
|---|---|---|---|
| `vector` | `Vectors<T>(db, space, dims, metric)` | `nearest(to, k, among)` by squared Euclidean distance, cosine or dot product | Exact: measured in SQL on PostgreSQL, in the program elsewhere |
| `geo` | `Places<T>(db, space)` | `within`, `nearest`, `inBox`, `inPolygon`, on a sphere | Each point has the number of its cell, indexed; a search reads at most 32 ranges of cells, then measures |
| `graph` | `Graph<N, E>(db, space)` | `edges`, `neighbours`, `reachable`, `shortestPath`, by direction and edge type | One query for each step from the start and 500 nodes; no node is met twice, so cycles end |
| `timeseries` | `TimeSeries(db, space)` | `range`, `latest`, `aggregate` by buckets of time, `downsample`, `dropBefore` | One value for an instant; buckets counted from 1970 in UTC |

They differ from Dovy-DB's own models where the server matters: no approximate vector index, one edge of a type between two nodes, no patterns, and no rollups kept by themselves.

Status: written in Dovy, in `src/packages/`: run on the in-memory database, SQLite, a Dovy-DB server, PostgreSQL 17 and MySQL 8.4. On Dovy-DB, whose SQL takes no query inside `from`, `aggregate` folds the points in the program. **Not yet:** an index through `pgvector` where the server has it, and the repository traits of 24.6 over these packages.

## 24.8 Observability

| Annotation | Effect |
|---|---|
| `@Timed` | Records the duration of each call in a histogram named after the function |
| `@Counted` | Counts calls, split by `Ok` and `Err` |
| `@Traced` | Opens a span per call. `@Traced(fields = ["id"])` records chosen arguments. `@Hidden` arguments are never recorded |

- Each package logs under its own name. Levels are set by `DOVY_LOG`, such as `DOVY_LOG=info,orders=debug`, or in configuration, and can be changed at run time through the diagnostics endpoint ([chapter 20](20-debugging.md)).
- The message parameter of the logging functions is `lazy` ([chapter 3](03-bindings-and-functions.md#lazy-parameters)), so `log.debug("state: ${expensive()}")` costs nothing when debug logging is off.
- `Server(metrics = true)` serves metrics at `/metrics` in the Prometheus format, the runtime's own metrics (memory, cycle collector, fibers, scheduler, process) included ([20.10](20-debugging.md#2010-runtime-metrics-and-monitoring)). Traces and metrics export through OpenTelemetry.

**Status:** the `log`, `metrics` and `trace` packages are written in Dovy under `src/std/` (`run/observability.dovy`): loggers with levels from `DOVY_LOG`, fields, lazy messages and text or JSON lines; counters, gauges, histograms, summaries and native histograms rendered in the Prometheus, OpenMetrics and protobuf formats, with `timed` and `counted`; spans with fields, children and `traceparent`, a span opened inside another, in the same fiber or a task started there, being its child; fields added to every record logged inside `log.withFields`, in that fiber and its tasks; and `@Timed`, `@Counted` and `@Traced` (with `fields`, never recording a `@Hidden` parameter) on free functions and methods (`run/wrapping.dovy`, `run/wrapping_methods.dovy`). `Server(metrics = true)` serves `/metrics` with the runtime's counters under Prometheus' `process_*` names and `dovy_*` names, which `metrics.runtime()` adds to any registry (`run/runtime_metrics.dovy`; a Grafana dashboard and alert rules in `tools/monitoring/`). Not yet: the diagnostics endpoint.

## 24.9 Events

```kotlin dovy
value OrderPlaced(orderId: OrderId, total: Money)

@On(OrderPlaced)
fun sendConfirmation(event: OrderPlaced, mailer: any Mailer) { ... }

events.publish(OrderPlaced(order.id, order.total))
```

- `@On(T)` registers a handler at compile time. Its other parameters are injected as in 24.4.
- `publish` runs each handler on its own fiber in the current scope and returns at once. `publishAndWait` returns when every handler has finished, with the first error if any failed.
- Inside a database transaction, `publish` holds the event until the outermost transaction commits and drops it if it rolls back ([24.6](#transactional)); `@On(phase = ...)` chooses another moment, and `publishNow` delivers at once.
- Events stay inside the process. Messaging between services uses a broker client from the standard library or a package.

**Status.** The `events` package has `Topic<T>` with `subscribe`, `publish` and `publishAndWait`, each handler on its own fiber.

- `@On` registers a function for events of its parameter's type; `events.publish(event)` reaches it.
- An event published inside a database transaction is delivered after the outermost transaction commits, in order, and never if it rolls back; `publishNow` delivers at once.
- `@On(phase = ...)` chooses when: `BeforeCommit` (inside the transaction; a failure rolls it back), `AfterCommit` (the default), `AfterRollback` or `AfterCompletion`.
- **Not yet:** handler parameters injected as in 24.4.

## 24.10 Testing these features

- `TestClient(wire<TodoApi>(with = [...]))` sends requests to controllers in process, with no network, and returns typed responses ([chapter 19](19-testing.md)).
- `test.database()` provides an empty database with the migrations applied, the test's own (an in-memory one for now).
- `test.conflict(db)` makes the next write through `db` fail with a conflict, so the handling code is tested.
- `test.clock` drives `@Every`, `@Cron`, `@Cached` expiry, `@Timeout` and `@Retry` delays, so none of them makes a test wait.

## 24.11 Mapping between types

Copying a row into the value an API returns, a form into a command, or one service's message into another's is code that nobody wants to write and everybody gets wrong when a field is added. Java has MapStruct for it; Dovy has `@Mapper`, written and checked at compile time like a repository, so a mapping costs what the hand-written copy costs and a field left unmapped is a compile error.

```kotlin dovy
@Mapper
trait OrderMapper {
    @Map("customerName = customer.name", "lineCount = countLines()")   // a path into the source; a method of the mapper
    @Ignore("note")                                                     // the target's default
    fun toDto(o: Order): OrderDto

    fun toLine(l: OrderLine): LineDto                    // used for every `OrderLine` met above

    fun countLines(o: Order): Int = o.lines.count

    @InverseOf("toDto")
    fun fromDto(d: OrderDto): OrderDraft

    fun applied(patch: OrderPatch, @Target o: Order): Order    // a copy of `o` with the fields of `patch`
}

let mapper = OrderMapperImpl()
let dto = mapper.toDto(order)
```

- **Each field of the target** (the result type, a value or class with a header) gets, in this order: the source path a rule of `@Map` names (`"customerName = customer.name"`); the result of the mapper's method a rule names (`"lineCount = countLines()"`), called with the method's sources; or the source's field of the same name. `@Map` takes up to eight rules, and `@Ignore` up to eight fields. With several source parameters, a path starts with the parameter's name (`"by = stamp.by"`), and a name found in two sources is an error that asks for a rule. A field none of these gives is a compile error naming it and the nearest source field, unless `@Ignore("field")` leaves it to its default (and `@Ignore` on a field without a default is an error).
- **Types are converted by the mapper's own methods.** When the source and target fields have the same type, or the target is the nullable of the source, the value is copied. Otherwise the mapper's method from the one to the other is called (a method of one parameter, of the source's type, returning the target's), and lists and sets (`List<OrderLine>` to `List<LineDto>`, `Set<Tag>` to `List<TagDto>` and back) and nullables (`Customer?` to `CustomerDto?`) are mapped element by element through it. Nested values are mapped this way, at any depth. An enum is mapped to another by variant name (`Status.Shipped` to `StatusDto.Shipped`), and every variant of the source must have one of the same name without fields in the target, or the mapping is a compile error naming it; an enum maps to a `String` by its name. Anything else is a compile error that says which method to add.
- **Updating.** A parameter marked `@Target` is the value to update: the result is its `copy(...)` with every field that the other sources give, and the fields they do not have are kept, so a partial form updates a row without writing the others (MapStruct's `@MappingTarget`, for immutable values).
- **Inverse.** `@InverseOf("toDto")` maps back with the renames of `toDto` turned around; a rule whose path goes into a nested value (`customerName = customer.name`) is not reversible, and is an error when the inverse's result has that field (`customer`), to fix with a rule of its own.
- **Strictness.** By default a source field no target field uses is allowed; `@Mapper(strict = true)` makes it an error too, unless `@IgnoreSource("field")` says it is left out on purpose, so a field added to an entity cannot be forgotten in its DTO.
- **No reflection at run time, no framework.** The generated class `OrderMapperImpl` is plain Dovy, shown in the editor's generated-code view, with one constructor call per mapped value. A mapper is a component (24.4): `wire` provides it, and its methods may be `@Transactional` or call repositories, since they are ordinary methods.

Status (2026-12-16): implemented in both compilers: `@Mapper` traits with `@Map` rules (paths and methods), `@Ignore`, fields by name, several sources, conversion through the mapper's methods for values, lists, sets and nullables, enums by variant name and to `String`, `@Target` updates, `@InverseOf` and `strict` with `@IgnoreSource`, with the errors above (`run/mappers.dovy`, `errors/mappers.dovy`). The generated `<Trait>Impl` is a `@Component`, so `wire` provides it wherever the trait is asked for (`run/mappers_wire.dovy`, 2026-12-17). It takes no constructor parameters: a repository a mapping needs is passed to the method that uses it.

## 24.12 Security

Spring Security is the part of Spring that every service ends up using and few people enjoy configuring: a chain of filters assembled at run time, rules written as strings, and a missing rule that fails open. Dovy keeps what it does (who is calling, what they may do, and the web's defences) and moves the decisions to compile time. It is in the standard library, in the `security` package, next to `http` and `sql`, because a controller, a repository and a scheduled job all ask the same question: who is this, and may they?

```kotlin dovy
import dovy.security.{Principal, Auth, Public, Allow}

@Controller("/orders")
@Auth                                   // every route needs a signed-in caller
shared class OrderApi(orders: OrderRepo) {
    @Get("/{id}")
    @Allow(owner = "order.customerId")  // the caller owns the order, or is an admin (below)
    fun find(id: Int): Order? { orders.find(id) }

    @Post("/{id}/refund")
    @Auth(role = "support")
    fun refund(id: Int, by: Principal): Receipt {
        audit("refund", id, by.id)
        ...
    }

    @Get("/stats")
    @Public                             // the one route that opts out, visibly
    fun stats(): Stats { ... }
}
```

```toml
# config/app.toml, or a file it imports (24.3)
[security]
authentication = ["session", "bearer"]
admin-role = "admin"                    # passes every role check

[security.bearer]
issuer = "https://login.example.com"   # OpenID Connect: keys and rotation from its discovery document
audience = "orders-api"

[security.session]
store = "sessions"                      # registered with `cache.useStore`: Dovy-Cache, Redis; or "memory"
idle = "30min"
```

### Who is calling

| Way in | Configured as | Gives |
|---|---|---|
| Sessions after a form or API login | `"session"` | A session cookie with a random id (`HttpOnly`, `Secure`, `SameSite=Lax`), its id changed at login; the session itself in the configured store, so any instance serves it |
| Bearer tokens | `"bearer"` | JWT checked against the issuer's keys (fetched, cached and rotated), `exp`, `nbf`, `aud`, `iss` and clock skew; opaque tokens through introspection (RFC 7662) |
| Signing in with another provider | `[security.oidc.google]` and so on | OAuth 2.1 with PKCE and OpenID Connect login: the redirect, the callback, the state and nonce checks, the user's claims mapped to a `Principal` |
| API keys | `"apikey"` | Keys stored as hashes, with a prefix to find them, scopes and an expiry; `dovy security key new` |
| Passkeys | In code, `Passkeys` | WebAuthn registration and sign-in, as the second factor or on its own |
| One-time codes | In code, `SecondFactor` | TOTP (RFC 6238) as a second factor, with recovery codes |
| Mutual TLS | `"mtls"` | The client certificate's subject or SAN as the principal, for services calling services |
| HTTP Basic | In code, `PasswordSignIn.basic` | For tools and tests; refused unless the program says that callers use HTTPS, or the request is for this machine |

- **The principal is a context value** (11.9). Authentication binds it for the request, so `Principal.current()` works in any function the handler calls, in the tasks it starts, and in remote tasks, which carry it to their node signed. A handler may also take `by: Principal` (never null under `@Auth`) or `by: Principal?`.
- **Your own users.** `PasswordSignIn(find, store)` checks a password against the program's own table, `find(login)` giving the `Account`; `Passwords` hashes with PBKDF2-HMAC-SHA-256 at 600,000 iterations, reads bcrypt's hashes, and says which are to be made again. Argon2id takes its place as the default once `crypto` has it (17.8).
- **Login defences are on by default:** attempts limited per account and per address, a constant-time answer whether or not the account exists, sessions ended on password change, and `security.events` (signed in, failed, locked, token refused) for auditing and metrics.
- **Outgoing calls.** A typed client (24.5) marked `@Auth(clientCredentials = "billing")` gets and refreshes its own token; `@Auth(relay = true)` forwards the caller's.

### What they may do

- **`@Auth`, `@Auth(role = ...)`, `@Auth(scope = ...)`, `@Public`** go on a controller, a route, a `@Component` method or a whole component, as wrapping annotations (13.6). They are not limited to HTTP: a service method, a scheduled job and a repository method are checked the same way, against the principal in context.
- **Fail closed.** In a program that imports `security`, a route with none of these, directly or from its class, is a compile error that names it, so a new endpoint cannot be public by accident. `@Public` is the explicit opt-out, and `dovy explain security` lists every route with its rule.
- **Rules are code, not strings.** `@Allow(rule)` takes a function or a short expression checked by the compiler against the method's parameters and the principal: `@Allow(owner = "order.customerId")` compares a field of the value the method returns or receives with `principal.id`; `@Allow(rule = "canRefund")` calls `fun canRefund(p: Principal, id: Int): Bool`, giving it the parameters of the route by name. A misspelt field or parameter does not compile, where `@PreAuthorize("#order.custId == ...")` fails at run time.
- **Object-level checks in repositories.** `@Owned(by = "customerId")` on a table type makes every repository query of that type filter by the principal (as `@TenantId` does for tenants, 24.6), unless the call is inside `security.asSystem { ... }`, which is logged.
- **Roles and permissions.** Roles may imply others (`[security.roles] admin = ["support", "billing"]`); `@Auth(permission = "orders:refund")` reads permissions mapped from roles or token scopes.
- **Denied is 401 or 403** with a Problem Details body (RFC 9457) that says which, never why in detail; the reason goes to the log and to `security.events`.

### The web's defences

On by default for every `Server` in a program that imports `security`, each with a setting to change it:

| Defence | Default |
|---|---|
| CSRF | Requests that change state from another site's page refused, by `Sec-Fetch-Site` or `Origin`; no token in forms |
| CORS | No other origin; `@Cors` or `[security.cors]` to allow some |
| Security headers | `Strict-Transport-Security`, `Content-Security-Policy` with a per-response nonce, `X-Content-Type-Options`, `Referrer-Policy`, `frame-ancestors 'none'` |
| HTTPS | HTTP redirected to HTTPS outside `dev`; cookies `Secure` |
| Request limits | Body size, header size and JSON depth limits, already on in `http`; rate limits per principal with `@RateLimit` |

### Testing

`test` blocks sign in without a provider: `asUser("ana", roles = ["support"]) { ... }` binds a principal in context; `routerAs(security, app, principal)` does it for HTTP tests. `everyRoute(security, app)` calls every route as nobody and as someone with no role, and fails on one that lets them in where its rule says 401 or 403.

### In the language, and in packages

The `security` package is in the standard library: sessions, bearer tokens, OAuth 2.1 and OpenID Connect, API keys, passkeys, TOTP, mutual TLS, the rules, the web defences and the test helpers. LDAP, Active Directory, SAML 2.0 and Kerberos are registry packages (`security_ldap`, `security_saml`, `security_kerberos`, in `src/packages/`), because few programs need them and each brings a large protocol. An authorization server, Spring Authorization Server's job of issuing tokens to other applications, is not part of Dovy: use an identity provider.

### Coming from Spring Security

| Spring Security | Dovy |
|---|---|
| `SecurityFilterChain` bean, `authorizeHttpRequests` | `@Auth`, `@Public` and the `[security]` table of the configuration; checked at compile time |
| `@PreAuthorize("hasRole('ADMIN')")`, `@Secured`, `@RolesAllowed` | `@Auth(role = "admin")` |
| `@PreAuthorize("#id == principal.id")`, `@PostAuthorize` | `@Allow(owner = ...)`, `@Allow(rule = "...")` |
| `SecurityContextHolder` (a thread-local) | `Principal.current()`, a context value that follows tasks |
| `UserDetailsService`, `PasswordEncoder` | `PasswordSignIn` with your `find(login)`, `Passwords` |
| `oauth2Login`, `oauth2ResourceServer` | `[security.oidc.*]`, `"bearer"` |
| Spring Session | `[security.session] store` |
| `@WithMockUser` | `asUser(...)` |

**Status:** designed on 21 December 2026 (roadmap 7.5). The rules on routes are implemented, in both compilers (`run/security_routes.dovy`, `run/security_methods.dovy`, `errors/security_routes.dovy`): `@Auth`, `@Allow` and `@Public`, `Principal`, `Security(...).protect(app)`, `security.Routes`, `actingAs` and `asNobody`. What they do exactly:

- `Security(authenticators, adminRole, impliedRoles, permissions, onEvent)` is built in code. Its authenticators are asked in order, and the first that knows the caller or refuses its credential decides. A credential that is refused answers 401 on every route, public ones too; a request with none is nobody's.
- The rule is checked by the code generated for the route, before its path or body is read, so no way of writing a path goes around it. A route's own annotation replaces its class's, and `@Allow` adds to it. The controller's `/openapi.json` takes the class's rule, or needs a signed-in caller.
- `@Allow(owner = ...)` on what a route returns is for `@Get` only, since the route has run by then. An owner that is null or empty is nobody's. A caller who is not the owner gets 403, and a value that does not exist 404.
- The administrator's role, none unless `adminRole` names one, passes role and ownership checks. It does not pass a scope or a permission, which also limit an administrator's token.
- `protect` fails on a route with no rule, and a server returns an error rather than serve routes with rules that nothing protects.
- On a function that is not a route, `@Auth` returns `Err(Denied)` when the result holds `any Error`, and fails otherwise. On a class it wraps the `pub` methods, `@Public` leaving one out.

Bearer tokens are implemented too (`run/security_jwt.dovy`, `run/security_bearer.dovy`): `bearer(JwtVerifier(issuer, audience, algorithm, keys, skew))`.

- The algorithm is one, the verifier's. A token must name the same one, and be at most 16 KB, in strict base64 without padding, with no member written twice and no `crit`. The keys its header offers (`jwk`, `jku`, `x5u`) are never used.
- `iss`, `aud`, `sub` and `exp` are required; `nbf` and `iat` are checked when present. `skew` is a minute, and at most five. A token bound to a key (`cnf`) is refused, since possession is not checked.
- `KeySource.of(keys)` is fixed, `KeySource.at(url)` a key set, `KeySource.discover(issuer)` an OpenID Connect issuer's. Fetched keys serve 15 minutes (`refresh`), a day more when the issuer does not answer (`stale`), with at most one fetch in 30 seconds (`pause`). A published secret, an RSA key under 2048 bits or a key for another use is left out. A token that names no key is accepted only when there is one.
- An `Authenticator` that cannot decide answers `Unavailable`, which is 503.
- `JwtSigner` signs a program's own tokens and those of its tests.

Sessions are implemented (`run/security_sessions.dovy`): `Sessions(store, idle, absolute, sameSite, secure, name)`, with `signIn`, `signOut`, `signOutEverywhere` and `authenticator()`.

- The store is a `cache.CacheStore`: `memorySessions()`, or `sharedSessions(name)` for one registered with `cache.useStore`. Its keys are hashes of the cookie's value, 32 random bytes. The time a session was last used is kept apart from it, so a request that crosses `signOut` cannot bring it back.
- `signIn` always makes a new id and ends the session that the request came with. The cookie is `__Host-session`, `HttpOnly`, `Secure`, `SameSite=Lax`, `Path=/`. Two session cookies with different values are none.
- A cookie of no session is nobody's, not refused, so public pages still open once a session has ended.

The defences of the web are on in every `protect` (`run/security_defences.dovy`, `run/security_live.dovy`), set by `Defences(crossSite, cors, headers)`.

- A request that changes something, or opens a WebSocket, is refused when `Sec-Fetch-Site`, or `Origin` in browsers without it, says another origin; a sibling subdomain is one. This holds without a cookie too, which covers signing in. A request that says neither is refused only when what identified its caller is sent by browsers of themselves (`Authenticator.ambient`).
- CORS allows nothing by default. An allowed origin may change something with cookies only when `credentials` is set, which refuses `*`, and never by submitting a form.
- The headers are added to every response that does not set them, refusals included. The policy allows no inline script or style without the response's nonce, `cspNonce()`.

API keys and one-time codes are implemented (`run/security_apikeys.dovy`, `run/security_totp.dovy`).

- `ApiKeys(find, prefix, header)` makes keys `prefix_id_secret` with 256 random bits. The program stores an `ApiKeyRecord`: the hash of the secret, the owner, scopes, roles and an end. One SHA-256 is enough for a secret nobody chose. A key is read from its header only, never from the address, and has no roles unless given them.
- `Totp(issuer, digits, period, hash)` is RFC 6238 with SHA-1 by default, which authenticator apps know. `accepts` allows one period before and after.
- `SecondFactor(totp, store, attempts, lockout)` lets a code serve once and stops looking after `attempts` wrong ones. An attempt is counted before its code is looked at, and one person's checks take turns.
- `RecoveryCodes.create()` makes ten codes of 80 random bits, stored as hashes, each serving once.

OpenID Connect login is implemented (`run/security_login.dovy`): `OidcLogin(issuer, clientId, secret, redirect, store)`, whose `begin` sends the browser away and whose `finish` gives a `SignedInAt`.

- It uses the authorization code with PKCE (`S256`), a `state`, a `nonce`, and a cookie that ties the answer to the browser that began. What `begin` kept is removed before the code is exchanged, so it serves once.
- The `id_token` is checked as a bearer token is, with the client's id as its audience, then its `nonce` and `azp`. An `iss` in the answer (RFC 9207) must be the provider's.
- A person's id is the issuer and the subject together. The path to go back to is followed only within the site.

Passkeys are implemented (`run/security_passkeys.dovy`): `Passkeys(domain, name, store, origins)` with `offer`, `register`, `challenge` and `verify`, over the JSON that browsers read and write.

- ES256, EdDSA and RS256. The person must be recognised by the device, not only present. A challenge serves once, for the use and the person it was given for.
- The public key is the one the browser gives in standard form, and no attestation is asked for, so the model of the device is not known. A passkey whose counter does not go up is refused.

The helpers for tests are implemented (`run/security_testing.dovy`): `asUser`, `routerAs` for requests over HTTP, and `everyRoute(security, app, open)`.

Token introspection is implemented (`run/security_introspection.dovy`): `introspected(Introspection(url, clientId, secret, audience, remember))`. Only an answer that lets the caller in is kept, for 30 seconds by default and five minutes at most, under a hash of the token. An issuer that does not answer gives 503.

Mutual TLS is implemented (`run/security_mutual_tls.dovy`): `TlsServerConfig(clients = ...)` names the authorities, and `mutualTls(who, browsers)` turns `Request.clientCertificate` into the caller.

- It is TLS 1.3, over HTTP/1.1 and HTTP/2. HTTP/3 refuses to start with `clients` rather than serve without the check.
- A client with no certificate, or one that is expired, for a server, of another authority or whose key it does not hold, is disconnected before its request is read. Revocation is not checked: use certificates that last hours or days.
- The caller's id is the certificate's first URI, else its first DNS name, never its subject. With `browsers`, a request that changes something must also say it comes from this site.

`@Owned` is implemented in both compilers (`run/security_owned.dovy`, `errors/security_owned.dovy`), for the repositories of `sql`:

- Every generated query, page, count, delete, version (`@History`) and typed query of the type has the condition, and so does a relation that loads it. A parent that is somebody else's is an error, as a missing one is.
- A row is inserted or updated only when its owner is the caller. Giving one away needs `asSystem`, in a typed bulk `update` too.
- A row that belongs to an owned row (`owned = true`) cannot be taken from another parent by saving it under one's own. Below a row that several callers share, only the caller's own rows are replaced or deleted with it.
- Without a caller each method answers `Err(Denied)`; a typed query answers a `DbError` with the same words. No role passes, `adminRole` neither.
- `security.asSystem(why) { ... }` lifts the condition, keeps the caller, and is logged each time. `actingAs` inside it puts the condition back.
- Refused at compile time: a field that is missing, encrypted, or neither a `String` nor an `Int`; `@CachedRows` on the type; a method that streams rows; a document repository.
- An `@Query` method answers inside `asSystem` only, since nothing says that its SQL keeps to the caller's rows. SQL given to the database directly is not checked.

Signing in with a password is implemented (`run/security_passwords.dovy`): `PasswordSignIn(find, store, attempts, lockout, passwords)`, whose `check` gives `Accepted`, `Wrong` or `Locked`, and whose `basic` is HTTP Basic.

- An attempt is counted before its password is looked at, by login name, whether the account exists or not; checks of one name take turns. An unknown name costs the same hash as a known one with PBKDF2.
- A password of more than 1,024 bytes is wrong, not cut.

Settings are implemented (`run/security_settings.dovy`), in the package `security.settings`: `settings.load(more, sources)` reads `[security]` into `SecuritySettings` and gives `Secured(security, sessions, logins, settings)`.

- `authentication` names the ways in, in order: `session`, `bearer`, `introspection`, `mtls`, and those given in `more` by their `Authenticator.name`. A name that is none of them, a way in given and not named, and a missing issuer, audience or store are errors of `load`, all reported at once.
- `[security.roles]`, `[security.permissions]`, `[security.cors]`, `trusted-origins`, `[security.headers]`, `[security.oidc.<name>]` and `[security.nodes]` set the rest. The defences cannot be turned off there.

`dovy explain security FILE` lists the routes of the controllers of the program, in both compilers, each with the annotations that decide and whether they are the class's. Routes made in code (`security.Routes`) are not in it: `everyRoute` lists those of a running router. `dovy security key new --owner ID [--prefix WORD] [--scope S]... [--role R]... [--days N]` prints an API key and its record.

The caller goes to other nodes with remote tasks (29.4) once `carryPrincipal(key, lasts)` has run on both (`run/security_carried.dovy`).

- It is signed with HMAC-SHA-256 and holds for an hour by default, a day at most, however many nodes it crosses. The signature is checked once, as the task arrives. One that is missing, altered, late or of another key gives a task that nobody signed in for.
- `asSystem` does not travel, and neither does `onEvent`: events on the other node go to its log.
- The links of a cluster are not encrypted, so who can read them can send a caller again until it expires.

Not in the package: Argon2id and scrypt, which `crypto` does not have; client certificates over HTTP/3 and TLS 1.2, and their revocation.

**LDAP, SAML and Kerberos**, each a package that refuses whatever it does not know:

- `security_ldap` (RFC 4511): `LdapSignIn` looks up the entry whose `login` attribute was typed, as the program's own account (`reader`) or as nobody, then binds as that entry with the password. `check` gives `Accepted`, `Wrong`, `Locked` or `Unavailable`, and `basic` is HTTP Basic as an `Authenticator`. Zero or several entries, an entry without a single `id`, and a password the server says must be changed do not sign in. A password goes over TLS or StartTLS only, or to this machine; an empty one is never sent. A `Filter` is a value encoded in BER, so there is no filter text to inject into, and `dnOf` escapes names. Wrong passwords are counted by the entry's name. Groups become roles only through `roles`. Referrals and aliases are not followed.
- `security_saml` (SAML 2.0, Web Browser SSO): `SamlLogin.begin` sends the browser by HTTP-Redirect and `finish` reads the posted answer, once, in the browser that asked; an answer nobody asked for is refused. The signature must be a child of the assertion or of the response, name its parent and cover it whole; the element read is the element verified, and nothing is looked up by ID. Exclusive canonicalization, SHA-2 with RSA (2048 bits at least) or ECDSA, and the keys of the metadata only: a certificate in the message is not looked at. Its XML reader refuses document types, comments, instructions and CDATA. The issuer, audience, recipient, destination, request, times and version are all required. Encrypted assertions are read with AES-GCM and RSA-OAEP, and must be signed all the same.
- `security_kerberos` (RFC 4559): `KerberosSignIn.negotiate` is HTTP Negotiate as an `Authenticator`; `check` also gives the server's proof to send back. The token is read in Dovy first: Kerberos must be the first mechanism offered and come with its ticket, for this service, by AES; NTLM, RC4, DES and user-to-user tickets are refused, and so is a keytab holding an old key for the service. MIT Kerberos (GSS-API) then opens the ticket. A client of another realm is refused unless `realms` names it, and a request serves once.
- Each has its own tests with hostile answers, run by `src/compiler-rs/dovy_cli/tests/security_packages.rs` under both compilers, and a live test in `live/run.sh`, against OpenLDAP, against a provider made with pysaml2 and xmlsec1, and against two MIT realms, in containers.
- Left out: LDAP client certificates and SASL; SAML single logout and the artifact binding; Kerberos channel bindings and delegation.


---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

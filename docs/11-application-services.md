# Application services

Services need the same things again and again: configuration, wiring, validation, serialization, logs and metrics, retries, scheduled jobs, events and caches. In Dovy they are part of the standard library, generated at compile time from your types and annotations, with no reflection at run time and no framework to start. Every complete program on this page is part of the compiler's test suite.

## Serialization: JSON, YAML, TOML, XML, CSV

`json.encode(value)` and `json.decode<T>(text)` work on any value type, with code the compiler writes for that type. Annotations rename fields (`@Name`, `@Naming(Snake)`), leave them out (`@Skip`) or refuse unknown fields (`@Strict`), and errors give the path of what is wrong. `yaml`, `toml`, `xml` and `csv` read the same annotations.

```kotlin dovy preview
import dovy.format.json

@Naming(Snake)
value Line(pub productName: String, pub unitPrice: f64, pub qty: i32 = 1)

let text = json.encode(Line("pen", 1.5, 2))     // {"product_name":"pen","unit_price":1.5,"qty":2}
let back = json.decode<Line>(text)              // Ok(Line(productName=pen, unitPrice=1.5, qty=2))
let doc = json.parse(text)                      // a JsonValue, for documents of any shape
```

A field can also be left out of some formats, or in one direction only:

```kotlin dovy
import dovy.format.json

value User(
    name: String,
    @Skip(on = Encode) password: String,            // read at sign-up, never sent back
    @Skip(on = Decode) role: String = "guest",      // sent to the client, never taken from it
    @Skip(Format.Json) riskScore: Int = 0,          // in the other formats only
    @SkipNull nickname: String? = null,             // left out rather than written as null
)

fun main() {
    let user = json.decode<User>("{\"name\":\"ada\",\"password\":\"s3\",\"role\":\"admin\"}")
    print(user)
    print(json.encode(User("ada", "s3", "admin", 7)))
    print(json.decode<User>("{\"name\":\"ada\"}"))
}
```

```text
Ok(User(name=ada, password=s3, role=guest, riskScore=0, nickname=null))
{"name":"ada","role":"admin"}
Err($.password: missing)
```

`@SkipNull` on the type is for all its fields. A `PATCH` of such a value keeps the fields the client does not see, and OpenAPI describes them as `writeOnly` and `readOnly`.

Between programs, on disk or on Kafka, a compact format is several times smaller. Name it in `@Derive`, and the compiler checks at the type that every field can be written in it:

```kotlin dovy
import dovy.format.avro
import dovy.encoding.binary
import dovy.format.json

@Derive(Json, Binary, Avro)
value Line(sku: String, qty: Int)

@Derive(Json, Binary, Avro)
value Order(id: String, lines: List<Line>, paid: Bool)

fun main() {
    let order = Order("A-7", [Line("pen", 2), Line("ink", 1)], true)
    print("json ${json.encode(order).byteCount}, binary ${binary.encode(order).count}, avro ${avro.encode(order).count} bytes")
    print(binary.decode<Order>(binary.encode(order)))
    print(binary.decode<Order>(Bytes.of([1, 2, 3])))
    print(avro.schemaOf<Line>().json())
}
```

```text
json 78, binary 16, avro 17 bytes
Ok(Order(id=A-7, lines=[Line(sku=pen, qty=2), Line(sku=ink, qty=1)], paid=true))
Err(BinaryError(reason=a length of 3 is more than the data left))
{"name":"Line","type":"record","fields":[{"name":"sku","type":"string"},{"name":"qty","type":"long"}]}
```

`encoding.binary` is the smallest, for two Dovy programs; Avro is for data pipelines, with its schema. Data that is cut or damaged gives an `Err`, never a failure of the program. `binary.encodeWire` and Avro also accept data written by an older or a newer version of the type.

Protocol Buffers is for services in other languages. `proto.schemaOf<T>()` writes the `.proto` file they compile, and `@Id` fixes each field's number, so that the type can change without breaking them:

```kotlin dovy
import dovy.encoding.binary.{Id}
import dovy.format.proto

enum Status { Open, Paid }

@Derive(Json, Proto)
value Order(@Id(1) id: String, @Id(2) lines: List<Line>, @Id(3) status: Status, @Id(4) note: String? = null)

@Derive(Json, Proto)
value Line(@Id(1) sku: String, @Id(2) qty: Int)

fun main() {
    let order = Order("A-7", [Line("pen", 2)], Status.Paid)
    let data = proto.encode(order)
    print("${data.count} bytes")
    print(proto.decode<Order>(data))
    print(proto.schemaOf<Order>("shop.v1"))
}
```

```text
16 bytes
Ok(Order(id=A-7, lines=[Line(sku=pen, qty=2)], status=Paid, note=null))
syntax = "proto3";

package shop.v1;

message Order {
  string id = 1;
  repeated Line lines = 2;
  Status status = 3;
  optional string note = 4;
}

message Line {
  string sku = 1;
  int64 qty = 2;
}

enum Status {
  STATUS_OPEN = 0;
  STATUS_PAID = 1;
}

```

When another team owns the schema, start from its file instead: `import proto "shop.proto" as shop` ([Web services](10-web-services.md)).

A controller speaks every format its types derive. It answers in the one the request's `Accept` asks for, and reads a `@Body` in the one of `Content-Type`; JSON is the default. `@Produces(Format.Csv)` on a route fixes the format. In your own code, `encoding` takes the format as a value:

```kotlin dovy
import dovy.encoding
import dovy.http.{Headers, Request}
import dovy.web

@Derive(Json, Csv, Avro)
value Sale(day: String, amount: Int)

@Controller("/sales")
shared class Sales() {
    @Get
    fun all(): List<Sale> = [Sale("monday", 40), Sale("tuesday", 25)]
}

fun main() {
    let router = Sales().router()
    for accept in ["application/json", "text/csv", "avro/binary"] {
        let r = router.handle(Request("GET", "/sales", headers = Headers().with("Accept", accept)))
        print("${r.header("Content-Type") ?? ""}: ${r.body.count} bytes")
    }
    print(encoding.formats<List<Sale>>().map { it.name })
    print(encoding.encode(Sale("monday", 40), Format.Xml))
}
```

```text
application/json: 60 bytes
text/csv: 35 bytes
avro/binary: 19 bytes
[Json, Csv, Avro]
Err(EncodingError(reason=a `Sale` is not written in Xml: name the format in its `@Derive`))
```

A format that the type does not derive is an `Err` here, a 415 for a body, and a compile error with `@Produces`.

Dates, durations, decimals and UUIDs are written as text, and read from it: `"2026-12-25"`, `"PT1H30M"`, `"12.5"`. A type of your own is too with `@EncodedAs(String)`, when it has `show()` and a public static `parse`:

```kotlin dovy
import dovy.format.json
import dovy.time.{Date}

@EncodedAs(String)
value Sku(shelf: String, number: Int) {
    fun show(): String = "$shelf-$number"

    pub static fun parse(text: String): Sku? {
        let parts = text.split("-")
        if parts.count != 2 {
            return null
        }
        return Sku(parts[0], parts[1].toInt() ?? return null)
    }
}

value Delivery(sku: Sku, on: Date, within: Duration)

fun main() {
    let text = json.encode(Delivery(Sku("A", 7), Date(2026, 12, 25), Duration(5400000000000)))
    print(text)
    print(json.decode<Delivery>(text))
    print(json.decode<Delivery>("""{"sku": "A7", "on": "2026-12-25", "within": "PT2H"}"""))
}
```

```text
{"sku":"A-7","on":"2026-12-25","within":"PT1H30M"}
Ok(Delivery(sku=A-7, on=2026-12-25, within=PT1H30M))
Err($.sku: `A7` is not a `Sku`)
```

When the text is not enough, a type has a `Codec<T>` of its own, which writes and reads it in every format. `@Codec` names it on the type, or on one field, for every format or for one:

```kotlin dovy
import dovy.format.avro
import dovy.encoding.codec.{Codec, CodecError, Reader, Writer, Shape}
import dovy.format.json

value MoneyCodec() : Codec<Money> {
    fun encode(x: Money, out: Writer) = out.text("${x.cents} ${x.currency}")

    fun decode(input: Reader): Result<Money, CodecError> {
        let text = input.text()?
        let parts = text.split(" ")
        if parts.count != 2 {
            return Err(input.error("`$text` is not an amount and a currency"))
        }
        return Ok(Money(parts[0].toInt() ?? return Err(input.error("`${parts[0]}` is not a number")), parts[1]))
    }
}

@Codec(MoneyCodec)
value Money(cents: Int, currency: String)

// Seconds in the program, milliseconds in JSON.
value MillisCodec() : Codec<Int> {
    override fun shape(): Shape = Shape.Int

    fun encode(x: Int, out: Writer) = out.int(x * 1000)

    fun decode(input: Reader): Result<Int, CodecError> = Ok(input.int()? / 1000)
}

// An annotation of your own that is a codec, with its settings.
annotation Hidden(keep: Int = 4) on Field : Codec<String> {
    fun encode(x: String, out: Writer) = out.text("*".repeat(x.byteCount - keep) + x.drop(x.byteCount - keep))

    fun decode(input: Reader): Result<String, CodecError> = input.text()
}

// And one that says whether a field is written.
annotation Internal on Field : FieldRule {
    fun include(format: Format, direction: Direction): Bool = format == Format.Avro
}

@Derive(Json, Avro)
value Invoice(
    total: Money,
    @Codec(MillisCodec, format = Format.Json) within: Int,
    @Hidden(keep = 2) card: String,
    @Internal risk: Int = 0,
)

fun main() {
    let text = json.encode(Invoice(Money(1250, "EUR"), 60, "4111", 3))
    print(text)
    print(json.decode<Invoice>(text))
    print(json.decode<Invoice>(text.replace("1250 EUR", "free")))
    print(avro.schemaOf<Invoice>().json())
}
```

```text
{"total":"1250 EUR","within":60000,"card":"**11"}
Ok(Invoice(total=Money(cents=1250, currency=EUR), within=60, card=**11, risk=0))
Err($.total: `free` is not an amount and a currency)
{"name":"Invoice","type":"record","fields":[{"name":"total","type":"string"},{"name":"within","type":"long"},{"name":"card","type":"string"},{"name":"risk","type":"long"}]}
```

`shape` says what a codec writes, a text unless it is overridden: the schemas come from it, and the compact formats read by it. `Shape.Record` and `Shape.List` describe a codec that writes with `beginRecord` and `beginList`. Annotations used together get one name with a composed annotation: `annotation Secret = [Skip(on = Encode), Name("pwd")]`.

The whole round trip, with renamed and skipped fields, defaults and nulls, a strict type refusing an unknown field, the path of what is missing or wrong, and a document of any shape:

```kotlin dovy
import dovy.format.json
import dovy.format.json.{JsonValue}

enum Status {
    Open
    Shipped
}

// One field: written as that field.
value OrderId(id: Int)

@Naming(Snake)
value Line(pub productName: String, pub unitPrice: f64, pub qty: i32 = 1)

@Derive(Json)
value Order(
    pub id: OrderId,
    @Name("customer") pub customerId: Int,
    pub lines: List<Line>,
    pub status: Status,
    pub note: String? = null,
    @Skip pub cachedTotal: Int = 0,
    pub tags: Map<String, Int> = Map(),
    secret: String = "",
) {
    pub get code: String = secret
}

@Strict
@Naming(Kebab)
class Settings(pub maxSize: Int, pub initial: Char, pub ratio: f64?, pub flags: Set<String>)

fun main() {
    let order = Order(
        OrderId(7),
        42,
        [Line("pen \"blue\"", 1.5, 2), Line("ink\n", 3.25)],
        Status.Shipped,
        tags = ["rush": 1],
        secret = "s3",
    )
    let text = json.encode(order)
    print(text)
    let back = json.decode<Order>(text)
    print(back)
    print(back.ok()?.code ?? "none")
    print(json.encode(order.lines[0], pretty = true))

    // Defaults, nulls, and what is missing or wrong, with its path.
    print(json.decode<Order>("{\"id\": 1, \"customer\": 2, \"lines\": [], \"status\": \"Open\"}"))
    print(json.decode<Order>("{\"id\": 1, \"lines\": [], \"status\": \"Open\"}"))
    print(json.decode<Order>("{\"id\": 1, \"customer\": 2, \"lines\": [{\"product_name\": \"x\", \"unit_price\": \"cheap\"}], \"status\": \"Open\"}"))
    print(json.decode<Order>("{\"id\": 1, \"customer\": 2, \"lines\": [], \"status\": \"Lost\"}"))
    print(json.decode<Line>("{\"product_name\": \"x\", \"unit_price\": 1, \"qty\": 3000000000}"))

    let settings = Settings(10, 'é', null, Set())
    print(json.encode(settings))
    let s = json.decode<Settings>("{\"max-size\": 3, \"initial\": \"z\", \"ratio\": 0.5, \"flags\": [\"a\", \"a\"]}")
    print("${s.ok()?.maxSize} ${s.ok()?.initial} ${s.ok()?.ratio} ${s.ok()?.flags?.count}")
    print(json.decode<Settings>("{\"max-size\": 3, \"initial\": \"z\", \"ratio\": null, \"flags\": [], \"extra\": 1}"))

    // Collections and primitives on their own.
    print(json.decode<List<Int?>>("[1, null, 3]"))
    print(json.decode<Map<String, List<Bool>>>("{\"a\": [true], \"b\": []}"))
    print(json.encode([1.0 / 0.0, 0.5, -2.0]))
    print(json.encode("tab\tquote\" é \u{1F600}"))

    // Documents of any shape.
    let doc = json.parse("{\"a\": [1, 2.5e1, \"x\\u00e9\\ud83d\\ude00\"], \"b\": {\"c\": null}, \"d\": true}")
    print(doc)
    let tree = doc.ok() ?? JsonValue.Null
    print(tree.get("a")?.at(2))
    print(tree.get("b")?.get("c")?.isNull)
    print(tree.get("zz"))
    print(tree.pretty())
    print(json.toJson(OrderId(3)))
    for bad in ["[1, 2,", "{\"a\" 1}", "\"\\q\"", "01", "[1] x", "\"\\ud800\""] {
        match json.parse(bad) {
            Ok(v) -> print("parsed $v")
            Err(e) -> print(e.message)
        }
    }
}
```

```text
{"id":7,"customer":42,"lines":[{"product_name":"pen \"blue\"","unit_price":1.5,"qty":2},{"product_name":"ink\n","unit_price":3.25,"qty":1}],"status":"Shipped","note":null,"tags":{"rush":1},"secret":"s3"}
Ok(Order(id=OrderId(id=7), customerId=42, lines=[Line(productName=pen "blue", unitPrice=1.5, qty=2), Line(productName=ink
, unitPrice=3.25, qty=1)], status=Shipped, note=null, cachedTotal=0, tags=[rush: 1], secret=s3))
s3
{
  "product_name": "pen \"blue\"",
  "unit_price": 1.5,
  "qty": 2
}
Ok(Order(id=OrderId(id=1), customerId=2, lines=[], status=Open, note=null, cachedTotal=0, tags=[:], secret=))
Err($.customer: missing)
Err($.lines[0].unit_price: expected a number, found a string)
Err($.status: `Lost` is not a `Status`)
Err($.qty: 3000000000 is out of range: from -2147483648 to 2147483647)
{"max-size":10,"initial":"é","ratio":null,"flags":[]}
3 z 0.5 1
Err($.extra: `Settings` has no such field)
Ok([1, null, 3])
Ok([a: [true], b: []])
[null,0.5,-2]
"tab\tquote\" é 😀"
Ok({"a":[1,25,"xé😀"],"b":{"c":null},"d":true})
"xé😀"
true
null
{
  "a": [
    1,
    25,
    "xé😀"
  ],
  "b": {
    "c": null
  },
  "d": true
}
3
line 1, column 7: the document ends where a value is expected
line 1, column 6: expected `:` after the member name
line 1, column 4: unknown escape in a string
line 1, column 3: a number does not start with 0
line 1, column 5: unexpected text after the document
line 1, column 8: a high surrogate must be followed by a low one
```

## Validation

Constraints are annotations on fields: `@Length`, `@Range`, `@NotBlank`, `@Pattern`, `@Email`, `@Url` and the others [below](#every-constraint). A value always meets its constraints: they are checked wherever one is made or changed. In code, a broken constraint is a bug, and the constructor [fails](#constraints-hold-for-the-life-of-a-value). For input that may be wrong, `SignUp.checked(...)` takes the same arguments and returns every violation with its path, and every decoder (JSON, CSV, XML, config, HTTP bodies) gives an error instead of the value.

```kotlin dovy
import dovy.format.csv
import dovy.format.json
import dovy.validation
import dovy.format.xml

value Address(@NotBlank pub city: String, @Pattern("[0-9]{5}") pub zip: String)

value SignUp(
    @Length(3..30) @Pattern("[a-z0-9_]+") pub username: String,
    @Email pub email: String,
    @Range(13..130) pub age: Int,
    @Length(min = 12) @Hidden pub password: String,
    @Length(max = 2) pub tags: List<String> = [],
    @Url pub site: String? = null,
    @Range(min = 0) pub score: f64 = 0.0,
    pub addresses: List<Address> = [],
)

value Pair(@Range(1..2) pub a: Int?, @Length(max = 1) pub b: Map<String, Int>)

fun main() {
    let good = SignUp("ada_l", "ada@example.org", 36, "correct horse battery", ["a"], "https://ada.dev")
    print(validation.validate(good))
    let bad = SignUp.checked("A!", "nope@", 7, "short", ["a", "b", "c"], "ftp://x", -1.5, [Address("Nice", "06000")])
    match bad {
        Ok(_) -> print("ok?")
        Err(e) -> {
            for v in e.violations {
                print(v)
            }
        }
    }
    print(json.decode<SignUp>("{\"username\":\"bob\",\"email\":\"b@x.io\",\"age\":200,\"password\":\"0123456789abc\"}"))
    print(json.decode<SignUp>("{\"username\":\"bob\",\"email\":\"b@x.io\",\"age\":20,\"password\":\"0123456789abc\",\"tags\":[\"a\",\"b\",\"c\"],\"addresses\":[{\"city\":\"\",\"zip\":\"1\"}]}"))
    print(csv.decode<Address>("city,zip\nParis,75001\nLyon,690"))
    print(xml.decode<Address>("<Address><city>Nice</city><zip>x</zip></Address>"))
    print(Pair.checked(null, ["k": 1, "j": 2]))
    print("${validation.isEmail("a@b.c")} ${validation.isEmail("a@b")} ${validation.isUrl("http://x.y/z")} ${validation.isUrl("https://")}")
}
```

```text
Ok(())
username: length must be at least 3
username: must match `[a-z0-9_]+`
email: must be an email address
age: must be at least 13
password: length must be at least 12
tags: length must be at most 2
site: must be a URL
score: must be at least 0
Err($.age: must be at most 130)
Err($.tags: length must be at most 2; $.addresses[0].city: must not be blank; $.addresses[0].zip: must match `[0-9]{5}`)
Err(line 3, `zip`: must match `[0-9]{5}`)
Err(/Address/zip: must match `[0-9]{5}`)
Err(b: length must be at most 1)
true false true false
```

### Every constraint

| Annotation | On | Checks |
|---|---|---|
| `@Range(1..10)`, `@Range(min = 1)`, `@Range(max = 10)` | Numbers, `Decimal`, `Duration` | Between two bounds, both included |
| `@Positive`, `@NonNegative`, `@Negative` | Numbers, `Decimal`, `Duration` | Above zero, zero or above, below zero |
| `@Digits(4, fraction = 2)` | Integers, `Decimal` | At most so many digits before the decimal point and after it |
| `@Length(3..30)`, `@Length(min = 3)`, `@Length(max = 30)` | Strings, collections, maps | Number of characters or elements |
| `@NotEmpty` | Strings, collections, maps | At least one character, element or entry |
| `@NotBlank` | Strings | Something other than whitespace |
| `@Pattern("regex")` | Strings | The whole string matches |
| `@Email`, `@Url` | Strings | A well-formed address (`http` and `https` only) |
| `@Uuid`, `@Hostname`, `@IpAddress` | Strings | A well-formed identifier, host name, IPv4 or IPv6 address |
| `@OneOf("eur", "usd")` | Strings, numbers | One of the constants |
| `@Distinct` | Lists | No two elements equal |
| `@Past`, `@PastOrPresent`, `@Future`, `@FutureOrPresent` | Dates and times | Compared with the clock when the check runs |

A constraint on a `T?` field applies only when there is a value. The bounds of `@Range` are written in the type of the field: `0.5..1.5` for an `f64`, `0.01..99.99` for a `Decimal`, `1s..5min` for a `Duration`.

```kotlin dovy
import dovy.math.{Decimal}
import dovy.time.{Date}

value Product(
    @Uuid pub id: String,
    @NotEmpty @Distinct pub tags: List<String>,
    @OneOf("eur", "usd") pub currency: String,
    @Range(0.01..9999.99) @Digits(4, fraction = 2) pub price: Decimal,
    @NonNegative pub stock: Int,
    @Positive pub weight: f64,
    @Range(1h..30d) pub delivery: Duration,
    @PastOrPresent pub added: Date,
    @Hostname pub shop: String,
    @IpAddress pub origin: String? = null,
)

fun euros(text: String): Decimal = Decimal.parse(text) ?? fail("not a number: $text")

fun main() {
    let id = "0b8f4a2e-5c1d-4e6f-9a7b-3c2d1e0f9a8b"
    let good = Product(id, ["tea", "green"], "eur", euros("12.50"), 40, 0.25, 2d, Date(2024, 3, 1), "shop.example.org", "2001:db8::1")
    print(good.price)
    let bad = Product.checked("42", ["tea", "tea"], "gbp", euros("0.005"), -1, 0.0, 10min, Date(2999, 1, 1), "-shop", "300.1.1.1")
    match bad {
        Ok(p) -> print(p)
        Err(e) -> {
            for v in e.violations {
                print(v)
            }
        }
    }
}
```

```text
12.5
id: must be a UUID
tags: must not hold the same element twice
currency: must be one of eur, usd
price: must be at least 0.01
price: must have at most 4 digits before the decimal point and 2 after it
stock: must be 0 or greater
weight: must be greater than 0
delivery: must be at least PT1H
added: must be in the past or present
shop: must be a host name
origin: must be an IP address
```

The compiler checks the constraints themselves. A constraint on a type it cannot check, a pattern that is not a regular expression, and bounds that no value can meet are errors at the annotation:

```kotlin dovy no-run
value Wrong(
    @Email pub age: Int,              // `@Email` is written on a `String`, not on `Int`
    @Pattern("[a-z") pub code: String,
    @Range(10..1) pub stars: Int,     // no value meets this `@Range`: its `min` is above its `max`
)
```

Checking a value that meets its constraints allocates no memory. The exceptions are `@Pattern`, constraints on a `Decimal`, `@Distinct` on a list of more than 16 elements, and `@Past` and its like on a `Date`, which look up the time zone.

The same constraints describe the type in the [OpenAPI document](10-web-services.md) of a controller: `@Positive` becomes `exclusiveMinimum: 0`, `@OneOf` an `enum`, `@Uuid` `format: uuid`.

### Constraints hold for the life of a value

The constructor checks the constraints once `init` has run, and so does `copy`. Assigning a constrained field checks the new value before storing it, so a refused one leaves the old value in place. A method that changes the field in place (`tags.add(...)`), and a function that takes it `inout`, work on a copy that is checked, then stored.

`check(condition, "message", field = "name")` in an `init` block states a rule over several fields. It is checked with the constraints, by the constructor, `checked` and every decoder. A field that such a rule reads cannot be assigned on its own: `copy(...)` changes what must change together and checks the rule once.

```kotlin dovy
import dovy.format.json

value Booking(
    @Length(3..40) pub guest: String,
    @Range(1..8) pub people: Int,
    pub firstNight: Int,
    pub lastNight: Int,
    @Length(max = 3) pub wishes: List<String> = [],
) {
    init {
        check(firstNight <= lastNight, "must not be before the first night", field = "lastNight")
    }
}

fun attempt(change: () -> Unit) {
    match catchFailure(change) {
        Ok(_) -> print("done")
        Err(f) -> print("refused: ${f.message}")
    }
}

class Desk(pub var booking: Booking) {
    pub fun seat(people: Int) {
        booking.people = people
    }

    pub fun wish(text: String) {
        booking.wishes.add(text)
    }
}

fun main() {
    let desk = Desk(Booking("Ada Lovelace", 2, 10, 12))
    attempt { desk.seat(12) }
    attempt { desk.seat(4) }
    for w in ["sea view", "cot", "late dinner", "parking"] {
        attempt { desk.wish(w) }
    }
    let longer = desk.booking.copy(firstNight = 9, lastNight = 14)
    print(longer)
    print(Booking.checked("Al", 0, 5, 4))
    print(json.decode<Booking>("{\"guest\":\"Grace\",\"people\":2,\"firstNight\":5,\"lastNight\":4}"))
}
```

```text
refused: Booking: people: must be at most 8
done
done
done
done
refused: Booking: wishes: length must be at most 3
Booking(guest=Ada Lovelace, people=4, firstNight=9, lastNight=14, wishes=[sea view, cot, late dinner])
Err(guest: length must be at least 3; people: must be at least 1; lastNight: must not be before the first night)
Err($.lastNight: must not be before the first night)
```

The compiler checks the constants it can see, so a mistake in code is found before the program runs:

```kotlin dovy no-run
Booking("Al", 2, 10, 12)          // this breaks a constraint of `Booking`: guest: length must be at least 3
desk.booking.people = 12          // this breaks a constraint of `Booking`: people: must be at most 8
desk.booking.lastNight = 20       // `lastNight` cannot change on its own: a rule of `Booking`'s `init` reads it
```

- Adding to a constrained list copies it, so build a long list in a `var` first and assign it once.
- `@Past`, `@Future` and their like are checked when the value is made or written. `validation.validate(x)` checks them again against the clock.
- A field whose type is a type parameter (`Box<T>(@Length(max = 3) items: List<T>)`) is checked by `validation.validate` and by decoders, not by the constructor.

### Constraints on the elements of a list, a set or a map

A constraint written on a type argument checks each element, key or value, at any depth. A violation names the element it found, and a key is shown as `keys["..."]`:

```kotlin dovy
value Newsletter(
    @Length(max = 3) pub to: List<@Email String>,
    pub prices: Map<@Length(3..3) String, @Positive Int> = [:],
    pub sections: List<@NotEmpty List<@NotBlank String>> = [],
)

class Mailing(pub var to: List<@Email String>)

fun main() {
    var typed = "nobody"
    print(Newsletter.checked(["ada@dovy.dev", typed], ["eur": 5, typed: 0]))
    print(Newsletter.checked([], sections = [["News", " "], []]))

    let mailing = Mailing(["ada@dovy.dev"])
    match catchFailure({ mailing.to.add(typed) }) {
        Ok(_) -> print("added")
        Err(f) -> print(f.message)
    }
    print(mailing.to)
}
```

```text
Err(to[1]: must be an email address; prices.keys["nobody"]: length must be at most 3; prices["nobody"]: must be greater than 0)
Err(sections[0][1]: must not be blank; sections[1]: must not be empty)
Mailing: to[1]: must be an email address
[ada@dovy.dev]
```

On `List<@Email String?>` the constraint applies to the elements that are not null. These constraints are written in the type of a field, on what a `List`, a `Set` or a `Map` holds; anywhere else they are a compile error, since nothing would check them. The OpenAPI document shows them under `items`, `additionalProperties` and `propertyNames`.

### Constraints of your own

**Composed from others.** An annotation can stand for several constraints. Each one reports what it finds, or `@ReportAs` gives one message for all of them. The arguments of the annotation go to the constraints it lists:

```kotlin dovy
annotation Username = [Length(3..30), Pattern("[a-z0-9_]+")]

@ReportAs("must be 3 to 30 lowercase letters, digits or _")
annotation Handle = [Length(3..30), Pattern("[a-z0-9_]+")]

annotation Code(size: Int) = [Length(max = size), NotBlank]

value Member(@Username pub name: String, @Handle pub handle: String, @Code(4) pub team: String)

fun main() {
    let typed = "A" + "!"
    match Member.checked(typed, typed, "red-team") {
        Ok(m) -> print(m)
        Err(e) -> {
            for v in e.violations {
                print(v)
            }
        }
    }
}
```

```text
name: length must be at least 3
name: must match `[a-z0-9_]+`
handle: must be 3 to 30 lowercase letters, digits or _
team: length must be at most 4
```

**With a rule of its own.** An annotation declared as `Constraint<T>` says what a valid `T` is in `isValid`, which reads the annotation's arguments by name. `message` is `"is not valid"` unless you write one:

```kotlin dovy
import dovy.validation.Constraint

annotation MultipleOf(n: Int) on Field, TypeArgument : Constraint<Int> {
    comptime fun apply(target: Decl) {
        if n <= 0 { target.error("@MultipleOf needs a positive number") }
    }
    fun isValid(value: Int): Bool = value % n == 0
    fun message(): String = "must be a multiple of $n"
}

value Pack(@MultipleOf(6) pub bottles: Int, pub sizes: List<@MultipleOf(250) Int>)

fun main() {
    let counted = "abcdefg".byteCount
    print(Pack.checked(12, [250, 500]))
    print(Pack.checked(counted, [250, counted]))
}
```

```text
Ok(Pack(bottles=12, sizes=[250, 500]))
Err(bottles: must be a multiple of 6; sizes[1]: must be a multiple of 250)
```

- It is enforced like the constraints of the language: `Pack(7, [])` does not compile, and neither does `@MultipleOf(6)` on a `String`, or `@MultipleOf(0)`, which `apply` refuses.
- For several types, list each: `: Constraint<Int>, Constraint<String>`, with one `isValid` for each.
- `isValid` runs every time a value is made or changed, so it uses the value and the arguments only. The compiler refuses one that prints, reads a file or the clock, starts a task or calls C, directly or through the functions it calls.

**On a whole type.** For a rule that several types share, name a trait. The constraint is written on types that implement it, and `field` says which field it reports against:

```kotlin dovy
import dovy.validation.Constraint

trait HasPeriod {
    fun start(): Int
    fun end(): Int
}

annotation ValidPeriod(least: Int = 0) on Type : Constraint<some HasPeriod> {
    fun isValid(value: some HasPeriod): Bool = value.start() + least <= value.end()
    fun message(): String = "must be at least $least after the start"
    fun field(): String = "to"
}

@ValidPeriod(1)
value Stay(pub from: Int, pub to: Int) : HasPeriod {
    fun start(): Int = from
    fun end(): Int = to
}

fun main() {
    let day = "abc".byteCount
    print(Stay.checked(day, day + 2))
    print(Stay.checked(day, day))
}
```

```text
Ok(Stay(from=3, to=5))
Err(to: must be at least 1 after the start)
```

Such constraints are composed like the others: `annotation Season = [ValidPeriod(90), Starting(1)]` on a type checks both, and `@ReportAs` gives one message for the whole value.

The fields of such a type cannot be assigned one at a time, as with a `check` in `init`: `stay.copy(from = 1, to = 4)` changes them together. A rule for a single type stays a `check` in its `init`.

### Errors, messages and translations

Each `Violation` says where (`path`), which rule (`code`, such as `length.min`), what it says (`message`), the constraint's arguments (`args`) and the value refused as text (`rejected`). A program tells errors apart by code and shows people the message:

```kotlin dovy
import dovy.i18n
import dovy.i18n.Locale
import dovy.format.json
import dovy.web

value SignUp(
    @Length(3..30, message = "between {min} and {max} characters") pub username: String,
    @Email pub email: String,
    @Range(min = 13, messageKey = "signup.age") pub age: Int,
    @Hidden @Length(min = 12) pub password: String,
)

@Controller("/accounts")
shared class Accounts {
    @Post
    fun create(@Body form: SignUp): web.Created<String> = web.Created(form.username)
}

fun main() {
    i18n.addMessages(i18n.en, ["signup.age": "you must be at least {min}"])
    i18n.addMessages(i18n.fr, ["signup.age": "il faut avoir au moins {min} ans"])

    let text = "x"
    match SignUp.checked(text, text, 7, text) {
        Ok(_) -> print("welcome")
        Err(e) -> {
            for v in e.violations {
                print("${v.path} ${v.code} ${v.rejected ?? "(not shown)"}")
            }
            print(e.of("age"))
            print(i18n.withLocale(Locale("fr-CA")) { e.byField() })
        }
    }

    // What a browser set to French gets.
    let headers = web.Headers().with("Accept-Language", "fr-FR, en;q=0.5")
    let body = "{\"username\": \"ada\", \"email\": \"ada@\", \"age\": 36, \"password\": \"correct horse\"}"
    let answer = Accounts().router().handle(web.Request("POST", "/accounts", headers = headers, body = body.bytes()))
    print("${answer.status} ${answer.headers.get("Content-Type") ?? ""}")
    print(json.encode(json.parse(answer.bodyText().ok() ?? "").ok(), pretty = true))
}
```

```text
username length.min x
email email x
age range.min 7
password length.min (not shown)
[you must be at least 13]
[username: [between 3 and 30 characters], email: [doit être une adresse e-mail], age: [il faut avoir au moins 13 ans], password: [la longueur doit être d'au moins 12]]
400 application/problem+json
{
  "type": "about:blank",
  "title": "Bad Request",
  "status": 400,
  "detail": "email: doit être une adresse e-mail",
  "errors": [
    {
      "path": "email",
      "code": "email",
      "message": "doit être une adresse e-mail"
    }
  ]
}
```

- **`message = `** replaces a constraint's words. Its arguments go between braces, `{min}`, and a name the constraint does not have is a compile error. `@OneOf` takes only its values; to say it otherwise, list it in a [composed constraint](#constraints-of-your-own) with `@ReportAs`.
- **`messageKey = `** takes the words from the program's catalogue, filled by `i18n.addMessages(locale, [key: text])`, usually at the start of `main`.
- **Translations.** The messages of the built-in constraints come in English, French, German, Spanish, Italian, Portuguese and Dutch. A message is looked up by its code: adding one under `email` changes what `@Email` says, and one under `multipleOf` translates your own `@MultipleOf`. `check(cond, "message", field = "end", code = "stay.order")` gives a rule of `init` a code. A language with no message gets the English one.
- **The language** is that of the locale in context: `i18n.withLocale(locale) { ... }` sets it for a block and the tasks it starts, and it is English otherwise. `v.messageIn(locale)` asks for one directly, and `v.message` is always English, or your own `message = `. A constructor that fails speaks English too, since its message is for whoever wrote the program.
- **Controllers** answer a body or a parameter that breaks a constraint with a 400 in the Problem Details format (RFC 9457), as above, in the language of the request's `Accept-Language`. A route that returns `Err(ValidationErrors)` gets the same answer. Text that is not JSON at all is a plain 400.
- **Forms** show `errors.of("email")` under one field, or take `errors.byField()` whole. `errors.add("username", "is already taken", code = "username.taken")` adds what only a database knows.
- **`rejected`** is null for a field marked `@Hidden`, for a list, a map or a value of several fields, and for a rule of the whole value. The response of a controller never holds it.
- **`validation.validate(x, failFast = true)`** stops at the first violation.

### Constraints for one action

A form may serve to create and to update, with rules that differ by a field. A group names the action, and a constraint with `groups` is checked only for it:

```kotlin dovy
import dovy.format.json
import dovy.validation

const OnCreate: Group = Group("create")
const OnUpdate: Group = Group("update")

value UserForm(
    @Range(min = 1, groups = [OnUpdate]) pub id: Int?,
    @NotBlank pub name: String,
    @Length(min = 12, groups = [OnCreate]) pub password: String?,
)

fun main() {
    let form = UserForm(0, "ada", "short")
    print(validation.validate(form))
    print(validation.validate(form, [OnCreate]))
    print(validation.validate(form, [OnCreate, OnUpdate]))
    print(json.decode<UserForm>("{\"id\": 0, \"name\": \"ada\", \"password\": null}", groups = [OnUpdate]))
}
```

```text
Ok(())
Err(password: length must be at least 12)
Err(id: must be at least 1; password: length must be at least 12)
Err($.id: must be at least 1)
```

- A constraint without `groups` always applies, and is the only kind the constructor and an assignment check: a value does not know which action it is for.
- `validation.checked([OnCreate]) { UserForm(...) }` makes the value for an action, or returns everything it breaks. In a controller, `@Validated(OnCreate) @Body form: UserForm` does it for the body of a route.
- `only = [OnCreate]` leaves out what always applies. `sequence = [Cheap, Costly]` checks the groups one after the other and stops at the first with a violation.
- `@Validated(OnUpdate)` on a field checks its nested value for that group.
- A constraint of your own takes groups when it declares `groups: List<Group> = []`, and a composed one passes them on: `annotation Secret(groups: List<Group> = []) = [Length(min = 12, groups = groups)]`.
- When the two actions differ by more than a field or two, write two types.

### Constraints on functions

A constraint written on a parameter is checked when the function is called, before its body runs, and one written before the result's type is checked when it returns:

```kotlin dovy
import dovy.validation.ValidationErrors

fun split(@Positive total: Int, @Range(2..10) people: Int): @NotEmpty List<Int> {
    let part = total / people
    var parts: List<Int> = []
    for _ in 1..people {
        parts.add(part)
    }
    return parts
}

fun invite(@Email to: String, names: List<@NotBlank String>): Result<String, ValidationErrors> =
    Ok("sent to $to for ${names.count}")

fun main() {
    let given = "ada".byteCount
    print(split(120, given))
    print(catchFailure { split(0 - given, given * 5) }.err()?.message ?? "")
    print(invite("ada@example.org", ["Ada"]))
    let typed = ["ada", " "]
    print(invite(typed[0], typed))
}
```

```text
[40, 40, 40]
split: total: must be greater than 0; people: must be at most 10
Ok(sent to ada@example.org for 1)
Err(to: must be an email address; names[1]: must not be blank)
```

- A broken constraint fails like `require`, with everything that is wrong at once. When the function returns a `Result` whose error is `ValidationErrors`, or can be made from it (`From<ValidationErrors>`), the caller gets an `Err`.
- A constant that breaks one does not compile: `split(0, 3)` is an error.
- The check is part of the function. A method that calls another method of the same object is checked too, and a call that keeps its constraints allocates nothing.
- What a trait's method asks of its parameters holds for every implementation, which cannot add to it. An implementation can promise more of its result.
- A route's parameters are checked before the route is called, and a broken one is a 400: `fun list(@Query @Range(1..100) limit: Int = 20)`.
- The type must be known where the constraint is written: `xs: List<T>` takes none.

### Rules that need a database

That a user name is free, or that a product exists, cannot be read from the value. Such a rule is a `Check<T>`, a component like any other, with what it needs injected:

```kotlin dovy
import dovy.validation
import dovy.validation.{Check, ValidationErrors}
import dovy.web

value SignUp(@Length(3..30) pub username: String, @Email pub email: String)

@Component
shared class Users {
    var names = ["ada", "alan"]
    pub fun taken(name: String): Bool = names.contains(name)
}

@Component
shared class UsernameFree(users: Users) : Check<SignUp> {
    fun check(value: SignUp, errors: inout ValidationErrors) {
        if users.taken(value.username) {
            errors.add("username", "is already taken", code = "username.taken")
        }
    }
}

@Controller("/accounts")
shared class Accounts {
    @Post
    fun create(@Body form: SignUp): String = "welcome ${form.username}"
}

fun main() {
    let router = wire<Accounts>().router()
    for name in ["grace", "ada", "x"] {
        let body = "{\"username\": \"$name\", \"email\": \"$name@example.org\"}"
        let answer = router.handle(web.Request("POST", "/accounts", body = body.bytes()))
        print("${answer.status} ${answer.bodyText().ok() ?? ""}")
    }

    // Anywhere else, name the checks to run.
    let free = UsernameFree(Users())
    print(validation.validate(SignUp("alan", "alan@example.org"), checks = [free]))
}
```

```text
200 welcome grace
400 {"type":"about:blank","title":"Bad Request","status":400,"detail":"username: is already taken","errors":[{"path":"username","code":"username.taken","message":"is already taken"}]}
400 {"type":"about:blank","title":"Bad Request","status":400,"detail":"username: length must be at least 3","errors":[{"path":"username","code":"length.min","message":"length must be at least 3"}]}
Err(username: is already taken)
```

- A controller built by `wire` runs every `Check<T>` component on a `@Body` of type `T`. It is a `shared class`, since each request has its own fiber. Several checks run at once, and their violations are listed by `@Order`.
- A check sees only values whose constraints hold: the third request above never reached it.
- Making a value never runs one, so neither a constructor nor a decoder waits for a database. Between the check and the insert another request may take the name, so keep the unique index too.
- A controller made by hand, `Accounts()`, runs no check, which suits a test of its routes alone.

### The rules as data, and as JSON Schema

`validation.rules<T>()` lists what the constraints of a type ask, so that a form can say it before anything is typed. `json.schemaOf<T>()` writes them as a JSON Schema, which editors and other languages check JSON with:

```kotlin dovy
import dovy.format.json
import dovy.validation
import dovy.validation.Constraint

annotation MultipleOf(n: Int) on Field, TypeArgument : Constraint<Int> {
    fun isValid(value: Int): Bool = value % n == 0
    fun message(): String = "must be a multiple of $n"
}

value Order(
    @Email pub email: String,
    @Range(1..500) @MultipleOf(5) pub quantity: Int,
    @NotEmpty pub codes: List<@Pattern("[A-Z]{3}") String>,
)

fun main() {
    for r in validation.rules<Order>() {
        print("${r.path}: ${r.message} (${r.code})")
    }
    print(json.encode(json.schemaOf<Order>(), pretty = true))
}
```

```text
email: must be an email address (email)
quantity: must be at least 1 (range.min)
quantity: must be at most 500 (range.max)
quantity: must be a multiple of 5 (multipleOf)
codes: must not be empty (notEmpty)
codes[]: must match `[A-Z]{3}` (pattern)
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "Order",
  "$ref": "#/$defs/Order",
  "$defs": {
    "Order": {
      "type": "object",
      "properties": {
        "email": {
          "type": "string",
          "format": "email"
        },
        "quantity": {
          "type": "integer",
          "format": "int64",
          "minimum": 1,
          "maximum": 500,
          "x-dovy-constraint": [
            {
              "code": "multipleOf",
              "message": "must be a multiple of 5",
              "args": {
                "n": "5"
              }
            }
          ]
        },
        "codes": {
          "type": "array",
          "minItems": 1,
          "items": {
            "type": "string",
            "pattern": "^[A-Z]{3}$"
          }
        }
      },
      "required": [
        "email",
        "quantity",
        "codes"
      ]
    }
  }
}
```

- The path, the code and the arguments are those a `Violation` has, with `[]` for any element of a list and `keys[]` for the keys of a map. `r.messageIn(locale)` translates, and `r.groups` says which actions a rule is for.
- `x-dovy-constraint` holds what JSON Schema has no keyword for: your own constraints, `@Digits`, and `@Past` and its like. The [OpenAPI document](10-web-services.md) of a controller is made of the same schemas.
- A rule that `init` states with `check` is code, so neither lists it.

### Phone numbers, bank accounts and national identifiers

What depends on a country changes when the country changes it, so it is in a package of its own, `validators`, and not in the language:

```toml
[dependencies]
validators = "0.5"
```

```kotlin
import dovy.validators.{Iban, Phone, PostalCode, VatId}

value Supplier(
    @Iban pub account: String,
    @Phone(region = "FR") pub phone: String,
    @PostalCode("FR") pub postalCode: String,
    @VatId pub vat: String,
)
```

| Constraint | What it checks |
|---|---|
| `@Phone`, `@Phone(region = "FR")` | `+`, a country code that exists and the number; with a region, also as it is dialled there (`06 12 34 56 78`). The number of digits is checked for 69 countries |
| `@Iban` | The country, the length it uses and the check digits; spaces are allowed |
| `@Bic` | The form, of 8 or 11 characters |
| `@PostalCode("FR")` | The form of that country |
| `@VatId`, `@VatId(country = "FR")` | The prefix and the form of the countries of the European Union, the United Kingdom, Switzerland and Norway; the check digits for Belgium, Germany, Denmark, Finland, France, Italy, Luxembourg, Poland and Portugal |
| `@NationalId("ES")` | The form and the check digits of the number a person has in Belgium, Brazil, Spain, Finland, France, Italy, the Netherlands, Poland, Portugal and Sweden |
| `@CardNumber` | 12 to 19 digits, the last one a check digit; spaces and hyphens are allowed |
| `@Isbn`, `@Ean` | The length and the check digit |

- They are constraints like yours: they take `message` and `groups`, check the elements of a list (`List<@Isbn String>`), and are checked by the compiler for a constant. A country the package does not know does not compile.
- Each is a function too, `isIban(text)`, `isPhone(text, "FR")`, for code that only asks.
- They read the text alone. Whether an account or a number is in use is a question for its registry, which a `Check<T>` can ask.

### Coming from Jakarta Bean Validation and Hibernate Validator

| Jakarta Bean Validation, Hibernate Validator | Dovy |
|---|---|
| `@NotNull` | A type without `?` |
| `@Min(1) @Max(10)`, `@DecimalMin`, `@DecimalMax`, Hibernate's `@Range` | `@Range(1..10)` |
| `@DurationMin`, `@DurationMax` | `@Range(1s..5min)` |
| `@Positive`, `@PositiveOrZero`, `@Negative` | `@Positive`, `@NonNegative`, `@Negative` |
| `@Size(min = 3, max = 30)`, Hibernate's `@Length` | `@Length(3..30)` |
| `@NotEmpty`, `@NotBlank`, `@Pattern`, `@Email`, `@Digits` | The same names; the pattern is checked by the compiler |
| `@Past`, `@PastOrPresent`, `@Future`, `@FutureOrPresent` | The same names |
| Hibernate's `@URL`, `@UUID`, `@UniqueElements` | `@Url`, `@Uuid`, `@Distinct` |
| Hibernate's `@CreditCardNumber`, `@ISBN`, `@EAN`, `@CPF`, `@NIP`, `@PESEL` | `@CardNumber`, `@Isbn`, `@Ean`, `@NationalId("BR")`, `@VatId(country = "PL")` and `@NationalId("PL")` of the `validators` package |
| Container elements: `List<@Email String>`, `Map<@NotBlank String, @Positive Integer>` | The same, enforced when the list changes too |
| `@Constraint(validatedBy = ...)` and a `ConstraintValidator<A, T>` class | One annotation, `: Constraint<T>`, with `isValid`; no class to register |
| One validator per type for the same constraint | `Constraint<Int>, Constraint<String>`, with an `isValid` for each |
| Composed constraints | `annotation Username = [Length(3..30), Pattern("...")]` |
| `@ReportAsSingleViolation` | `@ReportAs("message")` |
| `@OverridesAttribute` | The annotation's parameters, passed on by name: `annotation Code(size: Int) = [Length(max = size)]` |
| A class-level constraint shared by several classes, with `addPropertyNode` | `on Type : Constraint<some Trait>`, with `field()` |
| Group interfaces, `groups = OnCreate.class` | `const OnCreate = Group("create")`, `groups = [OnCreate]` |
| `@GroupSequence` | `validation.validate(x, sequence = [Cheap, Costly])` |
| `@ConvertGroup` on a nested object | `@Validated(OnUpdate)` on the field |
| Spring's `@Validated(OnCreate.class) @RequestBody` | `@Validated(OnCreate) @Body` |
| Spring's `@Validated` on a bean, constraints on method parameters, `@NotEmpty` on a method's result | The same constraints on any function, `fun f(@Positive n: Int): @NotEmpty List<Int>`, with no proxy: calls from the same object are checked too |
| `ConstraintViolationException` from such a call | A failure like `require`, or an `Err` when the function returns `Result<T, ValidationErrors>` |
| A `ConstraintValidator` with an injected repository | A `Check<T>` component, never run by a constructor |
| `@Valid` on a nested object or a list of them | Nothing to write: nested values are always checked |
| `Validator.validate(x)` after building an object, and its set of `ConstraintViolation` | `T.checked(...)`, whose error lists each `Violation`; a value that breaks a constraint is never built |
| `message = "between {min} and {max}"` | The same; the names between braces are checked by the compiler |
| `ValidationMessages.properties` and `{signup.age}` | `i18n.addMessages(locale, [...])` and `messageKey = "signup.age"` |
| `MessageInterpolator` with a `Locale` | `i18n.withLocale(locale) { ... }`, or `v.messageIn(locale)` |
| `getPropertyPath()`, `getInvalidValue()`, `getConstraintDescriptor().getAttributes()` | `v.path`, `v.rejected`, `v.args`, with `v.code` for the rule |
| Spring's `MethodArgumentNotValidException`, `BindingResult` and an exception handler | Nothing to write: controllers answer 400 Problem Details; `errors.byField()` for a form |
| `validator.getConstraintsForClass(X.class)` and its `BeanDescriptor` | `validation.rules<X>()` |
| Hibernate Validator's `failFast(true)` | `validation.validate(x, failFast = true)` |
| `@AssertTrue` on a getter, a class-level constraint of one class | `check(condition, "message", field = "name")` in `init` |
| Setters that accept anything until the next `validate` | Assigning a constrained field checks it |
| `UnexpectedTypeException` when a constraint is on the wrong type | A compile error |

## Configuration

`config.load<T>()` fills a value type from defaults, the files of the active profile (`app.toml`, `app.dev.toml`), a `.env` file, environment variables and command-line options, each overriding the one before. `config.explain<T>()` says where each setting came from, `@Hidden` masks secrets, and every problem is reported with its source.

```kotlin dovy
import dovy.config
import dovy.config.{Sources}
import dovy.fs

value PoolConfig(@Range(1..500) pub maxSize: Int = 20, pub idle: String = "5min")

@Prefix("SHOP")
value AppConfig(
    pub port: Int = 8080,
    @Name("database_url") pub db: String,
    @Hidden pub apiKey: String = "",
    pub debug: Bool = false,
    pub hosts: List<String> = [],
    pub pool: PoolConfig = PoolConfig(),
)

fun main() {
    let dir = fs.join("/tmp", "dovy-config-${__wallNanos()}")
    let _ = fs.createDir(dir)
    let _ = fs.writeText("$dir/app.toml", "port = 9000\ndatabase_url = \"postgres://base\"\n\n[pool]\nmaxSize = 30\n")
    let _ = fs.writeText("$dir/app.dev.toml", "[pool]\nidle = \"1min\"\n")
    let _ = fs.writeText("$dir/.env", "# local\nSHOP_API_KEY=\"s3cret\"\nexport SHOP_DEBUG=yes\n")
    let env = ["SHOP_PORT": "9100", "SHOP_DEBUG": "off"]
    let base = Sources(dir = dir, profile = "dev", env = env, args = ["--pool.max-size", "40", "--hosts=a, b", "--debug"], dotEnv = "$dir/.env")
    print(config.load<AppConfig>(base))
    print((config.explain<AppConfig>(base).ok() ?? "").replace(dir, "<dir>"))
    print(config.load<AppConfig>(Sources(dir = dir, profile = "prod", env = ["SHOP_POOL_MAX_SIZE": "900", "SHOP_PORT": "x"], args = ["--nope", "1"])))
    print(config.load<AppConfig>(Sources(dir = dir, profile = "prod", env = ["SHOP_POOL_MAX_SIZE": "900"], args = [])))
    print(config.load<AppConfig>(Sources(dir = "missing", env = [:], args = [])))
    let _ = fs.remove("$dir/app.toml")
    let _ = fs.remove("$dir/app.dev.toml")
    let _ = fs.remove("$dir/.env")
    let _ = fs.removeDir(dir)
}
```

```text
Ok(AppConfig(port=9100, db=postgres://base, debug=true, hosts=[a, b], pool=PoolConfig(maxSize=40, idle=1min)))
port = 9100  (env SHOP_PORT)
database_url = "postgres://base"  (<dir>/app.toml)
apiKey = ****  (<dir>/.env SHOP_API_KEY)
debug = true  (--debug)
hosts = ["a","b"]  (--hosts)
pool.maxSize = 40  (--pool.max-size)
pool.idle = "1min"  (<dir>/app.dev.toml)

Err(env SHOP_PORT: `x` is not a whole number
--nope: no setting has this name)
Err(pool.maxSize: must be at most 500 (from env SHOP_POOL_MAX_SIZE))
Err(database_url: missing, and no source sets it)
```

The files may be TOML, YAML (`app.yaml`), JSON or Java properties, so a Spring Boot service keeps its `application.yml` with `Sources(name = "application")`. Beyond the example above:

- **Profiles.** `DOVY_PROFILE=prod,eu` reads `app.prod.*` then `app.eu.*`; `dovy.profiles.groups` in `app.*` expands one profile into several, and `dovy.profiles.include` adds profiles to every run.
- **Keys** are relaxed (`max-size`, `maxSize`, `MAX_SIZE`), `@Renamed("pool.max-idle")` keeps reading an old key with a warning, and `dovy.import = ["shared.toml", "?local.toml"]` reads more files.
- **Placeholders** in strings: `"postgres://${host:localhost}/shop"`, `${env:NAME}`, `${file:/run/secrets/db}`; a cycle is reported with its keys.
- **Secrets.** `Sources(secrets = "/run/secrets")` reads one file per setting, as Kubernetes and Docker mount them, and masks them in `explain`.
- **Values** are read as their field's type: enum variants by name (`read-only` for `ReadOnly`), durations as `90s` or `1h30min`, lists as arrays, `APP_HOSTS_0` and `APP_HOSTS_1`, or comma-separated. A size is a `memory.ByteSize` (`512KB`, `10MiB`, or a bare number of bytes; `KB` is 1000 bytes and `KiB` 1024), and `Date`, `Instant`, `Url` and any type of your own marked `@EncodedAs(String)` are read from their text.
- **In the wiring.** A component that takes a `@Derive(Config)` type gets it from `wire` with no `@Provides` function: the wiring loads it, so `wire` returns a `Result` that carries the configuration's problems. Take `Live<T>` to get the watched one. `@Component(whenConfig = "search.enabled")` builds a component only when that setting is `true`; what uses it takes it as `Index?`, and taking it as `Index` is a compile error that names the setting. The database is the same: with the PostgreSQL or MySQL driver, a component that takes its `Pool` gets the one the `[datasource]` table describes (`url`, `user`, `password`, `pool`).
- **Reloading.** `config.watch<T>()` gives a `Live<T>`: `reload()` reads every source again, keeps the last good configuration when the new one fails, runs the `onChange` handlers, and leaves `@Fixed` settings at their start-up value, listing them in `needsRestart`.

### Checked in the editor and at build time

Mark a configuration type `@Derive(Config)` and the compiler knows its settings. `dovy check`, `dovy build` and `dovy test` read every file of `config/` against them, and the language server shows the same problems in the editor as you type, completes keys and values (with each field's `///` documentation, type and default) and goes from a key to its field. With `config/app.toml` holding

```toml
port = 70000
api-key = "plain"
mode = "Fast"

[pool]
max-sise = 3
```

`dovy check` stops on the mistakes before the program ever runs:

```text
error: must be at most 65535
 --> config/app.toml:1:8
warning: `api-key` is a secret (`@Hidden`), written here in plain text
help: read it from the environment or a file: "${env:SHOP_API_KEY}" or "${file:/run/secrets/api-key}"
error: expected one of `Normal`, `ReadOnly`, found `Fast`
 --> config/app.toml:3:8
error: no setting `pool.max-sise` in the program's configuration types
help: did you mean `max-size`?
```

`dovy config metadata` prints every setting with its type, default, documentation, environment variable and option, and `dovy config schema` writes a JSON Schema for editors without the Dovy plugin.

### Feature flags

The `flags` package (`src/packages/flags`) turns features on from the configuration. Declare the features as an enum, and the flags as a map of your settings:

```kotlin dovy preview
import dovy.config
import dovy.flags
import dovy.flags.{Flag}

enum Feature { NewCheckout, DarkMode }

value Settings(pub flags: Map<String, Flag> = [:])

let live = config.watch<Settings>()?
let features = flags.of<Feature>({ live.current.flags })

if features.isOn(Feature.NewCheckout, user.id) {
    newCheckout()
}
```

```toml
# config/app.toml
[flags]
new-checkout = { on = true, percent = 10, users = ["ada"] }
```

`ada` has the new checkout, and so does one user in ten of the others, always the same ones. Raise `percent` to 30 and those who had it keep it. A feature the file does not name is off. With `live.follow(scope)` the file is read again when it changes, and the flags follow; a file with a mistake in it changes nothing.

In a test, give the flags directly: `flags.of<Feature>({ ["new-checkout": Flag(on = true)] })`.

## Dependency injection

`@Component` classes and `@Provides` functions form a graph that the compiler wires: `wire<T>()` builds `T` and everything it needs, checked at compile time, so a missing dependency is a compile error rather than a crash at startup. Components can be bound under their traits, have a shared or per-dependent scope (`@Component(scope = Each)`), be chosen by profile and conditions, and providers may fail with a `Result`.

```kotlin dovy
trait OrderRepo {
    fun find(id: Int): String
}

trait Mailer {
    fun send(to: String): String
}

value AppConfig(pub db: String, pub sender: String)

class Pool(pub url: String) {
    init {
        print("pool to $url")
    }
}

value ReadPool(pub pool: Pool)

@Component
class OrderService(repo: any OrderRepo, mailer: any Mailer, readPool: ReadPool, retries: Int = 3) {
    pub fun handle(id: Int): String = "${repo.find(id)} / ${mailer.send("ada")} / ${readPool.pool.url} / $retries"
}

@Component
class PgOrderRepo(pool: Pool) : OrderRepo {
    pub fun find(id: Int): String = "order $id from ${pool.url}"
}

@Component
class SmtpMailer(config: AppConfig) : Mailer {
    pub fun send(to: String): String = "mail to $to from ${config.sender}"
}

@Component(scope = Each)
class Counter() {
    init {
        print("a counter")
    }
}

@Component
class Report(a: Counter, b: Counter)

value Failure(pub message: String) : Error

@Provides
fun pool(config: AppConfig): Result<Pool, Failure> {
    if config.db == "" {
        return Err(Failure("no database"))
    }
    return Ok(Pool(config.db))
}

@Provides
fun readPool(): ReadPool = ReadPool(Pool("replica"))

@Provides
fun config(): AppConfig = AppConfig("postgres://main", "shop@example.org")

fun main(): Result<Unit> {
    let service = wire<OrderService>()?
    print(service.handle(7))
    let _ = wire<Report>()
    let mailer = wire<SmtpMailer>()
    print(mailer.send("bob"))
    return Ok(())
}
```

```text
pool to postgres://main
pool to replica
order 7 from postgres://main / mail to ada from shop@example.org / replica / 3
a counter
a counter
mail to bob from shop@example.org
```

## Aspects

What Spring AOP does with `@Around` advice, Dovy does with an annotation whose `apply` wraps the function at compile time. `call.proceed()` runs the original, and code before and after it is the advice:

```kotlin
annotation Audited on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call ->
        log.info("enter ${target.qualifiedName}")
        let result = call.proceed()
        if result is Err(e) { log.warn("${target.name} failed: $e") }
        result
    }
}
```

`@Transactional`, `@Cached`, `@Retry`, `@Timed` and `@Traced` are written this way. There are no proxies, so a method that calls another method of the same object still goes through that method's advice.

The block also reads `call.args`, calls the original with others (`call.proceedWith(args)`), and knows the object it is called on (`call.receiver`) and its type (`target.declaringType`). It wraps methods, static functions, extensions and generic functions alike.

The types of the function still hold. When `fun open(p: Port)` asks for a `Port` (`type Port = Int where 1 <= it and it <= 65535`), the arguments given to `proceedWith` and the value the block gives back are tested against the types written on the function, so an annotation cannot pass a 0 where a `Port` is asked.

An annotation marked `@Switchable` can be turned off by the program's configuration, by profile. `@Cached` is one, so a developer sees fresh results while production keeps its cache:

```toml
# config/app.dev.toml
[annotations]
"cache.Cached" = false
```

The switch is read when the program is compiled: a use that is off leaves nothing in the binary, and `dovy explain wrappers src/orders.dovy` shows it as off, with the file that did it. `dovy explain annotations` lists every switch of the project with its value in each profile, and the methods an annotation on their class leaves out. A test turns any wrapping annotation off, or replaces it, for a block of code ([Testing](14-testing.md#turning-an-annotation-off-in-a-test)).

Written on a whole class, or on an `extend` block, the same annotation wraps each of its public methods (`only`, `except`, and `@Unwrapped` to opt one out), and a composed annotation bundles several, as Spring's `@Service` does ([spec 13.6, *Aspects*](../spec/13-annotations-and-comptime.md#aspects-wrapping-a-whole-type-and-composed-annotations)):

```kotlin
annotation Service = [Component, Transactional, Timed, Traced]

@Service
class OrderService(repo: OrderRepository) { ... }
```

A composed annotation also carries what a route needs, and its arguments go to its parts: after `annotation CsvGet(path: String) = [Get(path), Produces(Format.Csv), Timed]`, the method marked `@CsvGet("/export")` is a `GET` route answered in CSV and timed. The methods of an `@HttpClient` trait take `@Get` and the other verbs directly.

There are no pointcut expressions: an aspect only reaches code that names it, directly or through a composed annotation, and the editor lists every wrapper of a function.

## Logs, metrics and traces

- **Logs**: `log.info("…", [field("orderId", 42)])` writes structured records, as text or JSON lines. Levels are set per logger, as `DOVY_LOG=warn,orders=debug` sets them, and a message is only built when its level is on.
- **Metrics**: `metrics.counter`, `gauge` and `histogram`, `metrics.timed { }`, and `@Timed` on a method; `metrics.summary` gives quantiles over the last ten minutes, `metrics.nativeHistogram` needs no bounds, and `metrics.info` says something by its labels. `metrics.gaugeRead("queue_length") { f64(queue.count) }` asks your function at each scrape, in place of a gauge that you keep up to date; `counterRead` does it for a total. `metrics.render()` writes the Prometheus format, and `/metrics` answers in OpenMetrics or protobuf to a scraper that asks for it. An observation made inside a span keeps that span's trace id as an exemplar, so a point of a Grafana chart opens its trace.
- **Batch jobs**: a program that ends before it is scraped sends its metrics to a Pushgateway with `push.push("http://gateway:9091", job = "nightly")` (`import dovy.observe.metrics.push`).
- **Runtime metrics**: `metrics.runtime()` publishes what the runtime measures about itself, the way the JVM's metrics reach Prometheus: CPU time and resident memory under Prometheus' standard `process_*` names, and under `dovy_*` names allocated, freed and live blocks and bytes by size class, memory budgets, cycle-collector runs and pauses, fibers by state, run queues by carrier, switches, steals, blocking calls, the time in foreign calls, waits by kind (lock, channel, condition, task) and bytes read and written. `Server(metrics = true)` includes them and serves `/metrics`; `tools/monitoring/` in the repository holds a Grafana dashboard and Prometheus alert rules for them.

```kotlin dovy preview
import dovy.http.{Server, Router, Response}

let router = Router().get("/hello") { _ -> Response.text("hello") }
let server = Server(port = 8080, metrics = true).bind()?
server.serve(router)
```
- **Watching a running program**: `dovy monitor` lists the Dovy programs of this machine, and `dovy monitor <pid>` is a live console for one: its processor time, memory, allocations, fibers, scheduler and waits, the live memory by type, the tree of its tasks, and the profilers. `--web` opens the same as a page, and `--stacks` prints the stack of every fiber, as `kill -QUIT <pid>` makes the program do itself on macOS and Linux. `dovy profile cpu`, `locks`, `memory` and `heap <pid>` record where the time goes, what fibers wait for, what allocates, and what holds the live memory, with a flame graph ([performance guide](18-performance.md#profiling-a-program)). A flight recorder keeps the last stretch of every program: `dovy profile dump <pid>` reads it, and a program that ran ten seconds or more and then fails leaves it in a file, named after the failure. No flag, restart or agent is needed, in dev and release builds, on macOS, Linux and Windows; `DOVY_DIAGNOSTICS=off` closes all of it, `DOVY_FLIGHT_RECORDER=off` the recorder ([spec 20.9](../spec/20-debugging.md#209-profiling)).
- **Watching a program on another machine**: the program must ask for it, with the `diagnostics` package, and say who may look: those who know a token, those with a certificate you signed (`tls.copy(clients = ...)`), or both. Without TLS it answers its own machine only.

```dovy
import diagnostics
import fs
import net.tls.{TlsServerConfig}
import os

fun main(): Result<Unit, any Error> {
    let tls = match TlsServerConfig.fromPem(fs.readText("server.pem")?, fs.readText("server-key.pem")?) {
        Ok(c) -> c
        Err(e) -> fail(e)
    }
    async { _ = diagnostics.serve(port = 9370, token = os.env("DIAGNOSTICS_TOKEN"), tls = tls) }
    work()
    return Ok(Unit)
}

fun work() {
    sleep(1h)
}
```

  Then `DOVY_MONITOR_TOKEN=... dovy monitor --remote https://host:9370` shows it, and `dovy profile cpu --remote https://host:9370` records it. `--ca` names the certificate authority when it is your own, and `--cert` with `--key` your certificate.
- **Traces**: `trace.span("checkout") { s -> s.span("charge") { … } }` nests spans into one trace, continues a trace from its `traceparent` header, and the `otel` package exports to OpenTelemetry.
- **Continuous profiling**: `otel.install("http://collector:4318", serviceName = "orders", profiles = true)` also sends what the flight recorder saw since the last send: where the program ran, what it waited for and where it allocated, as OpenTelemetry profiles. These are not stable in OpenTelemetry yet, so the collector must accept `/v1development/profiles`.

```kotlin dovy preview
import dovy.observe.log
import dovy.observe.log.{field}
import dovy.observe.metrics
import dovy.observe.trace

let orders = log.logger("orders")
orders.debug("order placed", [field("orderId", 42), field("total", 9.5)])

let requests = metrics.counter("http_requests_total", "Requests served.", [("method", "GET")])
requests.increment()

let total = trace.span("checkout") { s ->
    s.span("charge") { c -> charge(order) }
}
```

Levels per logger, lazy messages, JSON lines, the three kinds of metric and a trace continued from a `traceparent` header, as one program:

```kotlin dovy
import dovy.observe.log
import dovy.observe.log.{Level, Format, Record, field}
import dovy.observe.metrics
import dovy.observe.trace
import dovy.sync.{CopyOnWriteList}

value Failed(pub why: String) : Error {
    pub get message: String = why
}

fun expensive(calls: CopyOnWriteList<String>): String {
    calls.add("computed")
    return "expensive"
}

fun main() {
    // Logging into a sink, at levels set as `DOVY_LOG` would.
    let lines = CopyOnWriteList<String>()
    log.setSink { r -> lines.add(log.formatRecord(r, withTime = false)) }
    log.configure("warn,orders=debug,orders.db=error")
    log.info("not shown")
    log.warn("disk low", [field("free", 12), field("unit", "GB")])
    let orders = log.logger("orders")
    orders.debug("order placed", [field("orderId", 42), field("total", 9.5), field("note", "gift wrap")])
    orders.trace("not shown")
    let db = orders.child("db")
    db.warn("not shown")
    db.error("connection lost")
    let calls = CopyOnWriteList<String>()
    log.debug("state: ${expensive(calls)}")
    print("lazy message computed ${calls.count} times")
    let tagged = orders.with([field("requestId", "req-7")])
    tagged.info("handled")
    print("${log.levelOf("orders.api")} ${log.levelOf("ordersx")} ${log.enabled(Level.Debug, "orders")}")
    log.setLevel(Level.Trace, "orders")
    orders.trace("now shown")
    for l in lines.snapshot() {
        print(l)
    }
    print(log.formatRecord(Record(Level.Info, "api", "say \"hi\"\n", [field("path", "/a b")], 0), Format.Json))
    print(log.formatRecord(Record(Level.Error, "", "at a fixed time", [], 1765275330123000000)))
    log.reset()
    print(log.levelOf())

    // Metrics.
    let requests = metrics.counter("http_requests_total", "Requests served.", [("method", "GET")])
    requests.increment()
    requests.add(2)
    metrics.counter("http_requests_total", labels = [("method", "POST")]).increment()
    print(metrics.counter("http_requests_total", labels = [("method", "GET")]).value)
    let queue = metrics.gauge("queue_depth")
    queue.set(5.0)
    queue.decrement()
    let latency = metrics.histogram("latency_seconds", "Time to answer.", buckets = [0.1, 0.5, 1.0])
    for v in [0.05, 0.1, 0.3, 0.7, 2.0] {
        latency.observe(v)
    }
    let answer = metrics.timed("work_seconds") { 6 * 7 }
    let ok: Result<Int, Failed> = metrics.counted("calls") { Ok(1) }
    let bad: Result<Int, Failed> = metrics.counted("calls") { Err(Failed("no")) }
    print("$answer ${metrics.histogram("work_seconds").count}")
    print(metrics.render().replace("work_seconds_sum ", "work_seconds_sum? ").split("\n").filter { not it.startsWith("work_seconds_sum?") }.join("\n"))

    // Spans.
    let names = CopyOnWriteList<String>()
    trace.addExporter { r -> names.add(r.name) }
    let total = trace.span("checkout") { s ->
        s.set("orderId", 42)
        let charged = s.span("charge") { c ->
            c.set("amount", 9.5)
            10
        }
        s.span("email") { e ->
            e.fail("mailbox full")
        }
        charged + 1
    }
    print(total)
    let caught: Result<Unit, Failure> = catchFailure {
        trace.span<Unit>("crash") { s ->
            fail("boom")
        }
    }
    let spans = trace.recent()
    for r in spans {
        print(r)
    }
    print(names.snapshot())
    let root = spans[2]
    print("${spans[0].traceId == root.traceId} ${spans[0].parentId == root.spanId} ${root.parentId.isEmpty} ${root.traceId.byteCount} ${root.spanId.byteCount}")
    print(spans[3].traceId != root.traceId)
    let header = "00-${root.traceId}-${root.spanId}-01"
    trace.continued(header, "remote") { s ->
        print("${s.traceId == root.traceId} ${s.parentId == root.spanId}")
    }
    trace.continued("garbage", "fresh") { s ->
        print(s.traceId != root.traceId)
    }
}
```

```text
lazy message computed 0 times
Debug Warn true
WARN  app: disk low free=12 unit=GB
DEBUG orders: order placed orderId=42 total=9.5 note="gift wrap"
ERROR orders.db: connection lost
INFO  orders: handled requestId=req-7
TRACE orders: now shown
{"time":"1970-01-01T00:00:00.000Z","level":"info","logger":"api","message":"say \"hi\"\n","path":"/a b"}
2025-12-09T10:15:30.123Z ERROR at a fixed time
Info
3
42 1
# HELP http_requests_total Requests served.
# TYPE http_requests_total counter
http_requests_total{method="GET"} 3
http_requests_total{method="POST"} 1
# TYPE queue_depth gauge
queue_depth 4
# HELP latency_seconds Time to answer.
# TYPE latency_seconds histogram
latency_seconds_bucket{le="0.1"} 2
latency_seconds_bucket{le="0.5"} 3
latency_seconds_bucket{le="1"} 4
latency_seconds_bucket{le="+Inf"} 5
latency_seconds_sum 3.15
latency_seconds_count 5
# TYPE work_seconds histogram
work_seconds_bucket{le="0.005"} 1
work_seconds_bucket{le="0.01"} 1
work_seconds_bucket{le="0.025"} 1
work_seconds_bucket{le="0.05"} 1
work_seconds_bucket{le="0.1"} 1
work_seconds_bucket{le="0.25"} 1
work_seconds_bucket{le="0.5"} 1
work_seconds_bucket{le="1"} 1
work_seconds_bucket{le="2.5"} 1
work_seconds_bucket{le="5"} 1
work_seconds_bucket{le="10"} 1
work_seconds_bucket{le="+Inf"} 1
work_seconds_count 1
# TYPE calls counter
calls{outcome="ok"} 1
calls{outcome="err"} 1

11
charge ok amount=9.5
email failed: mailbox full
checkout ok orderId=42
crash failed: the body failed
[charge, email, checkout, crash]
true true true 32 16
true
true true
true
```

## Resilience

The `resilience` package wraps calls that may fail: `retry` with back-off for transient errors, `withTimeout`, a circuit `Breaker` that opens after repeated failures and half-opens after a delay, a `RateLimiter` that refuses or waits, and a `Bulkhead` that limits concurrent calls.

```kotlin dovy preview
import dovy.resilience
import dovy.resilience.{Breaker, RateLimiter}

let r = resilience.retry(times = 4, delay = 100ms) { fetchPrices() }   // transient errors are retried

let breaker = Breaker(failures = 3, reset = 30s)
let price = breaker.call { fetchPrices() }

let limiter = RateLimiter(permits = 100, per = 1min)
let answer = limiter.call { callPartner() }
```

Every policy at work: a transient error retried and a permanent one not, a time limit, a breaker going open, half-open and closed again, a rate limiter refusing and waiting, and a bulkhead running two calls, queueing one and refusing the next:

```kotlin dovy
import dovy.resilience
import dovy.resilience.{ResilienceError, ResilienceErrorKind, Breaker, RateLimiter, Bulkhead}

value Flaky(pub transient: Bool) : Error {
    pub get message: String = if transient { "flaky" } else { "broken" }
    override get isTransient: Bool = transient
}

fun kindOf(r: Result<Int>): String = match r {
    Ok(v) -> "ok $v"
    Err(e) -> e.message
}

fun main() {
    // Retry: transient errors are retried, others are not.
    var calls = 0
    let r1: Result<Int, Flaky> = resilience.retry(times = 4, delay = 1ms) {
        calls += 1
        if calls < 3 { Err(Flaky(true)) } else { Ok(calls) }
    }
    print("$r1 after $calls calls")
    calls = 0
    let r2: Result<Int, Flaky> = resilience.retry(times = 4, delay = 1ms) {
        calls += 1
        Err(Flaky(false))
    }
    print("$r2 after $calls calls")
    calls = 0
    let r3: Result<Int, Flaky> = resilience.retry(times = 3, delay = 1ms) {
        calls += 1
        Err(Flaky(true))
    }
    print("$r3 after $calls calls")
    calls = 0
    let r4: Result<Int, Flaky> = resilience.retry(times = 5, delay = 1ms, retryOn = { e -> not e.isTransient }) {
        calls += 1
        if calls < 2 { Err(Flaky(false)) } else { Ok(7) }
    }
    print("$r4 after $calls calls")
    // A trailing lambda after a positional argument, with defaults between.
    calls = 0
    let r5: Result<Int, Flaky> = resilience.retry(2) {
        calls += 1
        Err(Flaky(true))
    }
    print("$r5 after $calls calls")
    print(resilience.backoffDelay(1, 200ms, 2.0, 1s))
    print(resilience.backoffDelay(3, 200ms, 2.0, 1s))
    print(resilience.backoffDelay(10, 200ms, 2.0, 1s))

    // Time limits.
    print(kindOf(resilience.withTimeout(20ms) {
        sleep(10s)
        Ok(1)
    }))
    print(kindOf(resilience.withTimeout(5s) { Ok(2) }))

    // A circuit breaker.
    let breaker = Breaker(failures = 3, reset = 30ms)
    for i in 0..<3 {
        let r: Result<Int> = breaker.call { Err(Flaky(true)) }
    }
    print(breaker.state)
    print(kindOf(breaker.call { Ok(1) }))
    print("rejected ${breaker.rejected}")
    sleep(40ms)
    print(breaker.state)
    print(kindOf(breaker.call { Ok(5) }))
    print(breaker.state)
    breaker.trip()
    print(kindOf(breaker.call { Ok(6) }))
    breaker.closeCircuit()
    print(kindOf(breaker.call { Ok(7) }))

    // A rate limiter: a burst of 3 in an hour, then refused.
    let limiter = RateLimiter(permits = 3, per = 1h)
    var outcomes: List<String> = []
    for i in 0..<5 {
        outcomes.add(kindOf(limiter.call { Ok(i) }))
    }
    print(outcomes)
    print(limiter.available)
    let waiting = RateLimiter(permits = 2, per = 20ms, wait = true)
    var got = 0
    for i in 0..<6 {
        let r: Result<Int> = waiting.call { Ok(i) }
        if r.ok() != null {
            got += 1
        }
    }
    print("waited for $got")

    // A bulkhead: two run, one waits, the rest are refused.
    let bulkhead = Bulkhead(maxConcurrent = 2, maxWaiting = 1)
    let gate = Channel<Int>()
    var tasks: List<Task<String>> = []
    for i in 0..<2 {
        tasks.add(async {
            kindOf(bulkhead.call {
                gate.receive()
                Ok(i)
            })
        })
    }
    while bulkhead.active < 2 {
        sleep(1ms)
    }
    tasks.add(async { kindOf(bulkhead.call { Ok(9) }) })
    while bulkhead.waiting < 1 {
        sleep(1ms)
    }
    print(kindOf(bulkhead.call { Ok(10) }))
    gate.send(0)
    gate.send(0)
    var results: List<String> = []
    for t in tasks {
        results.add(await t)
    }
    print(results)
    print("${bulkhead.active} ${bulkhead.waiting}")
    print(ResilienceError(ResilienceErrorKind.TimedOut).isTransient)
}
```

```text
Ok(3) after 3 calls
Err(Flaky(transient=false)) after 1 calls
Err(Flaky(transient=true)) after 3 calls
Ok(7) after 2 calls
Err(Flaky(transient=true)) after 2 calls
PT0.2S
PT0.8S
PT1S
timed out: after PT0.02S
ok 2
Open
circuit open: after 3 failures
rejected 1
HalfOpen
ok 5
Closed
circuit open: after 3 failures
ok 7
[ok 0, ok 1, ok 2, rate limited: 3 per PT1H, rate limited: 3 per PT1H]
0
waited for 6
bulkhead full: 2 running
[ok 0, ok 1, ok 9]
0 0
true
```

Only errors whose `isTransient` is true are retried, unless you name the kinds to retry: `@Retry(on = ["Conflict"])` retries an error whose `kindName` is listed, transient or not, and nothing else. The standard library's errors name the variant of their `kind` field (`DbErrorKind.Conflict` is `"Conflict"`); your own error type names its kinds by overriding `kindName`. Put the breaker outside the retry, so that a retried call counts once, and give a retry a total time limit with `withTimeout` around it.

## Scheduling

`CronExpression.parse("30 9 * * MON-FRI")` reads cron expressions, including names, steps and `@hourly`, and gives their next times across time-zone changes. A `Scheduler` runs jobs on fibers at a fixed rate, once after a delay, or on a cron expression; failures are counted and logged, and overlapping runs are skipped.

```kotlin dovy preview
import dovy.schedule.{Scheduler}

var s = Scheduler()
s.every(5min, name = "refresh") { refreshRates() }
s.after(10s, name = "warm-up") { warmCaches() }
```

A `Scheduler` runs in each process and forgets what it was doing when the process stops. For work that must happen once whatever crashes (an email, an invoice), use [background jobs](../products/flow/flow/docs/jobs.md): Dovy-Flow, the `dovyflow` package, keeps them in Dovy-DB, added in your transaction, retried, and scheduled once however many processes run.

Cron expressions with ranges, steps, lists and names, their next times across a daylight-saving change, and jobs run at a fixed rate, once after a delay and on a cron line, with failures counted, an overlapping run skipped and a job stopping the scheduler from inside:

```kotlin dovy
import dovy.schedule.{CronExpression, Scheduler}
import dovy.time.{DateTime, TimeZone, Instant}
import dovy.sync.{Counter, CopyOnWriteList}
import dovy.observe.log
import dovy.observe.log.{Level}

fun nextOf(expression: String, from: String): String {
    let cron = match CronExpression.parse(expression) {
        Ok(c) -> c
        Err(e) -> return e.message
    }
    let at = DateTime.parse(from) ?? return "bad date"
    var out: List<String> = []
    var t = at
    for _ in 0..<3 {
        let n = cron.next(t) ?? break
        out.add(n.iso())
        t = n
    }
    return "$expression: $out"
}

fun main() {
    print(nextOf("*/15 * * * *", "2026-12-09T10:07:00"))
    print(nextOf("0 3 * * *", "2026-12-09T10:07:00"))
    print(nextOf("30 9 * * MON-FRI", "2026-12-11T10:00:00"))
    print(nextOf("0 0 1 JAN,JUL *", "2026-12-09T00:00:00"))
    print(nextOf("0 12 13 * 5", "2026-12-09T00:00:00"))
    print(nextOf("@hourly", "2026-12-31T23:30:00"))
    print(nextOf("0 0 29 2 *", "2026-03-01T00:00:00"))
    print(nextOf("0 0 30 2 *", "2026-03-01T00:00:00"))
    print(nextOf("5-10/2 1 * * 7", "2026-12-09T00:00:00"))
    print(nextOf("61 * * * *", "2026-12-09T00:00:00"))
    print(nextOf("* * *", "2026-12-09T00:00:00"))
    print(nextOf("0 0 * FOO *", "2026-12-09T00:00:00"))
    let c = match CronExpression.parse("0 9 * * 1") {
        Ok(x) -> x
        Err(e) -> fail(e.message)
    }
    print(c.matches(DateTime.parse("2026-12-14T09:00:00") ?? fail("date")))
    print(c.matches(DateTime.parse("2026-12-15T09:00:00") ?? fail("date")))
    // In Paris, 02:30 on 2027-03-28 does not exist: it runs at 03:00 local.
    let paris = TimeZone("Europe/Paris")
    let spring = CronExpression.parse("30 2 * * *").ok() ?? fail("cron")
    let after = Instant.parse("2027-03-27T12:00:00Z") ?? fail("instant")
    let first = spring.nextInstant(after, paris) ?? fail("none")
    let second = spring.nextInstant(first, paris) ?? fail("none")
    print("${first.inZone(paris).iso()} ${second.inZone(paris).iso()}")

    // Jobs on fibers, their failures logged under `schedule`.
    let logged = CopyOnWriteList<String>()
    log.setSink { r ->
        if r.level == Level.Error {
            logged.add(log.formatRecord(r, withTime = false))
        }
    }
    let ticks = Counter()
    let once = Counter()
    let failing = Counter()
    var s = Scheduler()
    s.every(5ms, name = "tick", times = 4) {
        ticks.increment()
    }
    s.after(10ms, name = "once") {
        once.increment()
    }
    s.every(5ms, name = "flaky", times = 3) {
        failing.increment()
        if failing.sum() % 2 == 1 {
            fail("odd run")
        }
    }
    s.every(3ms, name = "slow", initialDelay = 1ms, times = 2) {
        sleep(10ms)
    }
    let reports = s.run()
    for r in reports {
        let overlapped = if r.name == "slow" { ", overlapping runs skipped: ${r.skipped > 0}" } else { "" }
        print("${r.name}: ${r.runs} runs, ${r.failures} failures, last error: ${r.lastError}$overlapped")
    }
    print("${ticks.sum()} ${once.sum()} ${failing.sum()}")
    print(logged.snapshot())

    // Stopping from a job.
    var t = Scheduler()
    let control = t.control
    let seen = Counter()
    t.every(2ms, name = "forever") {
        seen.increment()
        if seen.sum() == 5 {
            control.stop()
        }
    }
    t.cron("0 0 1 1 *", zone = "Europe/Paris", name = "new year") {
        print("happy new year")
    }
    let stopped = t.run()
    print("${stopped[0].runs} ${stopped[1].runs} ${control.isStopped}")
}
```

```text
*/15 * * * *: [2026-12-09T10:15:00, 2026-12-09T10:30:00, 2026-12-09T10:45:00]
0 3 * * *: [2026-12-10T03:00:00, 2026-12-11T03:00:00, 2026-12-12T03:00:00]
30 9 * * MON-FRI: [2026-12-14T09:30:00, 2026-12-15T09:30:00, 2026-12-16T09:30:00]
0 0 1 JAN,JUL *: [2027-01-01T00:00:00, 2027-07-01T00:00:00, 2028-01-01T00:00:00]
0 12 13 * 5: [2026-12-11T12:00:00, 2026-12-13T12:00:00, 2026-12-18T12:00:00]
@hourly: [2027-01-01T00:00:00, 2027-01-01T01:00:00, 2027-01-01T02:00:00]
0 0 29 2 *: [2028-02-29T00:00:00, 2032-02-29T00:00:00, 2036-02-29T00:00:00]
0 0 30 2 *: []
5-10/2 1 * * 7: [2026-12-13T01:05:00, 2026-12-13T01:07:00, 2026-12-13T01:09:00]
bad cron expression `61 * * * *`: `61` is outside 0-59 in the minute field
bad cron expression `* * *`: it needs five fields, minute hour day month weekday, not 3
bad cron expression `0 0 * FOO *`: `FOO` is not a value of the month field
true
false
2027-03-28T03:30:00+02:00[Europe/Paris] 2027-03-29T02:30:00+02:00[Europe/Paris]
tick: 4 runs, 0 failures, last error: 
once: 1 runs, 0 failures, last error: 
flaky: 3 runs, 2 failures, last error: odd run
slow: 2 runs, 0 failures, last error: , overlapping runs skipped: true
4 1 3
[ERROR schedule: job failed job=flaky error="odd run", ERROR schedule: job failed job=flaky error="odd run"]
5 0 true
```

### Batch jobs

The `batch` package (`src/packages/batch`) is for long work over many items: an import, a nightly calculation, a migration of data. It reads, processes and writes in chunks. Each chunk is one transaction, which also records how far the job got.

```kotlin dovy preview
import dovy.batch

let job = batch.Job("import-customers", db, params = "2026-12.csv")
    .chunks("load",
        read = batch.lines("2026-12.csv"),
        process = { line -> parseCustomer(line) },
        write = { customers -> saveAll(customers) },
        size = 500,
        skipLimit = 20)
    .task("totals") { refreshTotals() }

let report = job.run()?
print("${report.steps[0].written} written, ${report.steps[0].skipped} skipped")
for s in job.skipped()? {
    print("${s.item}: ${s.error}")
}
```

If the program stops half-way, run it again: it goes on after the last chunk, and nothing is written twice in the job's database. A line that cannot be parsed or saved is skipped and kept with its error, until there are more than `skipLimit`. The same job with other `params` is another run, and a run that is done is not done again unless you ask, with `run(again = true)`.

`read` can be `batch.lines` (a file), `batch.rows` (a query, by a key that grows), `batch.items` (a list), or your own function. What `write` does outside the database, such as calling a service, may happen again after a crash, so make it safe to repeat.

### The outbox: messages sent with a change

Saving an order and telling another system about it are two steps, and a crash between them loses one. The `outbox` package (`src/packages/outbox`) saves the message in the same transaction, and a relay sends it after:

```kotlin dovy preview
import dovy.outbox

outbox.prepare(db)?                       // once, at start-up

db.transaction {
    orders.insert(order)?
    outbox.add(db, "orders", OrderPlaced(order.id, order.total), key = "${order.id}")
}?

// On a connection of its own, in this program or another:
outbox.Relay(relayDb, send = { m -> broker.send(m.topic, m.key, m.payload) }).run()
```

A message can arrive twice, after a crash, with the same `m.id`: have the receiver ignore an id it has seen. Messages of one topic and key arrive in the order they were added. For work your own program does later, use [background jobs](../products/flow/flow/docs/jobs.md) instead.

### Keys and values in your database

Sessions, carts and saved answers are often kept in a key-value store beside the database. The `kv` package (`src/packages/kv`) keeps them in the database you have, PostgreSQL, MySQL, SQLite or Dovy-DB, so they change in the same transaction as your rows:

```kotlin dovy preview
import dovy.kv

@Derive(Json)
value Cart(pub items: List<String>, pub total: Int)

kv.prepare(db)?                           // once, at start-up

let carts = kv.KeyValues<Cart>(db, "carts")
carts.put("ada", Cart(["pen"], 3), ttl = 30min)?
let cart = carts.get("ada")?              // null when missing or expired
```

`putIfAbsent` gives a key to one caller only, `compareAndSet` changes a value that is still the one you read, and `expire` gives a key a new end. `scan("user:")` lists the keys with a prefix in order, a page at a time: pass the last key you got as `after`. A key that has expired reads as missing at once; call `kv.purge(db)` now and then to free its row.

Each read is a query. For values read many times a second, put a [cache](#caches) in front.

### Vectors, places, graphs and time series in your database

Four more packages keep other kinds of data in the database you have, in its transactions and with no extension to install. Each has a `prepare(db)` to call once at start-up:

```kotlin dovy preview
import dovy.vector
import dovy.geo
import dovy.graph
import dovy.timeseries

// The notes whose meaning is nearest: exact, by cosine unless you choose.
let notes = vector.Vectors<Note>(db, "notes", dims = 384)
notes.put("n1", embed(text), Note("Groceries"))?
let hits = notes.nearest(embed("what to buy"), 5)?

// The shops within 2 km, nearest first.
let shops = geo.Places<Shop>(db, "shops")
shops.put("s1", geo.Point(48.8566, 2.3522), Shop("Seine"))?
let near = shops.within(geo.Point(48.86, 2.35), 2000.0)?

// Who knows whom, and through whom.
let people = graph.Graph<Person, Since>(db, "people")
people.addEdge("ada", "knows", "bob", Since(2024))?
let way = people.shortestPath("ada", "eve", maxDepth = 6)?

// The average of each hour, and 90 days kept.
let metrics = timeseries.TimeSeries(db, "metrics")
metrics.append("cpu", Instant.now(), 0.42)?
let hours = metrics.aggregate("cpu", from, until, 1h, timeseries.Aggregate.Avg)?
metrics.dropBefore(Instant.now() - 90.days)?
```

- `vector` measures every vector of its space at each search, so it suits tens of thousands of them. For more, use Dovy-DB's vector index.
- `geo` also finds the `nearest`, what is `inBox` and what is `inPolygon`. It reads only the cells around the place asked about.
- `graph` has `neighbours`, `reachable` and `shortestPath`, each in one direction or both. A walk asks the database at least once for each step.
- `timeseries` folds buckets by average, sum, count, smallest, largest, first or last, and `downsample` keeps the result as another series.

## Events

A `Topic<T>` carries events of one type inside a program. `publish` returns at once and runs each handler on its own fiber, `publishAndWait` waits for them, a failing handler does not stop the others, and a subscription can be cancelled.

```kotlin dovy preview
import dovy.events.{Topic}

value OrderPlaced(pub orderId: Int, pub total: Int)

let placed = Topic<OrderPlaced>()
placed.subscribe { e -> sendConfirmation(e.orderId) }
placed.publish(OrderPlaced(1, 30))
```

Handlers run on fibers of the task scope around `publish`, so a scope that joins waits for them. The program below cancels a subscription, keeps going past a failing handler, and publishes from eight fibers at once:

```kotlin dovy
import dovy.events.{Topic}
import dovy.sync.{Counter, CopyOnWriteList}

value OrderPlaced(pub orderId: Int, pub total: Int)

// `publish` returns at once; the handlers run in the scope around it.
fun delivered(body: () -> Unit) {
    let scope = TaskScope()
    scope.within(body)
    scope.join()
}

fun main() {
    let placed = Topic<OrderPlaced>()
    let mails = CopyOnWriteList<String>()
    let revenue = Counter()
    placed.subscribe { e -> mails.add("confirm ${e.orderId}") }
    let audit = placed.subscribe { e -> revenue.add(e.total) }
    print(placed.subscribers)
    delivered { placed.publish(OrderPlaced(1, 30)) }
    print(placed.failed)
    print(placed.publishAndWait(OrderPlaced(2, 12)).ok() != null)
    print("${mails.snapshot().contains("confirm 1")} ${mails.snapshot().contains("confirm 2")} ${revenue.sum()}")
    print(audit.cancel())
    print(audit.cancel())
    delivered { placed.publish(OrderPlaced(3, 100)) }
    print("${mails.count} ${revenue.sum()} ${placed.delivered}")

    // A failing handler does not stop the others.
    placed.subscribe { e ->
        if e.total > 50 {
            fail("too big: ${e.total}")
        }
    }
    delivered { placed.publish(OrderPlaced(4, 60)) }
    print(placed.failed)
    match placed.publishAndWait(OrderPlaced(5, 70)) {
        Ok(_) -> print("no failure")
        Err(f) -> print("failed: ${f.message}")
    }
    print("${mails.count} ${placed.failed}")

    // Publishing from many fibers at once.
    let count = Counter()
    let ticks = Topic<Int>()
    ticks.subscribe { n -> count.add(n) }
    delivered {
        var tasks: List<Task<Unit>> = []
        for w in 0..<8 {
            tasks.add(async {
                for i in 0..<10 {
                    ticks.publish(1)
                }
            })
        }
        for t in tasks {
            await t
        }
    }
    print(count.sum())
}
```

```text
2
0
true
true true 42
true
false
3 42 5
1
failed: too big: 70
5 2
80
```

## Caches

`Cache<K, V>(size = …)` evicts the least recently used entries past a size and can expire them after a time to live. `getOrLoad` loads each missing key once, even when many fibers ask at the same time, `getOrTry` keeps only successful loads, and `cache.memoize` caches a function.

```kotlin dovy preview
import dovy.caching
import dovy.caching.{Cache}

let squares = Cache<Int, Int>(size = 1000)
let v = squares.getOrLoad(12) { 12 * 12 }
let slowSquare = cache.memoize(size = 10) { n: Int -> n * n }
```

Eviction by size, expiry after a time to live, loads kept only when they succeed, statistics, one load for eight fibers asking for the same keys, and a memoized function:

```kotlin dovy
import dovy.caching
import dovy.caching.{Cache}
import dovy.sync.{Counter}

value Failed(pub why: String) : Error {
    pub get message: String = why
}

fun main() {
    let c = Cache<String, Int>(size = 3)
    c["a"] = 1
    c["b"] = 2
    c["c"] = 3
    print(c.get("a"))
    c["d"] = 4
    print("${c.keys} ${c.get("b")} ${c.count}")
    print(c.stats())
    print(c.invalidate("a"))
    print(c.invalidate("a"))
    print(c.keys)

    let loads = Counter()
    let squares = Cache<Int, Int>()
    var total = 0
    for i in [3, 4, 3, 3, 4, 5] {
        total += squares.getOrLoad(i) {
            loads.increment()
            i * i
        }
    }
    print("$total ${loads.sum()} ${squares.stats().hits} ${squares.stats().hitRate}")

    // Only `Ok` results are kept.
    var attempts = 0
    let texts = Cache<String, String>()
    for _ in 0..<3 {
        let r = texts.getOrTry("k") {
            attempts += 1
            let out: Result<String, Failed> = if attempts < 2 { Err(Failed("down")) } else { Ok("up $attempts") }
            out
        }
        print(r)
    }
    print(attempts)

    // Expiry.
    let short = Cache<String, Int>(ttl = 30ms)
    short["x"] = 1
    short.put("forever", 2, ttl = 1h)
    print("${short.get("x")} ${short.get("forever")}")
    sleep(40ms)
    print("${short.get("x")} ${short.get("forever")} ${short.stats().expirations}")
    short["y"] = 3
    sleep(40ms)
    print("${short.purgeExpired()} ${short.count}")

    // Shared between fibers.
    let shared = Cache<Int, Int>(size = 100)
    let computed = Counter()
    var tasks: List<Task<Int>> = []
    for w in 0..<8 {
        tasks.add(async {
            var sum = 0
            for i in 0..<50 {
                sum += shared.getOrLoad(i) {
                    computed.increment()
                    i * 2
                }
            }
            sum
        })
    }
    var sums: List<Int> = []
    for t in tasks {
        sums.add(await t)
    }
    print("$sums ${shared.count} ${computed.sum()}")

    let slowSquare = cache.memoize(size = 10) { n: Int -> n * n }
    print("${slowSquare(7)} ${slowSquare(7)}")
}
```

```text
1
[c, a, d] null 3
CacheStats(hits=1, misses=1, evictions=1, expirations=0, size=3)
true
false
[c, d]
84 3 3 0.5
Err(Failed(why=down))
Ok(up 2)
Ok(up 2)
2
1 2
null 2 1
1 1
[2450, 2450, 2450, 2450, 2450, 2450, 2450, 2450] 50 50
49 49
```

## Time

The `time` package has instants, durations, dates and date-times, time zones from the embedded tz database, and formatting in several locales. Durations have literals: `30ms`, `5s`, `10min`, `2h`.

Time zones come from the embedded database, so a program gives the same answer on every machine. Zoned dates and times, a daylight-saving gap and overlap resolved with `ambiguous`, and exact against calendar arithmetic:

```kotlin dovy
import dovy.time.{Instant, Date, Time, DateTime, Period, TimeZone, ZonedDateTime, Ambiguous}

fun main() {
    let paris = TimeZone("Europe/Paris")
    let summer = Instant.parse("2026-07-01T12:00:00Z") ?? return
    let winter = Instant.parse("2026-01-15T12:00:00Z") ?? return
    print("${paris.offsetAt(summer)} ${paris.abbreviationAt(summer)} ${paris.isDaylightSaving(summer)}")
    print("${paris.offsetAt(winter)} ${paris.abbreviationAt(winter)} ${paris.isDaylightSaving(winter)}")
    print(summer.inZone(paris))
    print(summer.atZone("America/New_York"))
    print(summer.atZone("Asia/Kolkata"))
    print(summer.atZone("Asia/Kathmandu"))
    print(summer.atZone("Australia/Lord_Howe"))
    // Southern hemisphere, and years past the last listed change.
    print(Instant.parse("2050-01-15T00:00:00Z")?.atZone("Australia/Sydney"))
    print(Instant.parse("2099-07-15T00:00:00Z")?.atZone("America/Santiago"))
    // History: before standard time, and a zone that changed its offset.
    print(Instant.parse("1890-01-01T00:00:00Z")?.atZone("Europe/Paris"))
    print(Instant.parse("1995-06-01T00:00:00Z")?.atZone("Pacific/Kiritimati"))
    print(Instant.parse("1994-12-30T00:00:00Z")?.atZone("Pacific/Kiritimati"))

    // A gap: 02:30 does not exist in Paris on 29 March 2026.
    let gap = DateTime(Date(2026, 3, 29), Time(2, 30))
    print(gap.atZone("Europe/Paris"))
    print(gap.atZone("Europe/Paris", ambiguous = Ambiguous.Later))
    // An overlap: 02:30 happens twice on 25 October 2026.
    let overlap = DateTime(Date(2026, 10, 25), Time(2, 30))
    print(overlap.atZone("Europe/Paris"))
    print(overlap.atZone("Europe/Paris", ambiguous = Ambiguous.Later))
    print(overlap.atZone("Europe/Paris").toInstant() < overlap.atZone("Europe/Paris", ambiguous = Ambiguous.Later).toInstant())

    // Exact time and calendar time differ across a change.
    let evening = DateTime(Date(2026, 3, 28), Time(20, 0)).atZone("Europe/Paris")
    print(evening + 24h)
    print(evening.plus(Period(days = 1)))
    print((evening.plus(Period(days = 1)) - evening).hours)
    print(evening.withZone("Asia/Tokyo"))
    print(evening.withZone("Asia/Tokyo") == evening)
    print(evening.withZone("Asia/Tokyo").compare(evening))

    // Transitions.
    print(paris.nextTransition(summer))
    print(paris.nextTransition(Instant.parse("2080-12-01T00:00:00Z") ?? return))
    print(TimeZone("Asia/Tokyo").nextTransition(summer))
    print("${TimeZone("Asia/Tokyo").isFixed} ${TimeZone("+05:30").isFixed} ${paris.isFixed}")

    // Fixed offsets and UTC.
    print(summer.atZone("+05:30"))
    print(summer.atZone("-03"))
    print(summer.atZone("UTC"))
    print(summer.inZone(TimeZone.ofOffset(-(9h + 30min))))
    print(TimeZone.utc().offsetAt(summer))

    // Names that are not zones.
    print(TimeZone.of("Mars/Olympus_Mons"))
    print(TimeZone.of("Europe/Paris")?.id)
    print(TimeZone.of("+19:00"))
    print(TimeZone.problem("europe/paris"))
    print(TimeZone.problem("Asia/Tokio"))
    print(TimeZone.ids().contains("America/Argentina/Buenos_Aires"))

    // ISO 8601 text with the zone's name.
    print(ZonedDateTime.parse("2026-12-09T10:15:30+01:00[Europe/Paris]"))
    print(ZonedDateTime.parse("2026-12-09T10:15:30+02:00[Europe/Paris]"))
    print(ZonedDateTime.parse("2026-12-09T10:15:30[America/Chicago]"))
    print(ZonedDateTime.parse("2026-12-09T09:15:30Z"))
    print(ZonedDateTime.parse("2026-12-09T10:15:30.5-04:00"))
    print(ZonedDateTime.parse("2026-12-09T10:15:30"))
    let z = ZonedDateTime.parse("2026-07-04T09:00:00-04:00[America/New_York]") ?? return
    print("${z.date} ${z.time} ${z.offset} ${z.abbreviation} ${z.isDaylightSaving} ${z.toInstant()}")
}
```

```text
PT2H CEST true
PT1H CET false
2026-07-01T14:00:00+02:00[Europe/Paris]
2026-07-01T08:00:00-04:00[America/New_York]
2026-07-01T17:30:00+05:30[Asia/Kolkata]
2026-07-01T17:45:00+05:45[Asia/Kathmandu]
2026-07-01T22:30:00+10:30[Australia/Lord_Howe]
2050-01-15T11:00:00+11:00[Australia/Sydney]
2099-07-14T20:00:00-04:00[America/Santiago]
1890-01-01T00:09:21+00:09:21[Europe/Paris]
1995-06-01T14:00:00+14:00[Pacific/Kiritimati]
1994-12-29T14:00:00-10:00[Pacific/Kiritimati]
2026-03-29T03:30:00+02:00[Europe/Paris]
2026-03-29T01:30:00+01:00[Europe/Paris]
2026-10-25T02:30:00+02:00[Europe/Paris]
2026-10-25T02:30:00+01:00[Europe/Paris]
true
2026-03-29T21:00:00+02:00[Europe/Paris]
2026-03-29T20:00:00+02:00[Europe/Paris]
23
2026-03-29T04:00:00+09:00[Asia/Tokyo]
false
0
2026-10-25T01:00:00Z
2081-03-30T01:00:00Z
null
false true false
2026-07-01T17:30:00+05:30
2026-07-01T09:00:00-03:00
2026-07-01T12:00:00Z
2026-07-01T02:30:00-09:30
PT0S
null
Europe/Paris
null
"europe/paris" is not in the IANA database 2026f; did you mean "Europe/Paris"?
"Asia/Tokio" is not in the IANA database 2026f; did you mean "Asia/Tokyo"?
true
2026-12-09T10:15:30+01:00[Europe/Paris]
null
2026-12-09T10:15:30-06:00[America/Chicago]
2026-12-09T09:15:30Z
2026-12-09T10:15:30.5-04:00
null
2026-07-04 09:00:00 -PT4H EDT true 2026-07-04T13:00:00Z
```

## Pitfalls

- **Encoding a type is compiled, not reflected.** A field added to a type is encoded at once; a field renamed changes the JSON unless it keeps its old name with `@Name`. Keep `@Strict` for inputs you control, since it refuses fields that newer clients may send.
- **A constructor fails on a broken constraint.** `Order(qty = n)` stops like `require` when `n` breaks a constraint of `qty`. When `n` comes from outside, use `Order.checked(qty = n)`, which gives a `Result`.
- **Retry only what can succeed later.** A retry around a call that is not idempotent (a payment, an email) can do it twice; give such calls an idempotency key, or retry only the read that checks whether it happened.
- **A breaker per dependency, not per call site.** Two breakers on the same service each need their own failures before opening.
- **Event handlers run later.** `publish` returns before the handlers run; use `publishAndWait` when the next step needs their effects.
- **Scheduled jobs skip, they do not queue.** A run that is still going when the next is due makes the scheduler skip that run and count it; a job that must never be skipped needs a queue (see [producer and consumer](21-producer-consumer.md)).
- **Caches hold values, not a snapshot.** A cached mutable object is shared by every reader; cache values or copies.
- **Keep times as instants, show them in zones.** Store and compare `Instant`s; convert to a `ZonedDateTime` only to show a time or to do calendar arithmetic, since a local time can fall in a gap or an overlap.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.

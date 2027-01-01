# Security and cryptography

Dovy removes whole classes of security bugs by construction: memory is managed safely, integer overflow and out-of-range indexes stop the program instead of corrupting it, data races do not compile, SQL is built with parameters, and secrets marked `@Hidden` never appear in logs, `print` or error messages. For the rest, the standard library has modern cryptography and TLS written over a reviewed library, and the toolchain signs and describes what it builds.

What is guaranteed for each class of memory bug, with its rule and tests, and how that maps to the U.S. guidance on memory-safe languages, is in [Memory safety](29-memory-safety.md). This guide covers what the language guarantees, how to handle passwords, secrets and encryption correctly, input validation, TLS, and the supply chain, with complete programs. Every program on this page is part of the compiler's test suite and prints what is shown under it, except where its output is random (then the program prints only what does not change).

## Threats and what stops them

| Threat | In C, C++ or unchecked code | In Dovy |
|---|---|---|
| Buffer overflow, use after free, double free | Memory corruption, remote code execution | Cannot happen in safe code: bounds are checked, memory is reference counted, `unsafe` blocks are explicit and searchable |
| Integer overflow | Wraps silently, often into a too-small allocation | Stops the computation with a failure; `wrappingAdd`, `checkedAdd` and `saturatingAdd` (and the same for `Sub` and `Mul`) say so when another behaviour is wanted |
| Data race | Corrupted state, broken invariants | Does not compile ([concurrency](09-concurrency.md)) |
| SQL injection | String concatenation into queries | Parameters are sent apart from the SQL text; repositories generate parameterized queries |
| Header injection (response splitting) | A visitor's text with a line break adds a header, such as a cookie | A header's name and value cannot hold a line break: `withHeader` fails on one |
| One bad request stopping the service | A crash in one handler ends the process | A failure in a handler answers 500 and is logged; the server goes on |
| Secrets in logs | A `toString` that prints a password | `@Hidden` fields are left out of `show`, logs, error messages and `config.explain` |
| Secrets in stored or sent data | A serializer that writes every field | `@Skip` fields are left out of every format, the binary ones included, and take their default when read; `@Skip(on = Encode)` reads a password and never writes it back, `@Skip(on = Decode)` never takes a role from the client |
| Weak or home-made cryptography | Custom primitives, ECB mode, MD5 | `crypto` binds AWS-LC; old algorithms live in `crypto.legacy` so they stand out in review |
| Timing attacks on comparisons | `==` on a MAC returns early | `crypto.equal` compares in constant time |
| Untrusted input | Hand-written checks, forgotten on one path | Validation annotations checked when JSON, CSV, XML or configuration is decoded |
| Tampered dependencies or builds | Unpinned downloads | Lock file with checksums, signed outputs, a bill of materials, provenance |

## Safety by construction

Arithmetic that overflows and an index out of range are failures: the program stops that computation (or a `catchFailure` around it receives the failure) instead of going on with a wrong value or reading memory it should not.

```kotlin dovy
fun total(prices: List<Int>, quantity: Int): Int = prices.fold(0) { a, p -> a + p * quantity }

fun main() {
    // Overflow stops the computation instead of wrapping around to a
    // small or negative price.
    let sum = catchFailure { total([3_000_000_000_000_000_000, 2], 4) }
    match sum {
        Ok(t) -> print("total $t")
        Err(f) -> print("refused: ${f.message}")
    }
    // An index out of range is a failure, never a read of other memory.
    let names = ["ada", "bob"]
    let sixth = catchFailure { names[5] }
    match sixth {
        Ok(n) -> print(n)
        Err(f) -> print("refused: ${f.message}")
    }
}
```

```text
refused: integer overflow
refused: index out of range
```


A failure is not a crash of the whole server: a request handler that fails answers 500 and the server goes on serving. What it never does is continue with a corrupted value.

## Storing passwords

Never store a password, and never store a plain hash of one: a fast hash is brute-forced in hours. Store a slow, salted derivation, and compare in constant time.

```kotlin dovy
import dovy.crypto
import dovy.crypto.{CryptoError}

// What is stored for a user: never the password itself.
value Credential(pub user: String, @Hidden pub salt: Bytes, @Hidden pub hash: Bytes)

const ITERATIONS = 600_000

fun hashPassword(password: String, salt: Bytes): Result<Bytes, CryptoError> =
    crypto.pbkdf2(password.bytes(), salt, ITERATIONS, 32)

fun register(user: String, password: String): Result<Credential, CryptoError> {
    let salt = crypto.random(16)                  // a new salt per user
    return Ok(Credential(user, salt, hashPassword(password, salt)?))
}

fun check(c: Credential, attempt: String): Result<Bool, CryptoError> {
    let candidate = hashPassword(attempt, c.salt)?
    return Ok(crypto.equal(candidate, c.hash))    // constant time: no timing leak
}

fun main(): Result<Unit, CryptoError> {
    let ada = register("ada", "correct horse battery staple")?
    print(ada)                                    // @Hidden: the hash is not shown
    print(check(ada, "correct horse battery staple")?)
    print(check(ada, "Correct horse battery staple")?)
    let again = register("ada", "correct horse battery staple")?
    print("same password, same hash: ${again.hash == ada.hash}")
    return Ok(Unit)
}
```

```text
Credential(user=ada)
true
false
same password, same hash: false
```


- **A random salt per user** makes the same password hash differently for two users, so one cracked hash does not reveal the others, and precomputed tables are useless.
- **Many iterations** make each guess slow. 600,000 iterations of PBKDF2-SHA-256 follows current OWASP guidance; raise it as hardware gets faster, and rehash on the next login.
- **`crypto.equal`** takes the same time whether the first byte or the last differs, so an attacker cannot learn the hash byte by byte from response times.
- **`@Hidden`** keeps the hash and salt out of `print`, logs and error messages, even when the whole value is printed while debugging.

## Who may call what

The `security` package says who is calling, and the rules written on your routes say what they may do. `Security([...]).protect(api)` puts it in front of the routes; each `Authenticator` reads the caller from a request.

```kotlin dovy
import dovy.http.{Request, Headers}
import dovy.web
import dovy.security.{Security, Principal, Authenticator, Authentication, Auth, Public, Allow}

value Order(pub id: Int, pub customerId: String, pub total: Int)

@Controller("/orders")
@Auth                                       // every route needs a caller who has signed in
shared class OrderApi() {
    @Get("/{id}")
    @Allow(owner = "order.customerId")      // and here, the customer whose order it is
    fun find(id: Int): Order? = Order(id, "ana", 40)

    @Post("/{id}/refund")
    @Auth(role = "support")
    fun refund(id: Int, by: Principal): String = "refunded $id by ${by.id}"

    @Get("/health/live")
    @Public                                 // the one route that opts out, visibly
    fun live(): String = "ok"
}

// Stands for a real way in: the caller's name in a header proves nothing.
fun byHeader(): Authenticator = Authenticator("demo", { request ->
    match request.header("X-Demo-User") {
        null -> Authentication.Nobody
        "ana" -> Authentication.Known(Principal("ana"))
        "sam" -> Authentication.Known(Principal("sam", roles = Set.of(["support"])))
        _ -> Authentication.Refused("no such user")
    }
})

fun main() {
    let app = Security([byHeader()], onEvent = { e -> print("  audit: ${e.kind} ${e.on}, ${e.reason}") }).protect(OrderApi())
    let ask = { method: String, path: String, user: String ->
        let headers = if user == "" { Headers() } else { Headers().with("X-Demo-User", user) }
        let status = app.handle(Request(method, path, headers = headers)).status
        print("$method $path by ${if user == "" then "nobody" else user}: $status")
    }
    ask("GET", "/orders/health/live", "")
    ask("GET", "/orders/7", "")
    ask("GET", "/orders/7", "ana")
    ask("GET", "/orders/7", "sam")
    ask("POST", "/orders/7/refund", "ana")
    ask("POST", "/orders/7/refund", "sam")
}
```

```text
GET /orders/health/live by nobody: 200
  audit: Denied GET /orders/7, signed in
GET /orders/7 by nobody: 401
GET /orders/7 by ana: 200
  audit: Denied GET /orders/7, owner order.customerId
GET /orders/7 by sam: 403
  audit: Denied POST /orders/7/refund, signed in, role support
POST /orders/7/refund by ana: 403
POST /orders/7/refund by sam: 200
```

- **A route without a rule does not compile.** In a program that imports `security`, every route of a controller has `@Auth`, `@Allow` or `@Public`, on itself or on its class. For routes written by hand, `security.Routes` takes the rule as an argument: `Routes().add(orders).get("/health", Rule.public()) { ... }`.
- **The rule is checked first**, before the path, the body or anything else of the request is read, for WebSocket, event-stream and streamed routes too. Nobody signed in is 401, and a caller who may not is 403. The answer never says why; the reason goes to `onEvent`, or to the log under `security`.
- **A credential that is not valid is refused everywhere**, on public routes too. A request with no credential is simply nobody's.
- **A server refuses to start** on a controller with rules that no `Security` stands in front of, so forgetting `protect` is found at once.
- **`Principal.current()`** gives the caller in any function the route calls and in the tasks it starts. A route may also take `by: Principal`, or `by: Principal?` when it is public.
- **Beyond HTTP.** `@Auth` on any other function, or on a class for its `pub` methods, checks the caller in context before the body runs. The function returns `Err(Denied)` when its result can hold any error, and fails otherwise. `actingAs(principal) { ... }` runs a job or a message for a caller you checked another way.
- **Your own rule** is a function: `@Allow(rule = "canRefund")` calls `fun canRefund(by: Principal, id: Int): Bool` with the route's parameters of the same names. The compiler checks the names.

### Rows that belong to someone

`@Owned` on a table's type makes its repository work on the rows of the caller only. Other people's rows are not found, not counted, not changed and not deleted, whichever method you call.

```kotlin dovy
import dovy.security
import dovy.security.{Owned, Principal, actingAs, asSystem}
import dovy.sql
import dovy.sql.{Migration}

@Table("orders")
@Owned(by = "customer")
value Order(@Id id: Int, customer: String, item: String)

@Repository
trait Orders : sql.Crud<Order, Int> {
    fun findByItem(item: String): Result<List<Order>>
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table orders (id integer primary key, customer text, item text)")])?
    let orders = OrdersImpl(db)

    actingAs(Principal("ana")) { orders.insert(Order(1, "ana", "pen")) }?
    actingAs<Result<Unit>>(Principal("bob")) {
        orders.insert(Order(2, "bob", "pen"))?
        print(orders.findByItem("pen")?)
        print(orders.find(1)?)
        match orders.insert(Order(3, "ana", "ink")) {
            Ok(_) -> print("written")
            Err(e) -> print(e.message)
        }
        Ok(())
    }?
    print(asSystem("the monthly report") { orders.count() }?)
    return Ok(())
}
```

```text
[Order(id=2, customer=bob, item=pen)]
null
you may not do this
2
```

In a protected route the caller is whoever signed in, so you write no `actingAs`. `asSystem` is for work over everybody's rows, and each use goes to the log with its reason. An administrator uses it too: no role gives a pass here.

The field is a `String` or an `Int` that holds the caller's `id`. The rule covers the repository of that type and the relations that load it. SQL that you write yourself is yours to filter: an `@Query` method on an owned type answers only inside `asSystem`, and `db.query(...)` is not checked.

### Bearer tokens

An API whose callers sign in elsewhere takes their JSON Web Tokens. A `JwtVerifier` says whose tokens it accepts, for which API and signed how; `bearer` makes it a way in.

```kotlin dovy
import dovy.crypto
import dovy.http.{Request, Response, Headers}
import dovy.format.json.{JsonValue, JsonMember}
import dovy.security.{Security, Principal, Routes, Rule, JwtVerifier, JwtAlgorithm, JwtSigner, JwtRefused, KeySource, bearer}
import dovy.time.{Instant}

fun main(): Result<Unit, JwtRefused> {
    // In production: `KeySource.discover("https://login.example.com")` and
    // `JwtAlgorithm.Rs256`. Here the program signs tokens for itself.
    let signer = JwtSigner.fromSecret(JwtAlgorithm.Hs256, crypto.random(32))?
    let tokens = JwtVerifier(
        issuer = "https://login.example.com",
        audience = "orders-api",
        algorithm = JwtAlgorithm.Hs256,
        keys = KeySource.of([signer.verifyingKey()?])
    )
    let app = Security([bearer(tokens)], onEvent = { e -> print("  audit: ${e.reason}") }).protect(
        Routes().get("/orders", Rule.withScope("orders:read")) { _ -> Response.text("orders of ${Principal.current()?.id ?? "?"}") }
    )
    let now = Instant.now().nanos / 1_000_000_000
    let tokenFor = { audience: String, expires: Int ->
        signer.sign([
            JsonMember("iss", JsonValue.Str("https://login.example.com")),
            JsonMember("aud", JsonValue.Str(audience)),
            JsonMember("sub", JsonValue.Str("ana")),
            JsonMember("scope", JsonValue.Str("orders:read")),
            JsonMember("exp", JsonValue.Integer(expires))
        ])
    }
    for token in [tokenFor("orders-api", now + 300)?, tokenFor("billing-api", now + 300)?, tokenFor("orders-api", now - 300)?, "e30.e30."] {
        let r = app.handle(Request("GET", "/orders", headers = Headers().with("Authorization", "Bearer $token")))
        print("${r.status} ${if r.status == 200 then r.bodyText().ok() ?? "" else "refused"}")
    }
    return Ok(Unit)
}
```

```text
200 orders of ana
  audit: bearer: made for another audience
401 refused
  audit: bearer: expired
401 refused
  audit: bearer: signed with nothing named, not HS256
401 refused
```

- **The algorithm is yours, not the token's.** A token whose header names another is refused before any key is looked at, `none` included, and a public key can never serve as an HMAC secret.
- **`KeySource.discover(issuer)`** reads the issuer's keys from its OpenID Connect discovery document, over `https` only. It fetches them again every 15 minutes and when a token names a new key, so rotation needs nothing from you, and at most once in 30 seconds, so made-up key names cannot flood the issuer. `KeySource.at(url)` takes the address of a key set.
- **Issuer, audience, subject and expiry are required** in every token. The clocks may differ by a minute, or up to five with `skew`.
- **When the keys cannot be had** the keys already held serve for a day; without any, the answer is 503, never an accepted token.
- **Roles** come from the claim `roles`, or the one you name: `bearer(tokens, roles = "realm_access.roles")`. Scopes come from `scope` or `scp`.

**Tokens that are not JWTs** are asked about at the issuer: `introspected(Introspection("https://login.example.com/introspect", clientId, secret, audience = "orders-api"))` in place of `bearer(...)`. An answer serves for 30 seconds, so a token revoked there stops working within that time.

### Sessions

A site whose visitors use a browser signs them in once and remembers them with a cookie. `signIn` begins a session when you have checked who it is, and `signOut` ends it.

```kotlin dovy
import dovy.http.{Request, Response, Headers}
import dovy.security.{Security, Principal, Routes, Rule, Sessions, memorySessions}

fun main() {
    let sessions = Sessions(memorySessions(), idle = 20min, absolute = 8h)
    let app = Security([sessions.authenticator()]).protect(
        Routes()
            .post("/sign-in", Rule.public()) { request ->
                // Check the password here, then:
                sessions.signIn(request, Principal("ana"), Response.text("welcome"))
            }
            .post("/sign-out", Rule.signedIn()) { request -> sessions.signOut(request, Response.text("bye")) }
            .get("/me", Rule.signedIn()) { _ -> Response.text("hello ${Principal.current()?.id ?? ""}") }
    )

    // A browser on the site's own page signs in, and its cookie comes back.
    let own = Headers().with("Sec-Fetch-Site", "same-origin")
    let welcome = app.handle(Request("POST", "/sign-in", headers = own))
    let cookie = (welcome.header("Set-Cookie") ?? "").split(";")
    print((welcome.header("Set-Cookie") ?? "").replace(cookie[0], "<the cookie>"))
    let ana = own.with("Cookie", cookie[0])
    print(app.handle(Request("GET", "/me", headers = ana)).bodyText())

    // A page of another site has the browser send the same cookie.
    let evil = Headers().with("Origin", "https://evil.example").with("Cookie", cookie[0])
    print(app.handle(Request("POST", "/sign-out", headers = evil)).status)
    print(app.handle(Request("POST", "/sign-out", headers = ana)).status)
    print(app.handle(Request("GET", "/me", headers = ana)).status)
}
```

```text
<the cookie>; Path=/; Max-Age=28800; HttpOnly; SameSite=Lax; Secure
Ok(hello ana)
403
200
401
```

- **The cookie is a random name** of 256 bits. It is `HttpOnly`, `Secure` and `SameSite=Lax`, and tied to the host by its `__Host-` prefix. On a development machine without HTTPS, write `secure = false`.
- **Signing in always makes a new one** and ends the one the browser came with, so an attacker who planted a cookie gains nothing.
- **A session ends** after 30 minutes unused (`idle`) and 12 hours in all (`absolute`). `signOutEverywhere(id)` ends every session of a person: call it when their password changes.
- **Several instances share sessions** through Dovy-Cache or Redis: register the store with `cache.useStore("sessions", ...)`, then `Sessions(sharedSessions("sessions"))`. The store holds a hash of the cookie, so someone who reads it cannot use its sessions.

### Other sites

`protect` also defends against pages of other sites, with nothing to set.

- **A request that changes something** and comes from another site's page is refused with 403, as in the example: a `POST`, `PUT`, `PATCH`, `DELETE` or a WebSocket. The browser says where a request comes from, so your forms need no hidden token.
- **No other origin's page reads an answer.** To let one, name it:

```kotlin
Security([sessions.authenticator()], defences = Defences(
    cors = Cors(["https://app.example.com"], credentials = true)
))
```

- **Every response has the security headers**: a Content Security Policy, HSTS, `nosniff`, a referrer policy, no framing, and no caching of what a signed-in caller gets. A route that sets one itself keeps its own; `SecurityHeaders(...)` changes them for all.
- **A script or style written in the page** runs only with the response's nonce: `<script nonce="${cspNonce()}">`. Files of your own site need nothing.

Behind a proxy, have it pass on the `Host` that the browser sent, or name your address in `CrossSite(trusted = ["https://shop.example.com"])`.

### API keys and one-time codes

A program that calls yours has an API key, and a person can confirm a password with the code of an authenticator app.

```kotlin dovy
import dovy.http.{Request, Response, Headers}
import dovy.security.{Security, Principal, Routes, Rule, ApiKeys}
import dovy.security.{Totp, SecondFactor, RecoveryCodes, memorySessions}

fun main() {
    // A key for another program. Store `made.record`; `made.key` is shown once.
    let maker = ApiKeys({ _ -> null }, prefix = "shop")
    let made = maker.create("billing", scopes = Set.of(["orders:read"]), lasts = 90d)
    let record = made.record

    // Stands for a query of your database.
    let keys = ApiKeys({ id -> if id == record.id { record } else { null } }, prefix = "shop")
    let app = Security([keys.authenticator()]).protect(
        Routes()
            .get("/orders", Rule.withScope("orders:read")) { _ -> Response.text("orders for ${Principal.current()?.id ?? ""}") }
            .post("/refunds", Rule.withScope("orders:write")) { _ -> Response.text("refunded") }
    )
    let headers = Headers().with("X-API-Key", made.key)
    print(app.handle(Request("GET", "/orders", headers = headers)).bodyText())
    print(app.handle(Request("POST", "/refunds", headers = headers)).status)

    // The codes of an authenticator app, asked after the password.
    let factor = SecondFactor(Totp("Shop"), memorySessions())
    let secret = Totp.newSecret()
    let typed = factor.totp.code(secret)
    print(factor.check("ana", secret, typed))
    print(factor.check("ana", secret, typed))

    // For when the phone is lost: show the codes once, store the hashes.
    let recovery = RecoveryCodes.create()
    print(RecoveryCodes.use(recovery.codes[0], recovery.hashes)?.count)
}
```

```text
Ok(orders for billing)
403
Accepted
Wrong
9
```

- **An API key** is sent in the header `X-API-Key`. You store its hash, its owner, its scopes and its end; delete the record to revoke it. It does only what its scopes and roles say, not all that its owner may.
- **The prefix** (`shop_...`) lets you and secret scanners recognise a key left in a file.
- **A one-time code** serves once, and one period before or after its own. After five wrong codes in a row `check` answers `Locked` for 15 minutes, the right code included.
- **Give the person their secret** as a QR code of `totp.uri(secret, email)`, and store it encrypted: unlike a password's hash, it makes codes. Begin the session only once the code is accepted.
- **Several instances** count attempts together when `SecondFactor` has a shared store, as sessions do.

### Signing in with a password

`Passwords` hashes a password for your table of accounts. `PasswordSignIn` checks one: it takes as long for an account that does not exist, and stops looking after ten wrong passwords for a name.

```kotlin dovy
import dovy.security.{Principal, Account, Passwords, PasswordSignIn, SignIn, memorySessions}

fun main() {
    let passwords = Passwords()
    let stored = passwords.hash("correct horse battery staple")     // store this text

    // Stands for a query of your database.
    let signIn = PasswordSignIn({ login ->
        if login == "ana" { Account(Principal("7", "Ana"), stored) } else { null }
    }, memorySessions(), attempts = 2)
    for (login, typed) in [("ana", "correct horse battery staple"), ("ana", "horse"), ("bob", "horse"), ("bob", "x"), ("bob", "y")] {
        match signIn.check(login, typed) {
            SignIn.Accepted(who) -> print("${who.name} is signed in")
            SignIn.Wrong         -> print("wrong name or password")
            SignIn.Locked        -> print("too many attempts, try later")
        }
    }
}
```

```text
Ana is signed in
wrong name or password
wrong name or password
wrong name or password
too many attempts, try later
```

- After `Accepted`, begin the session with `sessions.signIn(request, who, response)`.
- `passwords.isOutdated(stored)` says when to store a new hash, once a password was accepted. Hashes in bcrypt's form, from PHP or Spring, are read too.
- For tools and tests, `signIn.basic(overHttps = true)` is HTTP Basic as a way in. Without `overHttps` it answers only on `localhost`.

### Signing in with Google, Microsoft and others

`OidcLogin` signs people in at any OpenID Connect provider. Register your program there, with the address of the second route.

```kotlin
let google = OidcLogin("https://accounts.google.com", clientId, clientSecret,
    redirect = "https://shop.example.com/signed-in", store = memorySessions())

Routes()
    .get("/sign-in", Rule.public()) { request -> google.begin(request) }
    .get("/signed-in", Rule.public()) { request ->
        match google.finish(request) {
            Ok(back) -> sessions.signIn(request, Principal(back.id), Response.redirect(back.returnTo))
            Err(_) -> Response.redirect("/")
        }
    }
```

- **`back.id` is the person's id to keep**: the provider and its subject. Do not use the email address, which may pass to someone else.
- **PKCE, the state, the nonce and the token's signature** are all checked, and a sign-in finishes only in the browser that began it, once.
- **`/sign-in?to=/orders`** brings the browser back to `/orders`. Only a path of your own site is followed.
- **Several instances** share the sign-ins under way through a shared store, as for sessions.

### Signing in with an LDAP directory or Active Directory

The `security_ldap` package (`src/packages/security-ldap`) checks a name and a password against the company's directory:

```kotlin dovy preview
import dovy.security.{memorySessions}
import dovy.security.ldap.{LdapAnswer, LdapGroups, LdapReader, LdapServer, LdapSignIn}

let directory = LdapSignIn(
    LdapServer("ldap.example.org"),
    base = "ou=people,dc=example,dc=org",
    store = memorySessions(),
    reader = LdapReader("cn=shop,dc=example,dc=org", settings.ldapPassword),
    groups = LdapGroups("ou=groups,dc=example,dc=org"),
    roles = ["admins": ["admin"], "support": ["support"]],
)

match directory.check(form.login, form.password) {
    LdapAnswer.Accepted(who)  -> sessions.signIn(request, who, Response.redirect("/"))
    LdapAnswer.Wrong          -> Response.text("wrong name or password", 401)
    LdapAnswer.Locked         -> Response.text("too many attempts, try later", 429)
    LdapAnswer.Unavailable(_) -> Response.text("try again later", 503)
}
```

- **The connection is encrypted**, from the first byte or by StartTLS (`security = LdapSecurity.StartTls`), and the server's certificate is checked. Without encryption only this machine is spoken to.
- **A filter is a value**, `Filter.Equal("uid", login)`, not text, so nothing typed as a login can change what is asked. `dnOf` and `escapedDn` do the same for names.
- **An empty password never reaches the directory**, where it would mean "nobody" and be accepted.
- **Wrong passwords are counted for the entry**, however its name was written. Keep `attempts` under the directory's own limit.
- **Only the groups listed in `roles` give roles.** For Active Directory, use `login = "sAMAccountName"`, `id = "objectSid"` and `LdapGroups(base, nested = true)`.
- For tools, `directory.basic(overHttps = true)` is HTTP Basic as a way in.

### Signing in with SAML

The `security_saml` package (`src/packages/security-saml`) signs people in at a SAML 2.0 identity provider. Give the provider the text of `company.metadata()`, and the program the provider's:

```kotlin dovy preview
import dovy.security.{CrossSite, Defences, Principal, Routes, Rule, Security, memorySessions}
import dovy.security.saml.{SamlLogin, SamlProvider}

let company = SamlLogin(
    SamlProvider.fromMetadata(fs.readText("config/idp.xml")?)?,
    entityId = "https://shop.example.com",
    redirect = "https://shop.example.com/signed-in",
    store = memorySessions(),
)
let routes = Routes()
    .get("/sign-in", Rule.public()) { request -> company.begin(request) }
    .post("/signed-in", Rule.public()) { request ->
        match company.finish(request) {
            Ok(back) -> sessions.signIn(request, Principal(back.id), Response.redirect(back.returnTo))
            Err(_)   -> Response.redirect("/")
        }
    }
Security([sessions.authenticator()], defences = Defences(CrossSite(trusted = [company.provider.origin]))).protect(routes)
```

- **The provider's page posts the answer**, so its origin goes in `CrossSite.trusted`.
- **What is read is what was signed.** The signature must be of the assertion, or of the answer that holds it, by a key of the metadata, with SHA-256 or better. A document with two assertions, two equal IDs, a comment or a document type is refused.
- **An assertion serves once**, for this program, this address and the browser that asked. One that nobody asked for is refused, so sign-ins begin at your site.
- **`back.id`** is the provider and its name for the person; `back.all("groups")` and `back.one("mail")` read the attributes.
- **Encrypted assertions** need `key`, an RSA key. They are read when they use AES-GCM; AES-CBC, which can be broken by asking many times, is refused.

### Signing in with Kerberos

The `security_kerberos` package (`src/packages/security-kerberos`) lets in the people whose computer already holds a ticket of the company's realm or Active Directory domain, with no page to fill in:

```kotlin dovy preview
import dovy.security.{Security, memorySessions}
import dovy.security.kerberos.{KerberosSignIn}

let company = KerberosSignIn(
    "HTTP/intranet.example.org@EXAMPLE.ORG",
    keytab = "/etc/intranet.keytab",
    store = memorySessions(),
    rolesOf = { who -> if admins.contains(who) { Set.of(["admin"]) } else { Set() } },
)
Security([company.negotiate(overHttps = true)]).protect(routes)
```

- **Tickets are opened by MIT Kerberos**, which the package links with: `brew install krb5`, or `libkrb5-dev` on Debian and Ubuntu.
- **Only AES is accepted.** A ticket or a keytab with an RC4 or DES key is refused, and so is NTLM: ask the administrator for a keytab with AES keys only.
- **The id is the whole name**, `ana@EXAMPLE.ORG`. People of a realm that yours trusts are let in only when `realms` names it.
- A request serves once: share `store` between the instances of the program.

### Passkeys

A passkey is a key that the person's phone or computer keeps and unlocks with a finger or a PIN. It works only for your domain, so a false site gets nothing.

```kotlin
let passkeys = Passkeys("shop.example.com", "Shop", store = memorySessions())

Routes()
    // Adding one, for someone who has signed in.
    .post("/passkeys/offer", Rule.signedIn()) { _ -> Response.jsonText(passkeys.offer(me(), "ana@example.com")) }
    .post("/passkeys", Rule.signedIn()) { request ->
        match passkeys.register(request, me()) {
            Ok(passkey) -> {
                save(passkey)
                Response.empty()
            }
            Err(_) -> Response.badRequest()
        }
    }
    // Signing in.
    .post("/challenge", Rule.public()) { _ -> Response.jsonText(passkeys.challenge()) }
    .post("/sign-in", Rule.public()) { request ->
        match passkeys.verify(request, { id -> passkeyWithId(id) }) {
            Ok(passkey) -> {
                save(passkey)
                sessions.signIn(request, Principal(passkey.owner), Response.empty())
            }
            Err(_) -> Response.text("not signed in", 401)
        }
    }
```

In the page, the browser does the rest:

```js
const post = (path, body) => fetch(path, { method: "POST", body: body && JSON.stringify(body) })
const options = await (await post("/challenge")).json()
const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(options)
await post("/sign-in", await navigator.credentials.get({ publicKey }))
// To add one: parseCreationOptionsFromJSON, then navigator.credentials.create.
```

### Services that call each other

With mutual TLS a service shows a certificate, and TLS checks it before your program reads the request. Sign the certificates with an authority of your own.

```kotlin
let tls = TlsServerConfig.fromPem(chain, key)?.copy(clients = TrustStore.fromPem(ourAuthority))
let app = Security([mutualTls()]).protect(api)
Server(port = 8443, tls = tls).serve(app)
```

The caller is the service its certificate names, such as `billing.internal`. To give it roles, pass a function: `mutualTls({ certificate -> ... })` returns a `Principal`, or null to refuse. The calling service sets `TlsConfig(certificate = TlsIdentity.fromPem(chain, key)?)` on its `Client`.

### Settings in a file

Who may come in can be set in `config/app.toml` instead of code, with a value for each profile and secrets from the environment.

```toml
[security]
authentication = ["session", "bearer"]
admin-role = "admin"

[security.roles]
admin = ["support", "billing"]

[security.bearer]
issuer = "https://login.example.com"
audience = "orders-api"

[security.session]
store = "sessions"                 # registered with cache.useStore; "memory" by default
idle = "20min"

[security.oidc.google]
issuer = "https://accounts.google.com"
client-id = "shop"
secret = "${env:GOOGLE_SECRET}"
redirect = "https://shop.example.com/callback"
```

```kotlin
import dovy.security.settings

let secured = settings.load()?
Server(port = 8080).serve(secured.security.protect(OrderApi()))
// secured.sessions signs people in; secured.login("google") is that provider
```

`dovy check` finds a key that does not exist and a value of the wrong type. `load` returns an error, and names every problem, when a way in lacks what it needs. API keys and passwords need your database, so you give them: `settings.load([keys.authenticator()])`, with `"apikey"` in `authentication`.

### Who may call what, listed

`dovy explain security src/main.dovy` lists every route of the program's controllers and its rule, for a review:

```text
GET /orders/{id}: OrderApi.find: @Auth (from the class), @Allow(owner = "order.customerId")
POST /orders/{id}/refund: OrderApi.refund: @Auth(role = "support")
GET /orders/health/live: OrderApi.live: @Public
```

`dovy security key new --owner billing --scope orders:read --prefix shop --days 90` makes an API key by hand: it prints the key once, and the record to store.

### Callers across nodes

A function of yours that must never run without a caller, and that is not a route, is marked `@Requires(security.signedIn)`: the compiler refuses a call outside an `@Auth` function or `actingAs { }` ([context values](09-concurrency.md#context-values)).

In a cluster, a remote task runs as the caller who sent it once every node has the same key: `security.carryPrincipal(key)`, or `nodes.key` in the settings. The key is 32 random bytes or more, such as `openssl rand -hex 32` prints for the settings. The caller goes signed, and holds for an hour. Without the key, a remote task is nobody's.

### Testing the rules

`asUser` runs code as someone, without signing in. `everyRoute` asks for every route as nobody, and as someone with no role, and fails when one lets them in. With `open`, it also fails when a route became public that you did not list.

```kotlin dovy
import dovy.http.{Response}
import dovy.security.{Security, Routes, Rule, Auth, asUser, everyRoute, memorySessions, Sessions}

@Auth(role = "support")
fun refund(order: Int): Result<String, any Error> = Ok("refunded $order")

fun main() {
    print(asUser("sam", roles = Set.of(["support"])) { refund(7) })

    let security = Security([Sessions(memorySessions()).authenticator()])
    let api = Routes()
        .get("/health", Rule.public()) { _ -> Response.text("up") }
        .get("/orders", Rule.signedIn()) { _ -> Response.text("orders") }
        .post("/refunds", Rule.withRole("support")) { _ -> Response.text("refunded") }
    for route in everyRoute(security, api, open = ["GET /health"]) {
        print(route)
    }
}
```

```text
Ok(refunded 7)
GET /health: public
GET /orders: signed in
POST /refunds: signed in, role support
```

## Encrypting data

`AeadKey` is authenticated encryption: `seal` encrypts and adds a tag, `openSealed` checks the tag before giving anything back, so a changed ciphertext fails instead of decrypting to garbage. Each `seal` picks a fresh random nonce, which is stored with the ciphertext. **Associated data** is authenticated but not encrypted: bind each ciphertext to where it belongs (a row id, a user id), so it cannot be copied elsewhere.

```kotlin dovy
import dovy.crypto.{Aead, AeadKey, CryptoError}

value Patient(id: Int, name: String, diagnosis: String)

fun main(): Result<Unit, CryptoError> {
    let key = AeadKey.generate(Aead.Aes256Gcm)
    let record = Patient(17, "Ada", "flu")
    // The id is not secret, but it is bound to the ciphertext as associated
    // data: a ciphertext moved to another row no longer opens.
    let row = "patient:${record.id}".bytes()
    let box = key.seal("${record.name}|${record.diagnosis}".bytes(), row)
    print("nonce ${box.nonce.count} bytes, ciphertext ${box.ciphertext.count} bytes")
    print((key.openSealed(box, row)?).decodeUtf8() ?? "")
    match key.openSealed(box, "patient:18".bytes()) {
        Ok(_) -> print("opened under another id?")
        Err(e) -> print(e.message)
    }
    print(key)                                    // the key material is @Hidden
    return Ok(Unit)
}
```

```text
nonce 12 bytes, ciphertext 23 bytes
Ada|flu
invalid: the ciphertext does not authenticate
AeadKey(algorithm=Aes256Gcm)
```


| Choice | Use |
|---|---|
| `Aead.Aes256Gcm` | The default on servers: hardware AES on x86-64 and Arm |
| `Aead.ChaCha20Poly1305` | Devices without AES instructions; same security |
| `Aead.Aes128Gcm` | Interoperability with systems that require it |

Keys come from `AeadKey.generate`, from a key-management service, or from `hkdfExpand` over a shared secret; never from a password directly (use `pbkdf2` first) and never from a constant in the source. Dovy-DB uses the same primitives to encrypt a database, a table or a single field ([Data and repositories](12-data-and-repositories.md)).

## Tokens and signatures

An HMAC proves a message came from someone who holds the key: it is how a server signs session tokens and cookies that only it reads. A signature proves it to anyone with the public key, without letting them sign: it is for tokens read by other services, releases and documents.

```kotlin dovy
import dovy.crypto
import dovy.crypto.{CryptoError, SigningKey}

// A session token: the payload, then an HMAC of it. Only the server knows
// the key, so a client cannot forge or change a token.
fun issue(key: Bytes, user: String, expires: Int): String {
    let payload = "$user.$expires"
    return "$payload.${crypto.hmac(key, payload.bytes()).hex()}"
}

fun verifyToken(key: Bytes, token: String, now: Int): String? {
    let parts = token.split(".")
    if parts.count != 3 {
        return null
    }
    let payload = "${parts[0]}.${parts[1]}"
    let given = Bytes.fromHex(parts[2]) ?? return null
    if not crypto.equal(crypto.hmac(key, payload.bytes()), given) {
        return null                               // forged or changed
    }
    let expires = parts[1].toInt() ?? return null
    if now >= expires {
        return null                               // expired
    }
    return parts[0]
}

fun main(): Result<Unit, CryptoError> {
    let key = crypto.random(32)
    let token = issue(key, "ada", 1000)
    print(verifyToken(key, token, 500) ?? "rejected")
    print(verifyToken(key, token, 1500) ?? "rejected: expired")
    print(verifyToken(key, token.replace("ada", "eve"), 500) ?? "rejected: changed")
    print(verifyToken(crypto.random(32), token, 500) ?? "rejected: another key")

    // A signature can be checked by anyone with the public key, without
    // being able to make one: for tokens read by other services.
    let signer = SigningKey.generateEd25519()
    let release = "dovy 1.0 sha256=ba7816bf".bytes()
    let signature = signer.sign(release)?
    let publicKey = signer.publicKeyInfo()?
    print(crypto.verify(signer.algorithm, publicKey, release, signature))
    print(crypto.verify(signer.algorithm, publicKey, "dovy 1.0 sha256=00000000".bytes(), signature))

    // ML-DSA-65 holds against a quantum computer too. Its signatures are
    // larger, so what must last is signed with both.
    let lasting = SigningKey.generateMlDsa65()
    let second = lasting.sign(release)?
    print("${second.count} bytes: ${crypto.verify(lasting.algorithm, lasting.publicKeyInfo()?, release, second)}")
    return Ok(Unit)
}
```

```text
ada
rejected: expired
rejected: changed
rejected: another key
true
false
3309 bytes: true
```


Put an expiry inside what is signed, check the MAC before using anything in the token, and reject a token with the wrong number of parts before parsing it.

## Key agreement, classical and post-quantum

Two parties that share no secret agree on one with a key exchange. `X25519Key` and `P256Key` do it with elliptic curves; `MlKemKey` (ML-KEM-768 and ML-KEM-1024, FIPS 203) resists quantum computers. Combining both, as TLS now does, is safe as long as either holds:

```kotlin dovy
import dovy.crypto
import dovy.crypto.{Aead, AeadKey, CryptoError, MlKem, MlKemKey, X25519Key}

// Hybrid key agreement, as TLS does it today: a classical X25519 secret and
// a post-quantum ML-KEM secret, mixed with HKDF into one AEAD key. An
// attacker must break both to read the messages.
fun sessionKey(classical: Bytes, postQuantum: Bytes): Result<AeadKey, CryptoError> {
    let prk = crypto.hkdfExtract("demo salt".bytes(), classical + postQuantum)
    let bytes = crypto.hkdfExpand(prk, "session key v1".bytes(), 32)?
    return AeadKey.from(Aead.ChaCha20Poly1305, bytes)
}

fun main(): Result<Unit, CryptoError> {
    // The server publishes two public keys.
    let serverX = X25519Key.generate()
    let serverKem = MlKemKey.generate(MlKem.MlKem768)

    // The client agrees on one secret and encapsulates another.
    let clientX = X25519Key.generate()
    let fromClient = clientX.agree(serverX.publicKey)?
    let sent = crypto.encapsulate(serverKem.publicKey, MlKem.MlKem768)?
    let clientKey = sessionKey(fromClient, sent.secret)?

    // The server derives the same secrets from what the client sent.
    let fromServer = serverX.agree(clientX.publicKey)?
    let received = serverKem.decapsulate(sent.ciphertext)?
    let serverKey = sessionKey(fromServer, received)?

    let box = clientKey.seal("hello, server".bytes(), Bytes.empty())
    print((serverKey.openSealed(box, Bytes.empty())?).decodeUtf8() ?? "")
    print("sent ${clientX.publicKey.count + sent.ciphertext.count} bytes of key material")
    return Ok(Unit)
}
```

```text
hello, server
sent 1120 bytes of key material
```


Dovy's TLS offers the same hybrid (X25519 with ML-KEM-768) first by default, so connections between Dovy programs are already protected against "record now, decrypt later".

## The `crypto` API

| Need | What to use |
|---|---|
| Hashes | `crypto.sha256`, `sha384`, `sha512`, `digest(data, Hash.Sha3_256)` |
| Message authentication and key derivation | `crypto.hmac`, `hkdfExtract` and `hkdfExpand`, `pbkdf2` |
| Encryption | `AeadKey` with AES-GCM or ChaCha20-Poly1305: `seal`, `openSealed`, `sealWith` and `open` for a nonce you manage |
| Key agreement | `X25519Key`, `P256Key`, and post-quantum `MlKemKey` with `crypto.encapsulate` |
| Signatures | `SigningKey` with Ed25519, ECDSA and RSA (PSS and PKCS #1); `crypto.verify` |
| RSA encryption | `crypto.rsaEncrypt`, `rsaDecrypt` with OAEP |
| Random bytes and comparisons | `crypto.random(n)` from the system's secure source, `crypto.equal(a, b)` in constant time |
| Certificates and key stores | `crypto.x509` (parse, verify chains, describe), `crypto.keystore` (PKCS #12, PKCS #8, PEM) |
| Passwords | `crypto.pbkdf2` with a random salt for new hashes; `crypto.bcrypt` (`bcrypt.verify`, `bcrypt.hash`) for the `$2y$` hashes of user tables moved from PHP, Python or Ruby |
| Old protocols | `crypto.legacy` (MD5, SHA-1), only to talk to old systems |

Errors are values: a malformed key, a ciphertext that does not authenticate or an invalid public key give a `CryptoError` with a `kind` and a message, never a crash or a silent wrong answer.

## Validating input

Every value that comes from outside (a request body, a CSV upload, a configuration file) is checked against annotations on its type when it is decoded, so a handler never sees an invalid value. A constructor and an assignment check them too and fail like `require`; `SignUp.checked(...)` gives a `Result` instead. Violations name the field, nested fields and list elements included.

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

[Every constraint](11-application-services.md#every-constraint) lists them all, from `@Range` on numbers, `Decimal` and `Duration` to `@Uuid`, `@OneOf` and `@Past`. `@Url` accepts `http` and `https` only.

A controller refuses such a body with a 400 that names each field, its rule and [a message in the caller's language](11-application-services.md#errors-messages-and-translations). It never repeats the value sent, and a violation of a `@Hidden` field does not hold it either, so a password reaches neither a log nor a response.

Constraints on the parameters of a function (`fun pay(@Positive amount: Int)`) and `Check<T>` components, for rules that need a database, are in [Validation](11-application-services.md#constraints-on-functions). Validate at the edge, once, when the value is decoded; inside the program, the type says the value is valid, and [stays so](11-application-services.md#constraints-hold-for-the-life-of-a-value) when a field is assigned.

**A check in `init` runs when the object is built, not at each assignment.** A `pub var` field can be given any value afterwards, and the check is not run again:

```kotlin dovy no-run
class Account(pub var balance: Int) {
    init {
        if balance < 0 { fail("negative balance") }
    }
}

let a = Account(10)
a.balance = -5        // accepted: `init` already ran
```

For a field that must stay valid, do not make it `pub var`. Declare it with `let`, or keep it private and change it through a method that checks the new value.

## Secrets and configuration

Secrets come from the environment, a `.env` file or a secret store, never from the source. `config.load<T>` reads a typed configuration from files, profiles, environment variables and command-line arguments, validates it, and `config.explain` says where each setting came from, with `@Hidden` values shown as `****`:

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
    let _ = fs.createDir(dir, parents = true)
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

Rules worth keeping:

- Mark every secret field `@Hidden`: API keys, passwords, tokens, private keys. The crypto types already hide their key material.
- Keep `.env` files out of version control, and give production its secrets through the environment or the platform's secret store.
- Fail at start-up when a required secret is missing, as `config.load` does, rather than at the first request.

## TLS

`net.tls` gives TLS 1.3 and 1.2 for clients and servers, used by HTTPS, HTTP/2, QUIC, HTTP/3, WebSockets and the database drivers. A client checks the server's certificate chain against the system's roots or a `TrustStore` you give, and its host name; with OCSP stapling and certificate transparency. The key exchange prefers the post-quantum hybrid. DNS can be resolved over DNSSEC or encrypted transports.

```kotlin dovy preview
import dovy.net.tls.{TlsStream, TlsConfig, TlsServerConfig, TrustStore}

// A client: verification is on by default.
let conn = TlsStream.over(tcp, "api.example.com", TlsConfig(alpn = ["h2", "http/1.1"]))?

// A server: its certificate chain and key, from a key store.
let server = TlsServerConfig(chain, key, alpn = ["h2", "http/1.1"])
```

`TlsConfig(verify = false)` exists for tests against a server with a certificate no root signed; the connection is then encrypted but not authenticated, so it never belongs in production code, and code review can search for it.

## Signed builds and bills of materials

| Command | What it does |
|---|---|
| `dovy build --release` | Writes a CycloneDX bill of materials beside the output, listing only what is in the binary |
| `dovy build --provenance` | Writes SLSA provenance: hashes of the output, sources and lock file, and the compiler and command |
| `dovy sign <output>` | Signs the output, its bill of materials and its provenance together, with ML-DSA-65 and Ed25519 |
| `dovy verify <output>` | Checks that signature |
| `dovy sbom <program>` | Prints the bill of materials of a built program |

The bill also lists the cryptographic algorithms and protocols the program reaches, which compliance reviews ask for. The bill is reproducible: the same build gives the same bill.

## Dependencies

`dovy.lock` pins every dependency to a commit and a checksum, Python wheels and C libraries included, and a build fails if a downloaded package does not match. `dovy vendor` copies every dependency into the repository for builds with no network. `dovy why <name>` says which dependency pulled a package in, and `dovy outdated` lists the ones with newer versions, so security updates are found and applied.

## Checklist

1. No `unsafe` outside reviewed modules; search for it in review.
2. Passwords with `pbkdf2`, a random salt and `crypto.equal`; secrets `@Hidden`.
3. `AeadKey` for data at rest, with associated data binding each ciphertext to its place.
4. Parameters in every SQL statement; never build SQL from input.
5. Validation annotations on every type decoded from outside.
6. TLS everywhere, verification on, post-quantum hybrid kept as the default.
7. Signed release builds with their bill of materials; the lock file committed.
8. A server listens on `127.0.0.1` unless it is meant to be reached from other machines: `Server` with no `host` listens on every interface ([web services](10-web-services.md)).
9. No `pub var` on a field that a check in `init` protects.
10. `import dovy.security` and a `Security([...]).protect(...)` in front of every controller, so that a route with no rule does not compile.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.

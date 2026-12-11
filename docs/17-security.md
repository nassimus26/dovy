# Security and cryptography

Dovy removes whole classes of security bugs by construction: memory is managed safely, integer overflow and out-of-range indexes stop the program instead of corrupting it, data races do not compile, SQL is built with parameters, and secrets marked `@Hidden` never appear in logs, `print` or error messages. For the rest, the standard library has modern cryptography and TLS, and the toolchain signs and describes what it builds.

## Cryptography

The `crypto` package is a binding to AWS-LC, a widely reviewed library: Dovy never implements its own primitives.

| Need | What to use |
|---|---|
| Hashes | `crypto.sha256`, `sha384`, `sha512`, `digest(data, Hash.Sha3_256)` |
| Message authentication and key derivation | `crypto.hmac`, `hkdfExtract` and `hkdfExpand`, `pbkdf2` |
| Encryption | `AeadKey` with AES-GCM or ChaCha20-Poly1305: `seal` and `open` |
| Key agreement | `X25519Key`, `P256Key`, and post-quantum `MlKemKey` (ML-KEM-768) |
| Signatures | `SigningKey` with Ed25519, ECDSA and RSA; `crypto.verify` |
| Random bytes and comparisons | `crypto.random(n)`, `crypto.equal(a, b)` in constant time |
| Certificates and key stores | `crypto.x509` (parse, verify chains), `crypto.keystore` (PKCS #12, PKCS #8, PEM) |

```kotlin dovy preview
import crypto

print(crypto.sha256("abc".bytes()).hex())
// ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
let mac = crypto.hmac("key".bytes(), "message".bytes())
```

Older algorithms that are still needed to talk to old systems (MD5, SHA-1) are in `crypto.legacy`, so their use stands out in review.

## TLS

`net.tls` gives TLS 1.3 and 1.2 for clients and servers, used by HTTPS, HTTP/2, QUIC, HTTP/3, WebSockets and the database drivers. Clients check the certificate chain against the system's roots or a `TrustStore` you give, with OCSP and certificate transparency, and DNS can be resolved over DNSSEC or encrypted transports.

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

`dovy.lock` pins every dependency to a commit and a checksum, Python wheels and C libraries included, and a build fails if a downloaded package does not match. `dovy vendor` copies every dependency into the repository for builds with no network.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.

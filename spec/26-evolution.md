# 26. Versions, evolution and governance

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 26.1 What is versioned

| Thing | Version scheme | Changes allowed |
|---|---|---|
| The `dovy` tool (compiler, runtime, tools) | Semantic versioning: `1.4.2` | Minor releases add features and fix bugs. They never break a program that compiled and passed its tests with the previous release, except to fix a soundness or security bug |
| The language | Editions, named by year: `2027` | A new edition may change syntax and tighten rules. Every release of the tool compiles every edition it has ever supported |
| The standard library | Released with the tool | Stable APIs follow the tool's guarantee. `@Experimental` APIs may change in any minor release |
| Packages | Semantic versioning over Git tags, enforced | `dovy release` compares the public API with the previous version tag and refuses a breaking change without a major version bump |

## 26.2 Release cadence

- A minor release of the tool every **eight weeks**, from a branch that has been in beta for the previous eight. Patch releases ship when needed.
- A new edition at most every **three years**, and only when there is something worth changing. An edition is announced with the release that previews it, and finalized two releases later.
- Every release states the editions it supports and the minimum operating system versions of each target.

## 26.3 Stability guarantee

From 1.0:

- **Source compatibility.** A package that builds with tool version 1.x builds with every later 1.y, with the same behaviour, for the edition it declares.
- **Exceptions**, each announced in the release notes with a lint released at least one minor version earlier where possible: soundness fixes, security fixes, and behaviour that contradicted this specification.
- **Not covered:** the binary layout of Dovy types (F7), the exact text of diagnostics, performance, and anything marked `@Experimental` or reached through `unsafe` in a way chapter 25 forbids.
- **Long-term support.** One minor release per year is designated long-term and receives security and soundness fixes for two years.

## 26.4 Deprecation

1. A feature or API is marked `@Deprecated("message", replacement = ...)`. Every use warns, and `dovy fix` applies the replacement where one is given.
2. It keeps working for at least the rest of the current edition.
3. A new edition may remove it. `dovy fix --edition` rewrites what can be rewritten and lists the rest.

## 26.5 Changing the language

- **Design proposals.** A change to the language, the standard library's stable API or the tool's interface is proposed as a written document in the language repository: motivation, design, alternatives considered, migration of existing code, and the conformance tests it adds.
- **Decision.** Until 1.0, the project owner decides, and the decision log records each decision with its date. After 1.0, decisions are made by a core team named in the repository, in public, with a final comment period of two weeks.
- **Experiments.** A proposal may ship first as `@Experimental`, enabled per package with `[experimental] features = [...]` in `dovy.toml`. An API is marked `@Experimental("feature")`: calling it, building it or reading it is an error outside the project that declares it, unless the package lists the feature or what uses it is marked the same way. An experimental feature is either stabilized or removed within four releases.
- **The specification moves with the implementation.** A change is complete only when the chapters, the conformance suite (25.10) and the decision log are updated in the same change.

## 26.6 Security process

- Vulnerabilities in the tool, the runtime or the standard library are reported privately to an address published in the repository, acknowledged within three working days, and fixed in a patch release for every supported release line.
- An advisory database in a public Git repository lists vulnerable and withdrawn package versions; `dovy audit` reads it and `dovy update` avoids withdrawn versions. The registry will carry the same data when it exists.
- Cryptographic code follows its upstream library's advisories ([chapter 17](17-standard-library.md#cryptography)), and an upstream security release triggers a Dovy patch release.

## 26.7 Licence

The copyright holder is Nassim MOUALEK. The repository has two licences:

- **Code: either the MIT License or the Apache License 2.0, at the user's choice.** This covers the compiler, the runtime, the standard library, the compatibility libraries, `dovy migrate` and the other tools. The texts are in `LICENSE-MIT` and `LICENSE-APACHE`, and the attribution notice required by the Apache licence is in `NOTICE`.
- **Specification and documentation: CC BY-NC-ND 4.0** (`LICENSE-DOCS`). This covers `SPEC.md`, `spec/` and `docs/`. They are free to read and to share unchanged for non-commercial use, with attribution. Language models may learn from them and from the code, to answer questions about Dovy and write Dovy code. They are the author's creative work: no book, article or other publication may be based on them, written by a person or generated by a model, without written permission. Commercial use of these texts needs a commercial licence with a 12% royalty (`COMMERCIAL-LICENSE.md`). Code examples in the specification may be used in programs under the code licence.

**Attribution.** The standard notice requirements of both licences apply: the copyright notice and the licence text are kept in copies and substantial portions of Dovy, and under the Apache licence the `NOTICE` file is kept as well.

**Programs built with Dovy.** A program's source code belongs to its author, under any licence. The compiled program is different: it contains parts of the runtime and the standard library, which are substantial portions of Dovy. Whoever distributes a compiled program (a binary, a library, a container image, a WebAssembly module, firmware) must include Dovy's copyright notice and licence text with it. There is no runtime exception, by decision of the copyright holder. Running a program on one's own machines or serving it over a network is not distribution and needs nothing. To make this one step:

- `dovy build` writes `THIRD-PARTY-NOTICES.txt` next to each output: Dovy's notice and licence text, followed by those of every package and foreign library linked into the output, read from their manifests ([12](12-modules-and-packages.md)). Only what is actually linked is listed.
- The same text is embedded in the binary, and `program --dovy-notices` prints it, unless the build sets `notices = "file"` because the program forbids extra flags.
- `dovy licences` prints the file for a project, and `dovy licences --check` fails when a dependency has no licence or one the project's `[licences] allow` list rejects.

The migration tool is not separated or licensed differently, including when it runs as a hosted or self-hosted service ([chapter 16](16-migration.md#1611-the-migration-service)).

Contributions are accepted with a Developer Certificate of Origin sign-off and no copyright assignment: code under the code licence, and specification or documentation text under CC BY-NC-ND 4.0 together with a grant to the copyright holder to also license that text commercially ([CONTRIBUTING.md](../CONTRIBUTING.md#licence-of-contributions)).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.

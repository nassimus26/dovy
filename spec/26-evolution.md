# 26. Versions, evolution and governance

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 26.1 What is versioned

| Thing | Version scheme | Changes allowed |
|---|---|---|
| The `dovy` tool (compiler, runtime, tools) | Semantic versioning: `1.4.2` | Minor releases add features and fix bugs. They never break a program that compiled and passed its tests with the previous release, except to fix a soundness or security bug |
| The language | Editions, named by year: `2027` | A new edition may change syntax and tighten rules. Every release of the tool compiles every edition it has ever supported |
| The standard library | Released with the tool | Stable APIs follow the tool's guarantee. `@Experimental` APIs may change in any minor release |
| Packages in the registry | Semantic versioning, enforced | `dovy publish` compares the public API with the previous version and refuses a breaking change without a major version bump |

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
- **Experiments.** A proposal may ship first as `@Experimental`, enabled per package with `[experimental] features = [...]` in `dovy.toml`. An experimental feature is either stabilized or removed within four releases.
- **The specification moves with the implementation.** A change is complete only when the chapters, the conformance suite (25.10) and the decision log are updated in the same change.

## 26.6 Security process

- Vulnerabilities in the tool, the runtime or the standard library are reported privately to an address published in the repository, acknowledged within three working days, and fixed in a patch release for every supported release line.
- The registry supports yanking a version and publishing advisories, which `dovy audit` reads.
- Cryptographic code follows its upstream library's advisories ([chapter 17](17-standard-library.md#cryptography)), and an upstream security release triggers a Dovy patch release.

## 26.7 Licence

Everything in the Dovy repository is licensed under **either the MIT License or the Apache License 2.0, at the user's choice**: the compiler, the runtime, the standard library, the compatibility libraries, `dovy migrate` and the other tools, and this specification. The copyright holder is Nassim MOUALEK. The texts are in `LICENSE-MIT` and `LICENSE-APACHE`, and the attribution notice required by the Apache licence is in `NOTICE`.

**Runtime library exception** (`LICENSE-EXCEPTION`). Compiling a program copies parts of the runtime and the standard library into it, and `dovy migrate` adds compatibility libraries and generated code to its output. Programs built or migrated with Dovy may be distributed without any Dovy attribution notice. The exception covers that output only; redistributing Dovy itself follows the chosen licence.

The migration tool is not separated or licensed differently. The project earns money by running it as a service ([chapter 16](16-migration.md#1611-the-migration-service)), not by restricting it.

Contributions are accepted under the same dual licence, with a Developer Certificate of Origin sign-off and no copyright assignment.

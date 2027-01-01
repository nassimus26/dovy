// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a build is for (chapters 12.7 and 13.4): the features enabled and
//! the target's operating system and architecture. Compile-time code reads
//! them through the prelude's `Feature.enabled(name)`, `Target.os()` and
//! `Target.arch()`, which exist only at compile time: in a `const`, an
//! annotation's argument such as `@Component(when = ...)`, or a `comptime`
//! block.

use std::sync::Mutex;

/// The features enabled, with what they imply already added.
static FEATURES: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The target, as `dovy` names it: `linux-x64`, `macos-arm64`.
static TARGET: Mutex<Option<String>> = Mutex::new(None);

/// What the command line asked: `--features` and `--no-default-features`.
static ASKED: Mutex<(Vec<String>, bool)> = Mutex::new((Vec::new(), false));

/// Record the features the command line asks for; a single file gets
/// exactly those, a project those and its defaults ([`use_manifest`]).
pub fn ask(features: Vec<String>, no_default: bool) {
    set_features(features.clone());
    *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = (features, no_default);
}

/// Enable the features of a project's `[features]` table that the command
/// line asked for, with its defaults.
pub fn use_manifest(table: &[(String, Vec<String>)]) -> Result<(), String> {
    let (asked, no_default) = ASKED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    set_features(enabled(table, &asked, no_default)?);
    Ok(())
}

/// What the command line asked: the features, and whether it left the
/// defaults out.
pub fn asked() -> (Vec<String>, bool) {
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Enable `features` for the builds that follow.
pub fn set_features(features: Vec<String>) {
    *FEATURES.lock().unwrap_or_else(|e| e.into_inner()) = features;
}

/// Build for `target` (`linux-arm64`), or for the host with `None`.
pub fn set_target(target: Option<String>) {
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = target;
}

/// The instruction-set features of optimized code (`--cpu`), as
/// `Target.cpuHas(name)` reads them: empty in dev builds.
static CPU_FEATURES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Record the features of the instruction-set baseline of the builds that
/// follow: `fma`, `avx2`, `avx512f`, `neon`...
pub fn set_cpu_features(features: Vec<String>) {
    *CPU_FEATURES.lock().unwrap_or_else(|e| e.into_inner()) = features;
}

/// Whether optimized code may use the instruction-set feature `name`.
pub fn cpu_has(name: &str) -> bool {
    CPU_FEATURES.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|f| f == name)
}

/// Whether builds are optimized (`--release`): `@When(profile = "release")`
/// (chapter 12.7).
static RELEASE: Mutex<bool> = Mutex::new(false);

/// Build with `--release` from now on, or not.
pub fn set_release(release: bool) {
    *RELEASE.lock().unwrap_or_else(|e| e.into_inner()) = release;
}

/// Whether builds are optimized.
pub fn release() -> bool {
    *RELEASE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `[profile] runtime` of the project (chapter 23.8), and whether the
/// program built is the project's own, not its tests.
static RUNTIME: Mutex<(Option<String>, bool)> = Mutex::new((None, false));

/// Build for `runtime`, as the project says or by default; `program` when
/// its `main` is what starts.
pub fn set_runtime(runtime: Option<String>, program: bool) {
    *RUNTIME.lock().unwrap_or_else(|e| e.into_inner()) = (runtime, program);
}

/// `Target.runtime()`: `hosted`, `embedded` or `freestanding`. It is the
/// project's, whichever target it is built for.
pub fn runtime() -> String {
    let said = RUNTIME.lock().unwrap_or_else(|e| e.into_inner()).0.clone();
    said.unwrap_or_else(|| if os() == "none" { "embedded" } else { "hosted" }.into())
}

/// Whether `main` starts a program with no heap and no tasks.
pub fn bare_main() -> bool {
    RUNTIME.lock().unwrap_or_else(|e| e.into_inner()).1 && runtime() == "freestanding"
}

/// The features enabled, sorted.
pub fn features() -> Vec<String> {
    FEATURES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Whether the feature `name` is enabled.
pub fn feature(name: &str) -> bool {
    FEATURES.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|f| f == name)
}

/// The features of the files being checked that are a dependency's, by
/// file: a dependency has the features its dependents ask for, not the
/// build's (12.7). Set by each check, from its projects.
static FILE_FEATURES: Mutex<Vec<Option<Vec<String>>>> = Mutex::new(Vec::new());

/// The features the package of each file declares, when it has a manifest.
static FILE_KNOWN: Mutex<Vec<Option<Vec<String>>>> = Mutex::new(Vec::new());

/// Record the projects of the files of the check that starts.
pub(crate) fn set_projects(file_scope: &[usize], scopes: &[crate::ProjectScope]) {
    let per_file = file_scope
        .iter()
        .map(|&s| if s == 0 { None } else { scopes.get(s).map(|scope| scope.features.clone()) })
        .collect();
    *FILE_FEATURES.lock().unwrap_or_else(|e| e.into_inner()) = per_file;
    let known = file_scope.iter().map(|&s| scopes.get(s).and_then(|scope| scope.known_features.clone())).collect();
    *FILE_KNOWN.lock().unwrap_or_else(|e| e.into_inner()) = known;
}

/// The features declared by the package of `file`, sorted; `None` when no
/// manifest says.
pub(crate) fn known_features_in(file: usize) -> Option<Vec<String>> {
    FILE_KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(file).cloned().flatten()
}

/// The features enabled in `file`: its package's.
pub(crate) fn features_in(file: usize) -> Vec<String> {
    match FILE_FEATURES.lock().unwrap_or_else(|e| e.into_inner()).get(file) {
        Some(Some(own)) => own.clone(),
        _ => features(),
    }
}

/// Whether the feature `name` is enabled in `file`, or what is wrong when
/// its package declares no such feature.
pub(crate) fn declared_feature_in(file: usize, name: &str) -> Result<bool, String> {
    match known_features_in(file).and_then(|known| unknown_feature(&known, name)) {
        Some(why) => Err(why),
        None => Ok(feature_in(file, name)),
    }
}

/// What is wrong with asking for the feature `name` of a package that
/// declares `known`, if it does not declare that one: a misspelt feature is
/// an error rather than one that is never on.
pub(crate) fn unknown_feature(known: &[String], name: &str) -> Option<String> {
    if known.iter().any(|k| k == name) {
        return None;
    }
    let list = known.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ");
    Some(match known.len() {
        0 => format!("`{name}` is not a feature of this package: declare it in [features] of dovy.toml"),
        1 => format!("`{name}` is not a feature of this package: its only one is {list}"),
        _ => format!("`{name}` is not a feature of this package: it is one of {list}"),
    })
}

/// Whether the feature `name` is enabled in `file`: in its package.
pub(crate) fn feature_in(file: usize, name: &str) -> bool {
    match FILE_FEATURES.lock().unwrap_or_else(|e| e.into_inner()).get(file) {
        Some(Some(own)) => own.iter().any(|f| f == name),
        _ => feature(name),
    }
}

/// The host as `dovy` names targets.
fn host() -> String {
    let os = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
    format!("{os}-{arch}")
}

fn target() -> String {
    TARGET.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(host)
}

/// The target's operating system: `linux`, `macos`, `ios`, `android`, `windows`, `wasi`,
/// `web`, or `none` on a microcontroller.
pub fn os() -> String {
    let t = target();
    let os = t.split('-').next().unwrap_or("");
    match os {
        // By its name (`wasm32-web`) or its triple.
        "wasm32" if t.contains("wasi") => "wasi".into(),
        "wasm32" => "web".into(),
        t if t.starts_with("thumb") || t.starts_with("riscv32") => "none".into(),
        _ => os.to_string(),
    }
}

/// The target's architecture: `x64`, `arm64`, `wasm32`, or that of a
/// microcontroller: `thumbv6m`, `thumbv7m`, `thumbv7em`, `thumbv8m` or
/// `riscv32`.
pub fn arch() -> String {
    let t = target();
    if t.starts_with("wasm32") {
        return "wasm32".into();
    }
    // `riscv32imac-none`: the extensions are the target's.
    if t.starts_with("riscv32") {
        return "riscv32".into();
    }
    // `thumbv8m-none`, or its triple `thumbv8m.main-none-eabi`.
    if t.starts_with("thumb") {
        return t.split(['-', '.']).next().unwrap_or("").into();
    }
    t.split('-').nth(1).unwrap_or("").to_string()
}

/// The features a build enables: `default` unless `no_default`, then those
/// asked for, each with the features it lists in `[features]`, transitively.
/// A `dep/feature` entry names a dependency's feature and adds nothing here.
pub fn enabled(table: &[(String, Vec<String>)], asked: &[String], no_default: bool) -> Result<Vec<String>, String> {
    let mut todo: Vec<String> = asked.to_vec();
    if !no_default && let Some((_, d)) = table.iter().find(|(k, _)| k == "default") {
        todo.extend(d.iter().cloned());
    }
    let mut out: Vec<String> = Vec::new();
    while let Some(f) = todo.pop() {
        if f.contains('/') || out.contains(&f) {
            continue;
        }
        match table.iter().find(|(k, _)| *k == f) {
            Some((_, implied)) => todo.extend(implied.iter().cloned()),
            None => {
                let known: Vec<&str> = table.iter().map(|(k, _)| k.as_str()).filter(|k| *k != "default").collect();
                return Err(if known.is_empty() {
                    format!("the feature `{f}` is not declared: add it to [features] in dovy.toml")
                } else {
                    format!("the feature `{f}` is not declared in [features]; the features are {}", known.join(", "))
                });
            }
        }
        out.push(f);
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Vec<(String, Vec<String>)> {
        vec![
            ("default".into(), vec!["json".into()]),
            ("json".into(), vec![]),
            ("search".into(), vec!["json".into(), "metrics/tracing".into()]),
        ]
    }

    #[test]
    fn features_imply_others() {
        assert_eq!(enabled(&table(), &[], false).unwrap(), vec!["json"]);
        assert_eq!(enabled(&table(), &[], true).unwrap(), Vec::<String>::new());
        assert_eq!(enabled(&table(), &["search".into()], true).unwrap(), vec!["json", "search"]);
        assert!(enabled(&table(), &["serch".into()], false).unwrap_err().contains("json, search"));
    }
}

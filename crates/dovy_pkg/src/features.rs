// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The features each package of a build has (chapter 12.7).
//!
//! A package's features are its own: `[features]` of its manifest says
//! which exist and what each enables. The build's root gets those the
//! command line asks for and its `default` list; a dependency gets those
//! its dependents ask for, in `features = [...]` of their dependency entry
//! and as `key/feature` in a feature of their own, with its `default` list
//! unless every dependent says `default-features = false`. A package is
//! compiled once, so what any dependent asks for is enabled for all.

use crate::manifest::{Dep, Manifest};
use crate::resolve::Graph;

/// `[features]` of a manifest.
pub type Table = [(String, Vec<String>)];

/// What enabling `asked`, and `default` when `defaults` is set, enables in
/// `table`: the package's own features, sorted, and the `(key, feature)`
/// pairs that name a feature of a dependency. `who` names a dependency
/// in the error for a feature it does not declare; the root has none.
pub fn closure(
    table: &Table,
    asked: &[String],
    defaults: bool,
    who: Option<&str>,
) -> Result<(Vec<String>, Vec<(String, String)>), String> {
    let mut todo: Vec<String> = asked.to_vec();
    if defaults && let Some((_, d)) = table.iter().find(|(k, _)| k == "default") {
        todo.extend(d.iter().cloned());
    }
    let (mut own, mut theirs): (Vec<String>, Vec<(String, String)>) = (Vec::new(), Vec::new());
    while let Some(f) = todo.pop() {
        if let Some((key, feature)) = f.split_once('/') {
            let pair = (key.to_string(), feature.to_string());
            if !theirs.contains(&pair) {
                theirs.push(pair);
            }
            continue;
        }
        if own.contains(&f) {
            continue;
        }
        match table.iter().find(|(k, _)| *k == f) {
            Some((_, implied)) => todo.extend(implied.iter().cloned()),
            None => {
                let known: Vec<&str> = table.iter().map(|(k, _)| k.as_str()).filter(|k| *k != "default").collect();
                return Err(match (who, known.is_empty()) {
                    (None, true) => format!("the feature `{f}` is not declared: add it to [features] in dovy.toml"),
                    (None, false) => {
                        format!(
                            "the feature `{f}` is not declared in [features]; the features are {}",
                            known.join(", ")
                        )
                    }
                    (Some(who), true) => format!("{who} has no feature `{f}`: it declares none"),
                    (Some(who), false) => format!("{who} has no feature `{f}`; its features are {}", known.join(", ")),
                });
            }
        }
        own.push(f);
    }
    own.sort();
    theirs.sort();
    Ok((own, theirs))
}

/// The features a package's code may ask about, sorted: those of its
/// `[features]`, and its optional dependencies.
pub fn declared(manifest: &Manifest) -> Vec<String> {
    let own = manifest.features.iter().map(|(k, _)| k).filter(|k| *k != "default");
    let optional = manifest.dependencies.iter().filter(|d| d.optional).map(|d| &d.key);
    let mut out: Vec<String> = own.chain(optional).cloned().collect();
    out.sort();
    out.dedup();
    out
}

/// The entry of `manifest` for the dependency it imports as `key`.
fn entry<'a>(manifest: &'a Manifest, key: &str) -> Option<&'a Dep> {
    manifest.dependencies.iter().chain(&manifest.dev_dependencies).find(|d| d.key == key)
}

/// What a build takes of a graph.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Built {
    /// The features of each package, in the graph's order.
    pub features: Vec<Vec<String>>,
    /// Whether each package is part of the build: the root, and what is
    /// reached from it without passing an optional dependency left out.
    pub used: Vec<bool>,
    /// For each package, the keys of its optional dependencies that the
    /// build leaves out.
    pub off: Vec<Vec<String>>,
}

/// The features of each package of `graph` when the command line asks the
/// root for `asked` and, unless `no_default`, its defaults, and which
/// packages the build leaves out.
///
/// An optional dependency is a feature of the package that declares it,
/// by its key: enabled like any other, and by `key/feature`.
pub fn of_graph(graph: &Graph, asked: &[String], no_default: bool) -> Result<Built, String> {
    let count = graph.packages.len();
    // Dependents before what they depend on: the graph has no cycle.
    let mut order = Vec::with_capacity(count);
    let mut state = vec![0u8; count];
    let mut stack = vec![(0usize, 0usize)];
    if count > 0 {
        state[0] = 1;
    }
    while let Some((p, next)) = stack.pop() {
        match graph.packages[p].deps.get(next) {
            Some((_, d)) => {
                stack.push((p, next + 1));
                if state[*d] == 0 {
                    state[*d] = 1;
                    stack.push((*d, 0));
                }
            }
            None => order.push(p),
        }
    }
    order.reverse();

    let mut wanted: Vec<(Vec<String>, bool)> = vec![(Vec::new(), false); count];
    let mut built = Built { features: vec![Vec::new(); count], used: vec![false; count], off: vec![Vec::new(); count] };
    if count > 0 {
        wanted[0] = (asked.to_vec(), !no_default);
        built.used[0] = true;
    }
    for p in order {
        if !built.used[p] {
            continue;
        }
        let package = &graph.packages[p];
        let shown =
            if package.manifest.name.is_empty() { package.name.as_str() } else { package.manifest.name.as_str() };
        let who = (p != 0).then(|| format!("the package `{shown}`"));
        let mut table = package.manifest.features.clone();
        for d in package.manifest.dependencies.iter().filter(|d| d.optional) {
            if !table.iter().any(|(k, _)| *k == d.key) {
                table.push((d.key.clone(), Vec::new()));
            }
        }
        // `key/feature` of an optional dependency asks for the dependency
        // too, which is the feature `key` of this package.
        let optional = |key: &str| package.manifest.dependencies.iter().any(|d| d.optional && d.key == key);
        let mut asks = wanted[p].0.clone();
        let (own, theirs) = loop {
            let (own, theirs) = closure(&table, &asks, wanted[p].1, who.as_deref())?;
            let more: Vec<String> =
                theirs.iter().map(|(k, _)| k).filter(|k| optional(k) && !own.contains(k)).cloned().collect();
            if more.is_empty() {
                break (own, theirs);
            }
            asks.extend(more);
        };
        for (key, d) in &package.deps {
            let found = entry(&package.manifest, key);
            let (features, defaults) = match found {
                Some(e) => (e.features.as_slice(), e.default_features),
                None => (&[][..], true),
            };
            if found.is_some_and(|e| e.optional) && !own.contains(key) {
                built.off[p].push(key.clone());
                continue;
            }
            built.used[*d] = true;
            let want = &mut wanted[*d];
            want.1 |= defaults;
            for f in features.iter().chain(theirs.iter().filter(|(k, _)| k == key).map(|(_, f)| f)) {
                if !want.0.contains(f) {
                    want.0.push(f.clone());
                }
            }
        }
        built.features[p] = own;
    }
    Ok(built)
}

/// `graph` without what `built` leaves out: the packages of the build,
/// each with the dependencies it has in it, and each kept package's
/// place in `graph`. The lock file's entries stay whole, since the file
/// does not depend on the features of one build.
pub fn pruned(graph: &Graph, built: &Built) -> (Graph, Vec<usize>) {
    let kept: Vec<usize> = (0..graph.packages.len()).filter(|p| built.used[*p]).collect();
    let place = |old: usize| kept.iter().position(|k| *k == old);
    let packages = kept
        .iter()
        .map(|&old| {
            let mut package = graph.packages[old].clone();
            package.deps = package
                .deps
                .iter()
                .filter(|(key, _)| !built.off[old].contains(key))
                .filter_map(|(key, d)| Some((key.clone(), place(*d)?)))
                .collect();
            package
        })
        .collect();
    (Graph { packages, lock: graph.lock.clone(), warnings: graph.warnings.clone() }, kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(entries: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        entries.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect()
    }

    #[test]
    fn a_feature_enables_what_it_lists() {
        let t =
            table(&[("default", &["json"]), ("json", &[]), ("search", &["json", "metrics/tracing"]), ("fast", &[])]);
        let asked = vec!["search".to_string()];
        let (own, theirs) = closure(&t, &asked, true, None).unwrap();
        assert_eq!(own, ["json", "search"]);
        assert_eq!(theirs, [("metrics".to_string(), "tracing".to_string())]);
        assert_eq!(closure(&t, &[], false, None).unwrap().0, Vec::<String>::new());
        let e = closure(&t, &["nope".to_string()], true, Some("the package `http`")).unwrap_err();
        assert_eq!(e, "the package `http` has no feature `nope`; its features are json, search, fast");
        let e = closure(&[], &["nope".to_string()], true, Some("the package `http`")).unwrap_err();
        assert_eq!(e, "the package `http` has no feature `nope`: it declares none");
    }

    #[test]
    fn an_optional_dependency_is_left_out_until_a_feature_enables_it() {
        use crate::resolve::Package;
        let package = |name: &str, manifest: &str, deps: &[(&str, usize)]| Package {
            name: name.to_string(),
            root: std::path::PathBuf::from("/p").join(name),
            manifest: crate::manifest::parse(manifest, std::path::Path::new("/p")).unwrap(),
            deps: deps.iter().map(|(k, d)| (k.to_string(), *d)).collect(),
            locked: None,
        };
        let graph = Graph {
            packages: vec![
                package(
                    "",
                    "[package]\nname = \"app\"\n[features]\nfar = [\"opt/far\"]\n[dependencies]\n\
                     lib = { path = \"lib\" }\nopt = { path = \"opt\", optional = true }\n",
                    &[("lib", 1), ("opt", 2)],
                ),
                package("lib", "[package]\nname = \"lib\"\n", &[]),
                package(
                    "opt",
                    "[package]\nname = \"opt\"\n[features]\nfar = []\n[dependencies]\ndeep = { path = \"deep\" }\nlib = { path = \"lib\" }\n",
                    &[("deep", 3), ("lib", 1)],
                ),
                package("deep", "[package]\nname = \"deep\"\n", &[]),
            ],
            lock: Vec::new(),
            warnings: Vec::new(),
        };
        let without = of_graph(&graph, &[], false).unwrap();
        assert_eq!(without.used, [true, true, false, false]);
        assert_eq!(without.off[0], ["opt"]);
        let (taken, kept) = pruned(&graph, &without);
        assert_eq!(kept, [0, 1]);
        assert_eq!(taken.packages[0].deps, [("lib".to_string(), 1)]);
        for asked in ["opt", "far"] {
            let with = of_graph(&graph, &[asked.to_string()], false).unwrap();
            assert_eq!(with.used, [true; 4], "{asked}");
            assert!(with.features[0].contains(&"opt".to_string()), "{asked}");
            assert_eq!(with.features[2], if asked == "far" { vec!["far".to_string()] } else { Vec::new() });
            assert_eq!(pruned(&graph, &with).0.packages[2].deps, [("deep".to_string(), 3), ("lib".to_string(), 1)]);
        }
    }
}

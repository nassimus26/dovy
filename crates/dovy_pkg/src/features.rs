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

/// The entry of `manifest` for the dependency it imports as `key`.
fn entry<'a>(manifest: &'a Manifest, key: &str) -> Option<&'a Dep> {
    manifest.dependencies.iter().chain(&manifest.dev_dependencies).find(|d| d.key == key)
}

/// The features of each package of `graph`, in the graph's order, when
/// the command line asks the root for `asked` and, unless `no_default`,
/// its defaults.
pub fn of_graph(graph: &Graph, asked: &[String], no_default: bool) -> Result<Vec<Vec<String>>, String> {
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
    if count > 0 {
        wanted[0] = (asked.to_vec(), !no_default);
    }
    let mut out = vec![Vec::new(); count];
    for p in order {
        let package = &graph.packages[p];
        let shown =
            if package.manifest.name.is_empty() { package.name.as_str() } else { package.manifest.name.as_str() };
        let who = (p != 0).then(|| format!("the package `{shown}`"));
        let (own, theirs) = closure(&package.manifest.features, &wanted[p].0, wanted[p].1, who.as_deref())?;
        for (key, d) in &package.deps {
            let (features, defaults) = match entry(&package.manifest, key) {
                Some(e) => (e.features.as_slice(), e.default_features),
                None => (&[][..], true),
            };
            let want = &mut wanted[*d];
            want.1 |= defaults;
            for f in features.iter().chain(theirs.iter().filter(|(k, _)| k == key).map(|(_, f)| f)) {
                if !want.0.contains(f) {
                    want.0.push(f.clone());
                }
            }
        }
        out[p] = own;
    }
    Ok(out)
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
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Dovy's own libraries in place of Python packages (chapter 15.10).
//!
//! `import py "sklearn"` binds the facade `learn.compat.sklearn` of the
//! standard library, which has scikit-learn's names over `learn`. A name
//! the facade does not have goes to the Python package, with a warning;
//! a program with no such name has no Python beside it. What a manifest
//! says of a dependency, `native = "only"` or `false`, is a list of
//! `<package>=only` and `<package>=false`, `*` standing for every package.
//! `native = "slugs"`, a dependency whose `[provides]` names the package,
//! is `<package>=slugs:<module>:<facade>`, the facade as the project
//! imports it. `native = "tensor"` on `numpy`, a package of `ASKED`, is
//! `numpy=tensor`.

/// A Python package Dovy replaces: its name on PyPI, the module it is
/// imported as, the library that replaces it, and the facade.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Native<'a> {
    pub package: &'a str,
    pub module: &'a str,
    pub library: &'a str,
    pub facade: &'a str,
    /// Whether a dependency of the project provides it.
    pub provided: bool,
}

pub const NATIVE: &[Native<'static>] = &[
    Native {
        package: "scikit-learn",
        module: "sklearn",
        library: "learn",
        facade: "learn.compat.sklearn",
        provided: false,
    },
    Native {
        package: "requests",
        module: "requests",
        library: "http",
        facade: "http.compat.requests",
        provided: false,
    },
    Native { package: "httpx", module: "httpx", library: "http", facade: "http.compat.httpx", provided: false },
    Native { package: "tomllib", module: "tomllib", library: "toml", facade: "toml.compat.tomllib", provided: false },
    Native { package: "tomli", module: "tomli", library: "toml", facade: "toml.compat.tomllib", provided: false },
    Native { package: "re", module: "re", library: "Regex", facade: "text.compat.re", provided: false },
    Native { package: "regex", module: "regex", library: "Regex", facade: "text.compat.re", provided: false },
    Native {
        package: "hashlib",
        module: "hashlib",
        library: "crypto",
        facade: "crypto.compat.hashlib",
        provided: false,
    },
    Native { package: "hmac", module: "hmac", library: "crypto", facade: "crypto.compat.hmac", provided: false },
    Native {
        package: "secrets",
        module: "secrets",
        library: "crypto",
        facade: "crypto.compat.secrets",
        provided: false,
    },
    Native { package: "base64", module: "base64", library: "Bytes", facade: "encoding.compat.base64", provided: false },
];

/// The packages of Python that a library of Dovy's own replaces only when
/// the project says so, `numpy = { native = "tensor" }`: a program that
/// uses more of them than the facade has would change where its values
/// live.
const ASKED: &[Native<'static>] = &[
    Native { package: "numpy", module: "numpy", library: "tensor", facade: "tensor.compat.numpy", provided: false },
    Native { package: "torch", module: "torch", library: "ml", facade: "ml.compat.torch", provided: false },
];

/// The library that replaces the package `name` of PyPI, given normalized,
/// when it is asked for.
pub fn offered(name: &str) -> Option<&'static str> {
    ASKED.iter().find(|n| n.package == name).map(|n| n.library)
}

/// Dovy's typed bindings of Python packages (15.3): the package, the module
/// that `import py` names, and the binding, which calls that module. A
/// module inside it (`numpy.linalg`) is not the binding's.
const TYPED: &[(&str, &str, &str)] = &[
    ("numpy", "numpy", "python.numpy"),
    ("pandas", "pandas", "python.pandas"),
    ("polars", "polars", "python.polars"),
    ("matplotlib", "matplotlib.pyplot", "python.matplotlib"),
    ("scipy", "scipy", "python.scipy"),
    ("scikit-learn", "sklearn", "python.sklearn"),
    ("xgboost", "xgboost", "python.xgboost"),
    ("lightgbm", "lightgbm", "python.lightgbm"),
    ("onnxruntime", "onnxruntime", "python.onnx"),
    ("transformers", "transformers", "python.huggingface"),
    ("opencv-python", "cv2", "python.opencv"),
    ("opencv-python-headless", "cv2", "python.opencv"),
];

/// The typed binding of the package `name` of PyPI, given normalized: the
/// module, and the binding.
pub fn typed_package(name: &str) -> Option<(&'static str, &'static str)> {
    TYPED.iter().find(|t| t.0 == name).map(|t| (t.1, t.2))
}

/// The binding of the Python module `target` for a project that asks for
/// it, `typed = true`, and has no library of Dovy's own in its place.
pub fn typed_module(target: &str, choices: &[String]) -> Option<&'static str> {
    if of_module(target, choices).is_some_and(|n| !kept(choices, &n)) {
        return None;
    }
    let asked = |package: &str| choices.iter().any(|c| c.strip_suffix("=typed") == Some(package));
    TYPED.iter().find(|t| t.1 == target && asked(t.0)).map(|t| t.2)
}

/// What replaces the Python module `target`: `sklearn`, or a module in it
/// such as `sklearn.linear_model`.
pub fn of_module<'a>(target: &str, choices: &'a [String]) -> Option<Native<'a>> {
    all(choices).find(|n| target.strip_prefix(n.module).is_some_and(|r| r.is_empty() || r.starts_with('.')))
}

/// What replaces the package `name` of PyPI, given normalized.
pub fn of_package<'a>(name: &str, choices: &'a [String]) -> Option<Native<'a>> {
    all(choices).find(|n| n.package == name)
}

/// What the project's dependencies provide, by its choice, what it asks
/// for of `ASKED`, then what replaces a package by itself.
fn all(choices: &[String]) -> impl Iterator<Item = Native<'_>> {
    let provided = choices.iter().filter_map(|c| {
        let (package, how) = c.split_once('=')?;
        let mut parts = how.split(':');
        let (library, module, facade) = (parts.next()?, parts.next()?, parts.next()?);
        Some(Native { package, module, library, facade, provided: true })
    });
    provided.chain(ASKED.iter().copied().filter(|n| asked(choices, n))).chain(NATIVE.iter().copied())
}

/// Whether the project names the library of `n` for its package.
fn asked(choices: &[String], n: &Native) -> bool {
    choices.iter().any(|c| c.split_once('=') == Some((n.package, n.library)))
}

/// Whether a project keeps `n`'s Python package everywhere.
pub fn kept(choices: &[String], n: &Native) -> bool {
    !n.provided && !asked(choices, n) && said(choices, n, "only").is_none() && said(choices, n, "false").is_some()
}

/// Whether a project refuses `n`'s Python package.
pub fn only(choices: &[String], n: &Native) -> bool {
    said(choices, n, "only").is_some()
}

fn said<'a>(choices: &'a [String], n: &Native, what: &str) -> Option<&'a String> {
    choices.iter().find(|c| c.split_once('=').is_some_and(|(p, w)| w == what && (p == n.package || p == "*")))
}

/// `max_iter` as `maxIter`: a name of Python in Dovy's shape. A `_` that
/// starts or ends it stays.
pub fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    let end = name.trim_end_matches('_').len();
    for (i, c) in name.char_indices() {
        if c == '_' && i > 0 && i < end {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// The names a facade's `text` declares `pub` at its top level.
pub fn declared(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|l| {
            let mut words = l.strip_prefix("pub ")?.split_whitespace();
            let mut kind = words.next()?;
            if kind == "shared" {
                kind = words.next()?;
            }
            if !["fun", "class", "value", "enum", "trait", "const", "type"].contains(&kind) {
                return None;
            }
            let name = words.next()?;
            Some(&name[..name.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(name.len())])
        })
        .collect()
}

/// A Python module a file imports: the module, and the name it has there.
pub struct PyImport<'a> {
    pub target: &'a str,
    pub bind: &'a str,
}

/// The Python modules `text` imports.
pub fn imports(text: &str) -> Vec<PyImport<'_>> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let l = l.strip_prefix("pub ").map_or(l, str::trim_start);
            let rest = l.strip_prefix("import ")?.trim_start().strip_prefix("py")?.trim_start().strip_prefix('"')?;
            let (target, after) = rest.split_once('"')?;
            let bind = match after.trim_start().strip_prefix("as ") {
                Some(a) => {
                    let a = a.trim_start();
                    &a[..a.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(a.len())]
                }
                None => target.rsplit('.').next().unwrap_or(target),
            };
            Some(PyImport { target, bind })
        })
        .collect()
}

/// The names `text` takes from the module it imports as `bind`, each once:
/// `KMeans` for `sk.KMeans`, and an empty one where the module is used as
/// a value. What a comment line holds does not count; what a string holds
/// does, which at worst keeps Python beside a program that needs none.
pub fn used<'a>(text: &'a str, bind: &str) -> Vec<&'a str> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines() {
        let l = line.trim_start();
        if l.starts_with("//") || l.starts_with("import ") || l.starts_with("pub import ") {
            continue;
        }
        let mut at = 0;
        while let Some(i) = line[at..].find(bind) {
            let start = at + i;
            at = start + bind.len();
            // `${sk.f()}` has the module right after a `{`, `$sk` after a `$`.
            if line[..start].ends_with(|c: char| word(c) || c == '.') || line[at..].starts_with(word) {
                continue;
            }
            let rest = &line[at..];
            let name = match rest.strip_prefix('.') {
                Some(r) => &r[..r.find(|c: char| !word(c)).unwrap_or(r.len())],
                None => "",
            };
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// The names `text` takes from the Python module `i` that the facade,
/// which declares `has`, does not have.
pub fn gaps<'a>(text: &'a str, i: &PyImport<'_>, has: &[&str]) -> Vec<&'a str> {
    used(text, i.bind).into_iter().filter(|n| !has.contains(n) && !has.contains(&camel(n).as_str())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_modules() {
        assert_eq!(camel("max_iter"), "maxIter");
        assert_eq!(camel("coef_"), "coef_");
        assert_eq!(camel("cluster_centers_"), "clusterCenters_");
        assert_eq!(camel("KMeans"), "KMeans");
        assert_eq!(of_module("sklearn.linear_model", &[]).map(|n| n.library), Some("learn"));
        assert!(of_module("sklearnex", &[]).is_none());
        let mine = ["*=false".to_string(), "python-slugify=slugs:slugify:slugs.compat".to_string()];
        let slugs = of_module("slugify", &mine).unwrap();
        assert_eq!((slugs.library, slugs.facade), ("slugs", "slugs.compat"));
        assert_eq!(of_package("python-slugify", &mine), Some(slugs));
        assert!(!kept(&mine, &slugs) && kept(&mine, &NATIVE[0]));
        // Only when it is asked for, whatever `prefer-native` says.
        assert!(of_module("numpy", &[]).is_none());
        let mine = ["*=false".to_string(), "numpy=tensor".to_string()];
        let numpy = of_module("numpy.linalg", &mine).unwrap();
        assert_eq!((numpy.library, numpy.facade), ("tensor", "tensor.compat.numpy"));
        assert!(!kept(&mine, &numpy) && of_module("torch", &mine).is_none());
        let says = |c: &[&str]| {
            let c: Vec<String> = c.iter().map(|s| s.to_string()).collect();
            (kept(&c, &NATIVE[0]), only(&c, &NATIVE[0]))
        };
        assert_eq!(says(&[]), (false, false));
        assert_eq!(says(&["*=false"]), (true, false));
        assert_eq!(says(&["*=false", "scikit-learn=only"]), (false, true));
        assert_eq!(says(&["pandas=false"]), (false, false));
        let typed = |target, c: &[&str]| typed_module(target, &c.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(typed("numpy", &["numpy=typed"]), Some("python.numpy"));
        assert_eq!((typed("numpy", &[]), typed("numpy.linalg", &["numpy=typed"])), (None, None));
        assert_eq!(typed("sklearn", &["scikit-learn=typed"]), None);
        assert_eq!(typed("sklearn", &["scikit-learn=false", "scikit-learn=typed"]), Some("python.sklearn"));
    }

    #[test]
    fn gaps_are_the_names_a_facade_lacks() {
        let text = "import py \"sklearn.svm\"\nimport py \"sklearn\" as sk\n\n// sk.Comment\nfun main() {\n    \
                    let m = sk.KMeans(2)\n    print(\"${sk.r2_score(a, b)}\")\n    ask.no(svm.SVC())\n    f(sk)\n}\n";
        let found = imports(text);
        assert_eq!((found[0].target, found[0].bind, found[1].bind), ("sklearn.svm", "svm", "sk"));
        let has = declared("pub class KMeans(pub n: Int) {\npub fun r2Score(a: Int): f64 = 1.0\nfun hidden() {}\n");
        assert_eq!(has, ["KMeans", "r2Score"]);
        assert_eq!(gaps(text, &found[1], &has), [""]);
        assert_eq!(gaps(text, &found[0], &has), ["SVC"]);
    }
}

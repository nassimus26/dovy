// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Versions and version requirements (chapter 12.4, *Versions are Git
//! tags*).

use std::cmp::Ordering;
use std::fmt;

/// `1.4.2`, or a pre-release such as `2.0.0-beta.1`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// The dot-separated identifiers after `-`; empty for a release.
    pub pre: Vec<String>,
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_string).collect::<Vec<_>>()),
            None => (s, Vec::new()),
        };
        if pre.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric())) {
            return None;
        }
        let nums: Vec<&str> = core.split('.').collect();
        if nums.len() != 3 {
            return None;
        }
        let num = |s: &str| -> Option<u64> {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0')) {
                return None;
            }
            s.parse().ok()
        };
        Some(Version { major: num(nums[0])?, minor: num(nums[1])?, patch: num(nums[2])?, pre })
    }

    /// The version a tag names: `v1.4.2` or `1.4.2`, under `dir/` for a
    /// package in a subdirectory.
    pub fn from_tag(tag: &str, dir: &str) -> Option<Version> {
        let rest = if dir.is_empty() { tag } else { tag.strip_prefix(dir)?.strip_prefix('/')? };
        Version::parse(rest.strip_prefix('v').unwrap_or(rest))
    }

    pub fn is_pre(&self) -> bool {
        !self.pre.is_empty()
    }

    fn release(&self) -> (u64, u64, u64) {
        (self.major, self.minor, self.patch)
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.release().cmp(&other.release()).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&other.pre) {
                    let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if o != Ordering::Equal {
                        return o;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
}

/// A requirement: `1.4` (caret), `~1.4.2`, `=1.4.2`, `>=1.2, <1.6`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Req {
    text: String,
    bounds: Vec<(Op, Version)>,
}

impl Req {
    pub fn parse(s: &str) -> Result<Req, String> {
        let bad =
            || format!("`{s}` is not a version requirement; write one like `1.4`, `~1.4.2`, `=1.4.2` or `>=1.2, <1.6`");
        let mut bounds = Vec::new();
        for part in s.split(',').map(str::trim) {
            if part.is_empty() {
                return Err(bad());
            }
            let (op, rest) = if let Some(r) = part.strip_prefix(">=") {
                (">=", r)
            } else if let Some(r) = part.strip_prefix("<=") {
                ("<=", r)
            } else if let Some(r) = part.strip_prefix('>') {
                (">", r)
            } else if let Some(r) = part.strip_prefix('<') {
                ("<", r)
            } else if let Some(r) = part.strip_prefix('=') {
                ("=", r)
            } else if let Some(r) = part.strip_prefix('~') {
                ("~", r)
            } else if let Some(r) = part.strip_prefix('^') {
                ("^", r)
            } else {
                ("^", part)
            };
            let rest = rest.trim();
            let (pre, core) = match rest.split_once('-') {
                Some((c, p)) => (Some(p), c),
                None => (None, rest),
            };
            let nums: Vec<u64> =
                core.split('.').map(|n| n.parse::<u64>()).collect::<Result<_, _>>().map_err(|_| bad())?;
            if nums.is_empty() || nums.len() > 3 || (pre.is_some() && nums.len() != 3) {
                return Err(bad());
            }
            let full = |n: &[u64]| Version {
                major: n[0],
                minor: n.get(1).copied().unwrap_or(0),
                patch: n.get(2).copied().unwrap_or(0),
                pre: pre.map(|p| p.split('.').map(str::to_string).collect()).unwrap_or_default(),
            };
            let low = full(&nums);
            let v = |a: u64, b: u64, c: u64| Version { major: a, minor: b, patch: c, pre: Vec::new() };
            match op {
                "=" if nums.len() == 3 => bounds.push((Op::Eq, low)),
                "=" => return Err(bad()),
                ">=" => bounds.push((Op::Ge, low)),
                ">" => bounds.push((Op::Gt, low)),
                "<=" => bounds.push((Op::Le, low)),
                "<" => bounds.push((Op::Lt, low)),
                "~" => {
                    let high = if nums.len() == 1 { v(nums[0] + 1, 0, 0) } else { v(nums[0], nums[1] + 1, 0) };
                    bounds.push((Op::Ge, low));
                    bounds.push((Op::Lt, high));
                }
                _ => {
                    // Caret: the leftmost non-zero component may not change;
                    // before 1.0 the minor version is the breaking one.
                    let high = match (nums[0], nums.get(1).copied(), nums.get(2).copied()) {
                        (0, Some(0), Some(p)) => v(0, 0, p + 1),
                        (0, Some(0), None) => v(0, 1, 0),
                        (0, Some(m), _) => v(0, m + 1, 0),
                        (0, None, _) => v(1, 0, 0),
                        (a, _, _) => v(a + 1, 0, 0),
                    };
                    bounds.push((Op::Ge, low));
                    bounds.push((Op::Lt, high));
                }
            }
        }
        Ok(Req { text: s.trim().to_string(), bounds })
    }

    /// Whether `v` satisfies the requirement. A pre-release matches only a
    /// requirement that names a pre-release of the same version.
    pub fn matches(&self, v: &Version) -> bool {
        if v.is_pre() && !self.bounds.iter().any(|(_, b)| b.is_pre() && b.release() == v.release()) {
            return false;
        }
        self.bounds.iter().all(|(op, b)| match op {
            Op::Eq => v == b,
            Op::Gt => v > b,
            Op::Ge => v >= b,
            Op::Lt => v < b && !(v.is_pre() && !b.is_pre() && v.release() == b.release()),
            Op::Le => v <= b,
        })
    }

    /// Whether the requirement is written with comparisons (`>=`, `<`),
    /// so that it may span several major versions.
    pub fn is_range(&self) -> bool {
        self.text.contains('<') || self.text.contains('>')
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Req {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// The compatibility line of a version: its major version, or `0.minor`
/// before 1.0. One version per line may be in a build.
pub fn line(v: &Version) -> (u64, u64) {
    if v.major == 0 { (0, v.minor) } else { (v.major, 0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn requirements_match_as_the_table_says() {
        let r = |s: &str| Req::parse(s).unwrap();
        assert!(r("1.4").matches(&v("1.4.0")) && r("1.4").matches(&v("1.9.9")) && !r("1.4").matches(&v("2.0.0")));
        assert!(!r("1.4").matches(&v("1.3.9")));
        assert!(r("^1.4").matches(&v("1.5.0")));
        assert!(r("0.9").matches(&v("0.9.7")) && !r("0.9").matches(&v("0.10.0")));
        assert!(r("~1.4.2").matches(&v("1.4.9")) && !r("~1.4.2").matches(&v("1.5.0")));
        assert!(r("=1.4.2").matches(&v("1.4.2")) && !r("=1.4.2").matches(&v("1.4.3")));
        assert!(r(">=1.2, <1.6").matches(&v("1.5.9")) && !r(">=1.2, <1.6").matches(&v("1.6.0")));
        // Pre-releases only when asked for.
        assert!(!r("2").matches(&v("2.0.0-beta.1")));
        assert!(!r("1.4").matches(&v("2.0.0-beta.1")));
        assert!(r("2.0.0-beta.1").matches(&v("2.0.0-beta.2")));
        assert!(r("2").matches(&v("2.0.0")));
        assert!(Req::parse("1.x").is_err() && Req::parse("").is_err());
    }

    #[test]
    fn versions_order_with_pre_releases_first() {
        assert!(v("2.0.0-beta.1") < v("2.0.0-beta.2"));
        assert!(v("2.0.0-beta.2") < v("2.0.0-beta.10"));
        assert!(v("2.0.0-alpha") < v("2.0.0-beta"));
        assert!(v("2.0.0-rc.1") < v("2.0.0"));
        assert_eq!(Version::from_tag("v1.4.2", ""), Some(v("1.4.2")));
        assert_eq!(Version::from_tag("packages/core/v2.0.1", "packages/core"), Some(v("2.0.1")));
        assert_eq!(Version::from_tag("v2.0.1", "packages/core"), None);
        assert_eq!(Version::from_tag("release-1", ""), None);
        assert_eq!(Version::parse("01.2.3"), None);
    }
}

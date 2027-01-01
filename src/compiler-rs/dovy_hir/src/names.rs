// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The names of derived queries (chapter 24.6), read once for every kind
//! of repository: `findDistinctTop3ByTitleContainingIgnoreCaseAndViewsGreaterThanOrderByViewsDesc`
//! becomes a verb, a limit, conditions on fields with their operators,
//! joined by `And` and `Or`, and an order. The query names no store: the
//! relational kind writes SQL from it and the document kind a MongoDB
//! filter, each checking the parameters against the fields and refusing
//! the operators its store has not.

use crate::repo::{OPERATORS, upper_first};

/// The verbs a name starts with, and the operation each stands for.
pub(crate) const VERBS: [(&str, &str); 9] = [
    ("find", "find"),
    ("stream", "stream"),
    ("get", "get"),
    ("read", "find"),
    ("query", "find"),
    ("count", "count"),
    ("exists", "exists"),
    ("delete", "delete"),
    ("remove", "delete"),
];

/// How a condition is joined to the one before it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Join {
    And,
    Or,
}

/// One condition: a field, by its index among the words given, and an
/// operator of [`OPERATORS`] (`""` for equality).
#[derive(Debug)]
pub(crate) struct Cond {
    pub(crate) field: usize,
    pub(crate) op: &'static str,
    pub(crate) ignore_case: bool,
    /// How it is joined to the condition before it; `None` for the first.
    pub(crate) join: Option<Join>,
}

/// A name read as a query.
#[derive(Debug)]
pub(crate) struct Query {
    /// The operation: `find` for `read` and `query` too.
    pub(crate) verb: &'static str,
    pub(crate) distinct: bool,
    /// `First` or `Top`, with their count (1 when none is written).
    pub(crate) limit: Option<usize>,
    pub(crate) conds: Vec<Cond>,
    /// Fields to order by, each descending or not.
    pub(crate) order: Vec<(usize, bool)>,
}

impl Query {
    /// Whether the name asked for the first rows only.
    pub(crate) fn first(&self) -> bool {
        self.limit.is_some()
    }
}

/// Why a name is not a query; each kind words the field errors itself.
pub(crate) enum NameError {
    /// A message ready to show.
    Message(String),
    /// No field's word starts the text `here`.
    UnknownField(String),
    /// The field at `field` is followed by `after`, which is no operator.
    NoOperator { field: usize, after: String },
}

/// Read `name` as a query over fields named by `words` (in camel case,
/// `authorName` for `author.name`). `not_query` is the message when the
/// name starts with no verb.
pub(crate) fn parse(name: &str, words: &[String], not_query: impl FnOnce() -> String) -> Result<Query, NameError> {
    let Some(&(prefix, verb)) = VERBS.iter().find(|(p, _)| name.starts_with(p)) else {
        return Err(NameError::Message(not_query()));
    };
    let mut rest = &name[prefix.len()..];
    let mut distinct = false;
    let mut limit = None;
    if let Some(r) = rest.strip_prefix("Distinct") {
        distinct = true;
        rest = r;
    }
    for word in ["First", "Top"] {
        if let Some(r) = rest.strip_prefix(word) {
            let digits: String = r.chars().take_while(char::is_ascii_digit).collect();
            limit = Some(digits.parse().unwrap_or(1));
            rest = &r[digits.len()..];
        }
    }
    if let Some(r) = rest.strip_prefix("One") {
        rest = r;
    }
    let (conds, order) = match rest.find("OrderBy") {
        Some(i) => (&rest[..i], &rest[i + "OrderBy".len()..]),
        None => (rest, ""),
    };
    // Words between the verb and `By` name what is read, and are not
    // part of the query: `getWithOrdersById`.
    let conds = if let Some(c) = conds.strip_prefix("By") {
        c
    } else if conds == "All" || conds.is_empty() {
        ""
    } else if let Some(i) = conds.find("By").filter(|i| conds[..*i].chars().next().is_some_and(char::is_uppercase)) {
        &conds[i + 2..]
    } else {
        return Err(NameError::Message(format!(
            "`{name}`: expected `By` and the fields to look for, after `{prefix}`"
        )));
    };
    let (conds, all_ignore) = match conds.strip_suffix("AllIgnoreCase") {
        Some(c) => (c, true),
        None => (conds, false),
    };
    // The longest word first: `authorName` before `author`.
    let mut by_len: Vec<usize> = (0..words.len()).collect();
    by_len.sort_by_key(|i| std::cmp::Reverse(words[*i].len()));
    let field_at = |here: &str| by_len.iter().copied().find(|i| here.starts_with(&upper_first(&words[*i])));
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut join = None;
    while pos < conds.len() {
        let here = &conds[pos..];
        let Some(field) = field_at(here) else {
            return Err(NameError::UnknownField(here.to_string()));
        };
        pos += words[field].len();
        let after = &conds[pos..];
        let Some(op) = OPERATORS.iter().copied().find(|op| {
            after.strip_prefix(*op).is_some_and(|r| {
                let r = r.strip_prefix("IgnoreCase").unwrap_or(r);
                r.is_empty() || r.starts_with("And") || r.starts_with("Or")
            })
        }) else {
            return Err(NameError::NoOperator { field, after: after.to_string() });
        };
        pos += op.len();
        let mut ignore_case = all_ignore;
        if conds[pos..].starts_with("IgnoreCase") {
            pos += "IgnoreCase".len();
            ignore_case = true;
        }
        out.push(Cond { field, op, ignore_case, join });
        let r = &conds[pos..];
        if let Some(r2) = r.strip_prefix("And") {
            join = Some(Join::And);
            pos = conds.len() - r2.len();
        } else if let Some(r2) = r.strip_prefix("Or") {
            join = Some(Join::Or);
            pos = conds.len() - r2.len();
        } else if !r.is_empty() {
            return Err(NameError::Message(format!("`{name}`: expected `And` or `Or` before `{r}`")));
        }
    }
    let mut orders = Vec::new();
    let mut o = order;
    while !o.is_empty() {
        let Some(field) = field_at(o) else {
            return Err(NameError::UnknownField(o.to_string()));
        };
        o = &o[words[field].len()..];
        if let Some(r) = o.strip_prefix("Desc") {
            orders.push((field, true));
            o = r;
        } else {
            orders.push((field, false));
            o = o.strip_prefix("Asc").unwrap_or(o);
        }
    }
    Ok(Query { verb, distinct, limit, conds: out, order: orders })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_as_queries() {
        let words: Vec<String> = ["title", "author", "authorName", "views"].iter().map(|s| s.to_string()).collect();
        let Ok(q) = parse("findTop3ByAuthorNameIgnoreCaseOrViewsGreaterThanOrderByViewsDesc", &words, String::new)
        else {
            panic!("not read");
        };
        assert_eq!((q.verb, q.limit, q.conds.len()), ("find", Some(3), 2));
        assert_eq!((q.conds[0].field, q.conds[0].op, q.conds[0].ignore_case), (2, "", true));
        assert_eq!((q.conds[1].field, q.conds[1].op, q.conds[1].join), (3, "GreaterThan", Some(Join::Or)));
        assert_eq!(q.order, vec![(3, true)]);
        assert!(matches!(parse("findByPages", &words, String::new), Err(NameError::UnknownField(w)) if w == "Pages"));
        assert!(matches!(parse("countAll", &words, String::new), Ok(q) if q.conds.is_empty() && q.verb == "count"));
    }
}

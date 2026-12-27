// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Conditions on types (chapter 32.2): `type Port = Int where 1 <= it and
//! it <= 65535`. The first stage reads a condition that compares `it`, an
//! integer, or `it.count`, of a list, with integer constants. Such a
//! condition is a set of integers, kept as intervals: what is known about
//! a value is a set too, so a condition is proved when the known set lies
//! inside it, and disproved when the two do not meet.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};
use smallvec::smallvec;

use crate::check::prove::{Exact, Form, Ineq};

/// The ends of a set that has none: every number a condition names lies
/// strictly between them, so `LEAST` reads as "however small" and `MOST`
/// as "however large", and sums of one stay inside 64 bits, which is what
/// the compiler written in Dovy computes with.
pub(crate) const LEAST: i128 = -(1 << 62);
pub(crate) const MOST: i128 = 1 << 62;

/// Whether a constant is one a set can name.
pub(crate) fn named(n: i128) -> bool {
    LEAST + 1 < n && n < MOST - 1
}

/// A set of integers: closed intervals in order, none touching the next.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Set(pub Vec<(i128, i128)>);

impl Set {
    pub fn all() -> Set {
        Set(vec![(LEAST, MOST)])
    }

    pub fn between(lo: i128, hi: i128) -> Set {
        let (lo, hi) = (lo.max(LEAST), hi.min(MOST));
        Set(if lo <= hi { vec![(lo, hi)] } else { Vec::new() })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn union(&self, other: &Set) -> Set {
        let mut all: Vec<(i128, i128)> = self.0.iter().chain(&other.0).copied().collect();
        all.sort();
        let mut out: Vec<(i128, i128)> = Vec::new();
        for (lo, hi) in all {
            match out.last_mut() {
                Some(last) if lo <= last.1 + 1 => last.1 = last.1.max(hi),
                _ => out.push((lo, hi)),
            }
        }
        Set(out)
    }

    pub fn intersect(&self, other: &Set) -> Set {
        let mut out = Vec::new();
        for &(a, b) in &self.0 {
            for &(c, d) in &other.0 {
                let (lo, hi) = (a.max(c), b.min(d));
                if lo <= hi {
                    out.push((lo, hi));
                }
            }
        }
        out.sort();
        Set(out)
    }

    pub fn complement(&self) -> Set {
        let mut out = Vec::new();
        let mut next = LEAST;
        for &(lo, hi) in &self.0 {
            if next < lo {
                out.push((next, lo - 1));
            }
            next = hi + 1;
        }
        if next <= MOST {
            out.push((next, MOST));
        }
        Set(out)
    }

    /// Whether every number of the set is in `other`.
    pub fn within(&self, other: &Set) -> bool {
        self.intersect(&other.complement()).is_empty()
    }

    /// The least and greatest numbers, when there are any.
    pub fn ends(&self) -> Option<(i128, i128)> {
        Some((self.0.first()?.0, self.0.last()?.1))
    }
}

/// What a condition speaks of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    /// `it`, an integer.
    It,
    /// `it.count`, of a list.
    Count,
}

/// The condition of a type alias.
#[derive(Debug, Clone)]
pub struct Cond {
    /// The alias, as messages name it.
    pub name: String,
    /// The condition as written.
    pub text: String,
    pub subject: Subject,
    pub set: Set,
    /// The condition as the proof procedure takes it (32.9), in the order
    /// written; place 0 is the subject.
    pub(crate) form: Form,
}

/// What a condition that this stage does not read is told.
pub(crate) const UNREAD: &str = "for now a type's condition compares `it`, an integer, or `it.count`, of a collection, \
     with integer constants, joined by `and`, `or` and `not` (32.16)";

/// What a type with a condition is told where this stage does not check it.
pub(crate) const UNCHECKED: &str = "for now a type with a condition is the whole type of a parameter or of the result of a \
     top-level function, of a `let` or `var` that is given its value, or of a field of a value or a class that no \
     annotation builds or changes (32.16)";

/// The annotations that change nothing of the fields of the type, or of the
/// field, that they are on.
const SAYING: &[&str] = &["Data", "Deprecated", "Experimental", "Hidden", "Key", "MustUse", "Suppress", "When"];

/// Whether an annotation on the declaration may have the compiler make or
/// change the values of its fields.
pub(crate) fn made(decl: &SyntaxNode) -> bool {
    decl.children().filter(|n| n.kind() == ANNOTATION).any(|a| {
        let name = a.children().find(|n| n.kind() == PATH).map(|p| p.text().to_string());
        !SAYING.contains(&name.unwrap_or_default().as_str())
    })
}

/// The set a written condition describes, its form, and what it speaks of.
pub(crate) fn read(node: &SyntaxNode) -> Result<(Subject, Set, Form), TextRange> {
    let mut subject = None;
    let (set, form) = set_of(node, &mut subject)?;
    Ok((subject.ok_or(node.text_range())?, set, form))
}

/// `place 0 <= n`, and `n <= place 0`.
fn at_most(n: i128) -> Form {
    Form::One(Ineq { terms: smallvec![(0, 1)], k: Exact::new(n) })
}

fn at_least(n: i128) -> Form {
    Form::One(Ineq { terms: smallvec![(0, -1)], k: Exact::new(-n) })
}

/// The same for a condition given as text, or `None` when this stage does
/// not read it.
pub fn written(text: &str) -> Option<(Subject, Set)> {
    let tree = dovy_syntax::parse(&format!("type T = Int where {text}\n")).syntax();
    let clause = tree.descendants().find(|n| n.kind() == WHERE_CLAUSE)?;
    read(&clause.children().next()?).ok().map(|(subject, set, _)| (subject, set))
}

fn set_of(node: &SyntaxNode, subject: &mut Option<Subject>) -> Result<(Set, Form), TextRange> {
    let fail = Err(node.text_range());
    match node.kind() {
        PAREN_EXPR => match node.children().next() {
            Some(inner) => set_of(&inner, subject),
            None => fail,
        },
        PREFIX_EXPR if node.first_token().is_some_and(|t| t.kind() == NOT_KW) => match node.children().next() {
            Some(inner) => {
                let (set, form) = set_of(&inner, subject)?;
                Ok((set.complement(), form.contrary()))
            }
            None => fail,
        },
        BIN_EXPR => {
            let ops: Vec<_> = node
                .children_with_tokens()
                .filter_map(|e| e.into_token())
                .filter(|t| !t.kind().is_trivia())
                .map(|t| t.kind())
                .collect();
            let mut sides = node.children();
            let (Some(l), Some(r)) = (sides.next(), sides.next()) else { return fail };
            let Some(&op) = ops.last() else { return fail };
            match op {
                AND_KW => {
                    let ((a, f), (b, g)) = (set_of(&l, subject)?, set_of(&r, subject)?);
                    Ok((a.intersect(&b), Form::All(vec![f, g])))
                }
                OR_KW => {
                    let ((a, f), (b, g)) = (set_of(&l, subject)?, set_of(&r, subject)?);
                    Ok((a.union(&b), Form::Any(vec![f, g])))
                }
                IN_KW => {
                    names(&l, subject)?;
                    let (lo, hi) = in_range(&r).ok_or(r.text_range())?;
                    let (set, form) = (Set::between(lo, hi), Form::All(vec![at_least(lo), at_most(hi)]));
                    Ok(if ops.contains(&NOT_KW) { (set.complement(), form.contrary()) } else { (set, form) })
                }
                LT | LTEQ | GT | GTEQ | EQ2 | NEQ => {
                    // `it < 5`, or `5 > it` turned around.
                    let (n, op) = match (number(&l), number(&r)) {
                        (None, Some(n)) => {
                            names(&l, subject)?;
                            (n, op)
                        }
                        (Some(n), None) => {
                            names(&r, subject)?;
                            let turned = match op {
                                LT => GT,
                                LTEQ => GTEQ,
                                GT => LT,
                                GTEQ => LTEQ,
                                other => other,
                            };
                            (n, turned)
                        }
                        _ => return fail,
                    };
                    Ok(match op {
                        LT => (Set::between(LEAST, n - 1), at_most(n - 1)),
                        LTEQ => (Set::between(LEAST, n), at_most(n)),
                        GT => (Set::between(n + 1, MOST), at_least(n + 1)),
                        GTEQ => (Set::between(n, MOST), at_least(n)),
                        EQ2 => (Set::between(n, n), Form::All(vec![at_most(n), at_least(n)])),
                        _ => (Set::between(n, n).complement(), Form::Any(vec![at_most(n - 1), at_least(n + 1)])),
                    })
                }
                _ => fail,
            }
        }
        _ => fail,
    }
}

/// The least and greatest number of `a..b` or `a..<b` between two constants.
fn in_range(node: &SyntaxNode) -> Option<(i128, i128)> {
    if node.kind() != RANGE_EXPR {
        return None;
    }
    let mut ends = node.children();
    let (lo, hi) = (number(&ends.next()?)?, number(&ends.next()?)?);
    let open = node.children_with_tokens().filter_map(|e| e.into_token()).any(|t| t.kind() == DOT2_LT);
    Some((lo, if open { hi - 1 } else { hi }))
}

/// `it` or `it.count`: every part of a condition names the same one.
fn names(node: &SyntaxNode, subject: &mut Option<Subject>) -> Result<(), TextRange> {
    let it = |n: &SyntaxNode| n.kind() == PATH_EXPR && n.text() == "it";
    let found = match node.kind() {
        PATH_EXPR if it(node) => Subject::It,
        FIELD_EXPR
            if node.children().next().is_some_and(|b| it(&b))
                && node.children().nth(1).is_some_and(|n| n.kind() == NAME_REF && n.text() == "count") =>
        {
            Subject::Count
        }
        PAREN_EXPR => return node.children().next().map_or(Err(node.text_range()), |n| names(&n, subject)),
        _ => return Err(node.text_range()),
    };
    match *subject {
        Some(s) if s != found => Err(node.text_range()),
        _ => {
            *subject = Some(found);
            Ok(())
        }
    }
}

/// An integer constant: a literal, with its sign.
pub(crate) fn number(e: &SyntaxNode) -> Option<i128> {
    let (neg, lit) = match e.kind() {
        LITERAL => (false, e.clone()),
        PREFIX_EXPR if e.first_token().is_some_and(|t| t.kind() == MINUS) => {
            (true, e.children().find(|n| n.kind() == LITERAL)?)
        }
        PAREN_EXPR => return number(&e.children().next()?),
        _ => return None,
    };
    let tok = lit.first_token().filter(|t| t.kind() == INT_NUMBER)?;
    let text = tok.text().replace('_', "");
    let v = match text.get(..2) {
        Some("0x") => u128::from_str_radix(&text[2..], 16),
        Some("0b") => u128::from_str_radix(&text[2..], 2),
        Some("0o") => u128::from_str_radix(&text[2..], 8),
        _ => text.parse::<u128>(),
    }
    .ok()?;
    let v = i128::try_from(v).ok()?;
    Some(if neg { -v } else { v }).filter(|n| named(*n))
}

/// `text` on one line.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_join_meet_and_turn_over() {
        let port = Set::between(1, 65535);
        assert!(Set::between(80, 80).within(&port));
        assert!(!Set::between(0, 80).within(&port));
        assert!(Set::between(-5, 0).intersect(&port).is_empty());
        let not_zero = Set::between(0, 0).complement();
        assert_eq!(not_zero.0, vec![(LEAST, -1), (1, MOST)]);
        assert_eq!(not_zero.complement(), Set::between(0, 0));
        assert_eq!(Set::between(1, 3).union(&Set::between(4, 9)), Set::between(1, 9));
        assert_eq!(Set::between(1, 3).union(&Set::between(5, 9)).0.len(), 2);
        assert_eq!(Set::all().complement(), Set::default());
        assert_eq!(port.ends(), Some((1, 65535)));
    }
}

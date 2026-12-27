// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The contract of a function (chapter 32.6): `requires from <= to` and
//! `ensures result.count == to - from`, as written after its signature. A
//! clause is read here into comparisons of sums, whose places are the
//! parameters it names, or their counts, and `result`, and into bounds of
//! its floats, which `conds.rs` makes integers of. `check/contract.rs`
//! says it of the arguments of a call and of what a `return` gives.

pub mod compat;

use std::collections::{BTreeMap, HashSet};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::ast::{AstNode, CallExpr};
use dovy_syntax::{SyntaxNode, TextRange};

use crate::check::known::{Linear, compared};
use crate::check::opaque::{CALLED, said_true};
use crate::check::prove::{Form, MOST_PLACES};
use crate::collect::{Cx, Source};
use crate::conds::{at_least, at_most, float, number, one_line, rank, turned};
use crate::{AdtId, BinOp, FloatTy, FuncId, Hir, Param, Ty};

/// The coefficients of a comparison add up to less than this, so that a
/// check adds two halves of 32 bits in an `Int` each.
const COEFF_END: i128 = 1 << 30;

const HELP: &str = "for now a clause compares sums of the function's integers, of the counts of its collections and of the \
                    `byteCount` of its strings, or a float with a constant, joined by `and`, `or` and `not` (32.16)";

/// What a comparison of a float that is not a bound is told (32.1).
pub(crate) const NOT_BOUNDS: &str = "a clause compares a float with constants by `<`, `<=`, `>` and `>=`, joined by `and` and \
                          `or`: each is false for NaN, so NaN never meets it (32.1)";

const CALL_HELP: &str = "a predicate is a function that returns a `Bool`, called on parameters, `result` and integers: \
                         `isOrdered(xs)` (32.7)";

/// What a clause names: a parameter, by its index, or the result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Named {
    pub param: Option<usize>,
    /// Its count, for a list, or its `byteCount`, for a string.
    pub count: bool,
    /// The float it is.
    pub float: Option<FloatTy>,
    /// What it held on entry, for an `inout` parameter: `old(xs.count)`.
    pub old: bool,
    /// `/` or `%` and a positive constant, for what is divided by it. What
    /// it is made from is named too.
    pub part: Option<(BinOp, i64)>,
    /// As a message writes it: `to`, `xs.count`, `old(n)`, `result` or
    /// `n / 2`.
    pub name: String,
}

/// What a predicate is called with in a clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Given {
    /// A parameter, by its index.
    Param(usize),
    Result,
    Number(i128),
}

/// A predicate a clause calls (32.7), `isOrdered(xs)`.
#[derive(Debug, Clone)]
pub(crate) struct Called {
    /// Its name as written, `isOrdered` or `lists.isOrdered`, and where.
    pub name: String,
    pub file: usize,
    pub range: TextRange,
    pub args: Vec<Given>,
    /// The function, once every declaration is known.
    pub func: Option<FuncId>,
}

/// A clause as written, over the places of its `Clause`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Said {
    All(Vec<Said>),
    Any(Vec<Said>),
    Not(Box<Said>),
    Compare(BinOp, Linear, Linear),
    /// One of the calls of its `Clause`.
    Call(usize),
    /// A float and a constant.
    Bound(BinOp, usize, f64),
}

#[derive(Debug, Clone)]
pub(crate) struct Clause {
    pub ensures: bool,
    /// The condition as written, and where.
    pub text: String,
    pub range: TextRange,
    pub named: Vec<Named>,
    /// Where there is one, the clause is opaque.
    pub calls: Vec<Called>,
    pub said: Said,
    /// Its places are those of `named`; then, in the same order, the rank
    /// from below of each that is a float (32.9).
    pub form: Form,
}

/// The types of the prelude whose count a condition can name.
pub(crate) const COUNTED: [&str; 3] = ["List", "Map", "Set"];

/// Why a clause is refused, and where: the message, then its help.
type Refused = (TextRange, String, String);

struct Reader<'a> {
    hir: &'a Hir,
    counted: &'a [Option<AdtId>],
    params: &'a [Param],
    /// The type of the result, in an `ensures`.
    result: Option<Ty>,
    ensures: bool,
    /// Inside `old(...)`.
    old: bool,
    /// An `inout` parameter is what it held on entry, with no `old`.
    entry: bool,
    named: Vec<Named>,
    calls: Vec<Called>,
}

impl<'a> Reader<'a> {
    fn new(hir: &'a Hir, counted: &'a [Option<AdtId>], params: &'a [Param], result: Option<Ty>, ensures: bool) -> Self {
        Reader { hir, counted, params, result, ensures, old: false, entry: false, named: Vec::new(), calls: Vec::new() }
    }
}

/// The clause `node` of a function with these parameters. `ret` is its
/// result type, when it is written, and `counted` the types of [`COUNTED`].
pub(crate) fn read(
    hir: &Hir,
    counted: &[Option<AdtId>],
    node: &SyntaxNode,
    params: &[Param],
    ret: Option<Ty>,
) -> Result<Clause, Refused> {
    let ensures = node.first_token().is_some_and(|t| t.kind() == ENSURES_KW);
    let Some(cond) = node.children().next() else {
        return Err((node.text_range(), "this clause has no condition".into(), HELP.into()));
    };
    let result = match (ensures, ret) {
        (true, None) => {
            return Err((
                node.text_range(),
                "a function with an `ensures` spells out its result type".into(),
                "write it after the parameters: `(...): Type`".into(),
            ));
        }
        (true, ret) => ret,
        (false, _) => None,
    };
    read_condition(hir, counted, &cond, params, result, ensures)
}

/// The condition `cond` over these parameters, as a clause.
pub(crate) fn read_condition(
    hir: &Hir,
    counted: &[Option<AdtId>],
    cond: &SyntaxNode,
    params: &[Param],
    result: Option<Ty>,
    ensures: bool,
) -> Result<Clause, Refused> {
    let mut r = Reader::new(hir, counted, params, result, ensures);
    let said = r.condition(cond)?;
    // A float counts for two.
    let floats = r.named.iter().filter(|n| n.float.is_some()).count();
    if r.named.len() + floats > MOST_PLACES {
        return Err((cond.text_range(), format!("a clause names at most {MOST_PLACES} places"), HELP.into()));
    }
    let form = form_of(&said, r.named.len())
        .ok_or_else(|| (cond.text_range(), "a number of this clause is too large".to_string(), HELP.to_string()))?;
    let text = one_line(&cond.text().to_string());
    Ok(Clause { ensures, text, range: cond.text_range(), named: r.named, calls: r.calls, said, form })
}

/// What `said`, which names this many places, says of them.
fn form_of(said: &Said, named: usize) -> Option<Form> {
    let all = |parts: &[Said]| parts.iter().map(|p| form_of(p, named)).collect::<Option<Vec<_>>>();
    Some(match said {
        Said::All(parts) => Form::All(all(parts)?),
        Said::Any(parts) => Form::Any(all(parts)?),
        Said::Not(a) => form_of(a, named)?.contrary(),
        Said::Compare(op, a, b) => compared(*op, a, b)?,
        Said::Bound(op, at, x) => match op {
            BinOp::Lt => at_most(*at, rank(*x) - 1),
            BinOp::Le => at_most(*at, rank(*x)),
            BinOp::Gt => at_least(named + at, rank(*x) + 1),
            _ => at_least(named + at, rank(*x)),
        },
        Said::Call(k) => said_true(CALLED + k),
    })
}

/// A sum, and the size its coefficients have before any cancels another.
struct Sum {
    sum: Linear,
    size: i128,
}

impl Said {
    fn has_bound(&self) -> bool {
        match self {
            Said::All(parts) | Said::Any(parts) => parts.iter().any(Said::has_bound),
            Said::Not(a) => a.has_bound(),
            Said::Compare(..) | Said::Call(_) => false,
            Said::Bound(..) => true,
        }
    }
}

impl Reader<'_> {
    fn condition(&mut self, node: &SyntaxNode) -> Result<Said, Refused> {
        let refuse = |what: String| Err((node.text_range(), what, HELP.to_string()));
        match node.kind() {
            PAREN_EXPR => match node.children().next() {
                Some(inner) => self.condition(&inner),
                None => refuse("this is not a condition".into()),
            },
            PREFIX_EXPR if node.first_token().is_some_and(|t| t.kind() == NOT_KW) => match node.children().next() {
                Some(inner) => {
                    let a = self.condition(&inner)?;
                    if a.has_bound() {
                        let what = "`not` over a comparison of floats is not a condition: NaN would meet it";
                        return Err((node.text_range(), what.into(), NOT_BOUNDS.into()));
                    }
                    Ok(Said::Not(Box::new(a)))
                }
                None => refuse("this is not a condition".into()),
            },
            FIELD_EXPR if matches!(member(node).as_str(), "isEmpty" | "isNotEmpty") => {
                let count = self.count(node)?;
                let op = if member(node) == "isEmpty" { BinOp::Eq } else { BinOp::Gt };
                Ok(Said::Compare(op, count, Linear::default()))
            }
            BIN_EXPR => {
                let ops: Vec<_> = node
                    .children_with_tokens()
                    .filter_map(|e| e.into_token())
                    .filter(|t| !t.kind().is_trivia())
                    .map(|t| t.kind())
                    .collect();
                let mut sides = node.children();
                let (Some(l), Some(r), Some(&op)) = (sides.next(), sides.next(), ops.last()) else {
                    return refuse("this is not a condition".into());
                };
                match op {
                    AND_KW => Ok(Said::All(vec![self.condition(&l)?, self.condition(&r)?])),
                    OR_KW => Ok(Said::Any(vec![self.condition(&l)?, self.condition(&r)?])),
                    _ if self.float(&l).is_some() || self.float(&r).is_some() => self.bound(node, &l, op, &r),
                    IN_KW if r.kind() == RANGE_EXPR && r.children().count() == 2 => {
                        let open = r.children_with_tokens().filter_map(|e| e.into_token()).any(|t| t.kind() == DOT2_LT);
                        let mut ends = r.children();
                        let (Some(lo), Some(hi)) = (ends.next(), ends.next()) else {
                            return refuse("this is not a condition".into());
                        };
                        let it = self.whole(&l)?;
                        let (lo, hi) = (self.whole(&lo)?, self.whole(&hi)?);
                        let last = if open { BinOp::Lt } else { BinOp::Le };
                        let within =
                            Said::All(vec![compare(node, BinOp::Le, lo, it.clone())?, compare(node, last, it, hi)?]);
                        Ok(if ops.contains(&NOT_KW) { Said::Not(Box::new(within)) } else { within })
                    }
                    LT | LTEQ | GT | GTEQ | EQ2 | NEQ => {
                        let op = match op {
                            LT => BinOp::Lt,
                            LTEQ => BinOp::Le,
                            GT => BinOp::Gt,
                            GTEQ => BinOp::Ge,
                            EQ2 => BinOp::Eq,
                            _ => BinOp::Ne,
                        };
                        compare(node, op, self.whole(&l)?, self.whole(&r)?)
                    }
                    _ => refuse(format!("`{}` is not a condition", one_line(&node.text().to_string()))),
                }
            }
            CALL_EXPR => self.call(node),
            _ => refuse(format!("`{}` is not a condition a clause can state", one_line(&node.text().to_string()))),
        }
    }

    /// `isOrdered(xs)`: a function called on the function's parameters, on
    /// `result` and on integers.
    fn call(&mut self, node: &SyntaxNode) -> Result<Said, Refused> {
        let refuse = |at: &SyntaxNode, what: String| Err((at.text_range(), what, CALL_HELP.to_string()));
        let call = CallExpr::cast(node.clone());
        let Some((callee, args)) = call.as_ref().and_then(|c| Some((c.callee()?, c.arg_list()?))) else {
            return refuse(
                node,
                format!("`{}` is not a condition a clause can state", one_line(&node.text().to_string())),
            );
        };
        let name = callee.text().to_string();
        let words: Vec<&str> = name.split('.').collect();
        let plain = words.len() <= 2 && words.iter().all(|w| w.chars().all(|c| c.is_alphanumeric() || c == '_'));
        if !plain || call.is_some_and(|c| c.trailing_lambda().is_some()) {
            return refuse(
                node,
                format!("`{}` is not a call of a function by its name", one_line(&node.text().to_string())),
            );
        }
        if words.len() == 2 && (words[0] == "result" || self.params.iter().any(|p| p.name == words[0])) {
            return refuse(node, format!("`{name}` is a member of a value, and a clause calls a function"));
        }
        let mut given = Vec::new();
        for a in args.args() {
            let Some(e) = a.expr().filter(|_| a.name().is_none() && !a.is_spread()) else {
                return refuse(a.syntax(), "a clause gives a predicate its arguments by position".into());
            };
            if let Some(n) = number(&e) {
                given.push(Given::Number(n));
                continue;
            }
            let word = e.text().to_string();
            given.push(match self.params.iter().position(|p| p.name == word) {
                Some(i) if self.params[i].lazy => {
                    return refuse(&e, format!("`{word}` is `lazy`: a clause that names it would evaluate it"));
                }
                Some(i) if self.params[i].inout => {
                    let what =
                        format!("a clause does not call a predicate on an `inout` parameter yet, and `{word}` is one");
                    return refuse(&e, what);
                }
                Some(i) => Given::Param(i),
                None if word == "result" && self.result.is_some() => Given::Result,
                None if word == "result" => {
                    return refuse(&e, "`result` is what the function gives, which a `requires` cannot name".into());
                }
                None => {
                    let what = format!(
                        "a clause calls a predicate on the function's parameters, and `{}` is not one",
                        one_line(&word)
                    );
                    return refuse(&e, what);
                }
            });
        }
        self.calls.push(Called { name, file: 0, range: node.text_range(), args: given, func: None });
        Ok(Said::Call(self.calls.len() - 1))
    }

    /// The float the parameter or the result `node` is.
    fn float(&self, node: &SyntaxNode) -> Option<FloatTy> {
        let name = match node.kind() {
            PAREN_EXPR => return self.float(&node.children().next()?),
            PATH_EXPR => node.text().to_string(),
            CALL_EXPR => return self.float(&old_of(node)?),
            _ => return None,
        };
        let ty = match self.params.iter().find(|p| p.name == name) {
            Some(p) => p.ty,
            None => self.result.filter(|_| name == "result")?,
        };
        if let Ty::Float(t) = ty { Some(t) } else { None }
    }

    /// `l op r`, one of which is a float.
    fn bound(
        &mut self,
        node: &SyntaxNode,
        l: &SyntaxNode,
        op: dovy_syntax::SyntaxKind,
        r: &SyntaxNode,
    ) -> Result<Said, Refused> {
        let (it, op, n, ty) = match (self.float(l), self.float(r)) {
            (Some(t), _) => (l, op, r, t),
            (None, t) => (r, turned(op), l, t.unwrap_or(FloatTy::F64)),
        };
        let op = match op {
            LT => Some(BinOp::Lt),
            LTEQ => Some(BinOp::Le),
            GT => Some(BinOp::Gt),
            GTEQ => Some(BinOp::Ge),
            _ => None,
        };
        let (Some(op), Some(x)) = (op, float(n, ty)) else {
            let what = format!("`{}` is not a bound on a float", one_line(&node.text().to_string()));
            return Err((node.text_range(), what, NOT_BOUNDS.into()));
        };
        Ok(Said::Bound(op, self.bounded(it)?, x))
    }

    /// The float `node` names, in parentheses, in `old(...)` or alone.
    fn bounded(&mut self, node: &SyntaxNode) -> Result<usize, Refused> {
        match (node.kind(), node.children().next(), old_of(node)) {
            (PAREN_EXPR, Some(inner), _) => self.bounded(&inner),
            (CALL_EXPR, _, Some(inner)) => self.on_entry(node, &inner, Self::bounded),
            _ => self.at(node, node, None, true),
        }
    }

    /// A side of a comparison.
    fn whole(&mut self, node: &SyntaxNode) -> Result<Linear, Refused> {
        let s = self.sum(node)?;
        if s.size >= COEFF_END {
            let what = "a place of this sum is multiplied by a number that is too large";
            return Err((node.text_range(), what.into(), HELP.into()));
        }
        Ok(s.sum)
    }

    fn sum(&mut self, node: &SyntaxNode) -> Result<Sum, Refused> {
        let refuse = |what: String| Err((node.text_range(), what, HELP.to_string()));
        let text = || one_line(&node.text().to_string());
        let large = || (node.text_range(), "a number of this clause is too large".to_string(), HELP.to_string());
        if let Some(n) = number(node) {
            return Ok(Sum { sum: Linear::constant(n), size: 0 });
        }
        match node.kind() {
            PAREN_EXPR => match node.children().next() {
                Some(inner) => self.sum(&inner),
                None => refuse("this is not a sum".into()),
            },
            PREFIX_EXPR if node.first_token().is_some_and(|t| t.kind() == MINUS) => {
                let Some(inner) = node.children().next() else { return refuse("this is not a sum".into()) };
                let a = self.sum(&inner)?;
                Ok(Sum { sum: a.sum.times(-1).ok_or_else(large)?, size: a.size })
            }
            PATH_EXPR => self.place(node, node, None),
            FIELD_EXPR if matches!(member(node).as_str(), "count" | "byteCount") => {
                Ok(Sum { sum: self.count(node)?, size: 1 })
            }
            BIN_EXPR => {
                let op = node.children_with_tokens().filter_map(|e| e.into_token()).find(|t| !t.kind().is_trivia());
                let mut sides = node.children();
                let (Some(l), Some(r), Some(op)) = (sides.next(), sides.next(), op) else {
                    return refuse("this is not a sum".into());
                };
                if matches!(op.kind(), SLASH | PERCENT) {
                    let by = self.sum(&r)?.sum;
                    let of = self.sum(&l)?;
                    let op = if op.kind() == SLASH { BinOp::Div } else { BinOp::Rem };
                    return self.divided(node, of, by, op);
                }
                if !matches!(op.kind(), PLUS | MINUS | STAR) {
                    return refuse(format!("`{}` is not a sum a clause can state", text()));
                }
                let (a, b) = (self.sum(&l)?, self.sum(&r)?);
                let sum = match op.kind() {
                    PLUS => a.sum.plus(&b.sum),
                    MINUS => a.sum.minus(&b.sum),
                    _ => {
                        let (a, by) = if b.sum.terms.is_empty() { (a, b.sum.k) } else { (b, a.sum.k) };
                        if !a.sum.terms.is_empty() && self.names_both(&l, &r) {
                            return refuse(format!("`{}` multiplies two places", text()));
                        }
                        let size = a
                            .size
                            .checked_mul(by.checked_abs().filter(|n| *n <= i64::MAX as i128).ok_or_else(large)?)
                            .filter(|s| *s < COEFF_END)
                            .ok_or_else(large)?;
                        return Ok(Sum { sum: a.sum.times(by).ok_or_else(large)?, size });
                    }
                };
                Ok(Sum { sum: sum.ok_or_else(large)?, size: a.size + b.size })
            }
            CALL_EXPR if let Some(inner) = old_of(node) => self.on_entry(node, &inner, Self::sum),
            CALL_EXPR => refuse(format!("`{}` is a call, which a clause cannot make", text())),
            _ => refuse(format!("`{}` is not a sum a clause can state", text())),
        }
    }

    /// `of / by` or `of % by`, a place of its own.
    fn divided(&mut self, node: &SyntaxNode, of: Sum, by: Linear, op: BinOp) -> Result<Sum, Refused> {
        let refuse = |what: &str| Err((node.text_range(), what.to_string(), HELP.to_string()));
        if !by.terms.is_empty() || by.k <= 0 {
            return refuse("a clause divides by a positive constant only");
        }
        if of.sum.terms.is_empty() {
            let k = if op == BinOp::Div { of.sum.k / by.k } else { of.sum.k % by.k };
            return Ok(Sum { sum: Linear::constant(k), size: 0 });
        }
        let (&[(p, 1)], 0) = (of.sum.terms.as_slice(), of.sum.k) else {
            return refuse("a clause divides one name, and this is a sum");
        };
        let base = self.named[p].clone();
        if base.part.is_some() {
            return refuse("a clause divides a name once");
        }
        // The divisor is a number of the type it divides.
        let ty = if base.count { Some(Ty::INT) } else { base.param.map_or(self.result, |i| Some(self.params[i].ty)) };
        let most = if let Some(Ty::Int(t)) = ty { t.max() } else { i128::MAX };
        if by.k >= 1 << 31 || by.k > most {
            return refuse("a number of this clause is too large");
        }
        let sign = if op == BinOp::Div { "/" } else { "%" };
        let name = format!("{} {sign} {}", base.name, by.k);
        let named = Named { part: Some((op, by.k as i64)), name, ..base };
        Ok(Sum { sum: Linear::place(self.numbered(named)), size: 1 })
    }

    /// The place `named` is, a new one when no other names the same.
    fn numbered(&mut self, named: Named) -> usize {
        self.named.iter().position(|n| *n == named).unwrap_or_else(|| {
            self.named.push(named);
            self.named.len() - 1
        })
    }

    /// `old(inner)`: each place of `inner` is what it held on entry.
    fn on_entry<T>(
        &mut self,
        node: &SyntaxNode,
        inner: &SyntaxNode,
        read: impl Fn(&mut Self, &SyntaxNode) -> Result<T, Refused>,
    ) -> Result<T, Refused> {
        if !self.ensures {
            let what = "a `requires` is read on entry, where `old` says nothing more";
            return Err((node.text_range(), what.into(), format!("write `{}`", one_line(&inner.text().to_string()))));
        }
        if self.old {
            return Err((node.text_range(), "`old` inside `old` says nothing more".into(), "write it once".into()));
        }
        self.old = true;
        let sum = read(self, inner);
        self.old = false;
        sum
    }

    /// Whether neither side of a product is a constant.
    fn names_both(&self, l: &SyntaxNode, r: &SyntaxNode) -> bool {
        let names = |n: &SyntaxNode| n.descendants().any(|n| n.kind() == PATH_EXPR);
        names(l) && names(r)
    }

    /// The count of the list, or of the string, `node` reads a member of.
    fn count(&mut self, node: &SyntaxNode) -> Result<Linear, Refused> {
        match node.children().next() {
            Some(base) if base.kind() == PATH_EXPR => Ok(self.place(&base, node, Some(&member(node)))?.sum),
            _ => {
                let what = format!("`{}` is not a sum a clause can state", one_line(&node.text().to_string()));
                Err((node.text_range(), what, HELP.into()))
            }
        }
    }

    fn place(&mut self, node: &SyntaxNode, whole: &SyntaxNode, member: Option<&str>) -> Result<Sum, Refused> {
        Ok(Sum { sum: Linear::place(self.at(node, whole, member, false)?), size: 1 })
    }

    /// The parameter or the result `node` names, in `whole`, or the count
    /// its `member` is. A `bound` is one of a float.
    fn at(
        &mut self,
        node: &SyntaxNode,
        whole: &SyntaxNode,
        member: Option<&str>,
        bound: bool,
    ) -> Result<usize, Refused> {
        let name = node.text().to_string();
        let refuse = |what: String, help: &str| Err((whole.text_range(), what, help.to_string()));
        let (param, ty) = match self.params.iter().position(|p| p.name == name) {
            Some(i) => {
                let p = &self.params[i];
                if p.lazy {
                    let what = format!("`{name}` is `lazy`: a clause that names it would evaluate it");
                    return refuse(what, "name a parameter that is not `lazy`");
                }
                if self.old && !p.inout {
                    let what = format!("`{name}` never changes, so `old` says nothing of it");
                    return refuse(what, "`old` is for an `inout` parameter: write the name alone");
                }
                (Some(i), p.ty)
            }
            None if name == "result" && self.old => {
                return refuse("`result` has no value on entry".into(), "write it outside `old(...)`");
            }
            None if name == "result" => match self.result {
                Some(t) => (None, t),
                None => {
                    let what = "`result` is what the function gives, which a `requires` cannot name";
                    return refuse(what.into(), "state it in an `ensures`");
                }
            },
            None => {
                let what = format!("a clause names the function's parameters, and `{name}` is not one");
                return refuse(what, HELP);
            }
        };
        let kind = self.hir.adt_of(ty).and_then(|(a, _)| self.counted.iter().position(|c| *c == Some(a)));
        // The member that is the count of a value of this type.
        let counted = match ty {
            Ty::Str => Some("byteCount"),
            _ => kind.map(|_| "count"),
        };
        // `isEmpty` compares the count.
        let member = member.map(|m| match m {
            "count" | "byteCount" => m,
            _ => counted.unwrap_or("count"),
        });
        match (ty, member) {
            (Ty::Error | Ty::Int(_), None) | (Ty::Error, _) => {}
            (Ty::Float(_), None) if bound => {}
            (Ty::Float(_), None) => return refuse(format!("`{name}` is a float"), NOT_BOUNDS),
            (_, Some(m)) if Some(m) == counted => {}
            (_, Some("count")) => return refuse(format!("`{name}` is not a list, a map or a set"), HELP),
            (_, Some(_)) => return refuse(format!("`{name}` is not a string"), HELP),
            (_, None) if let Some(m) = counted => {
                let what = kind.map_or("string".into(), |k| COUNTED[k].to_lowercase());
                return refuse(format!("`{name}` is a {what}"), &format!("compare its count: `{name}.{m}`"));
            }
            (_, None) => return refuse(format!("`{name}` is not an integer"), HELP),
        }
        let name = member.map_or(name.clone(), |m| format!("{name}.{m}"));
        let old = self.old || self.entry && param.is_some_and(|i| self.params[i].inout);
        let named = Named {
            param,
            count: member.is_some(),
            float: if let Ty::Float(t) = ty { Some(t) } else { None },
            old,
            part: None,
            name: if old { format!("old({name})") } else { name },
        };
        Ok(self.numbered(named))
    }
}

/// What `old(...)` holds, when the call `node` is one.
fn old_of(node: &SyntaxNode) -> Option<SyntaxNode> {
    let mut parts = node.children();
    let callee = parts.next().filter(|c| c.kind() == PATH_EXPR && c.text() == "old");
    let (_, args) = (callee?, parts.next().filter(|a| a.kind() == ARG_LIST)?);
    let mut args = args.children();
    let arg = args.next().filter(|a| a.kind() == ARG && a.children().count() == 1)?;
    if parts.next().is_some() || args.next().is_some() { None } else { arg.children().next() }
}

/// `a op b`, where a check adds up `a - b`, whose constant is an `Int`.
fn compare(node: &SyntaxNode, op: BinOp, a: Linear, b: Linear) -> Result<Said, Refused> {
    let fits = a.minus(&b).is_some_and(|d| d.k.unsigned_abs() <= i64::MAX as u128);
    if !fits {
        return Err((node.text_range(), "a number of this clause is too large".into(), HELP.into()));
    }
    Ok(Said::Compare(op, a, b))
}

/// The member a `FIELD_EXPR` reads.
fn member(node: &SyntaxNode) -> String {
    node.children().nth(1).filter(|n| n.kind() == NAME_REF).map(|n| n.text().to_string()).unwrap_or_default()
}

/// Gives each function that implements a member of a trait, or replaces a
/// method of a superclass, the contract stated there (32.6): the same
/// `requires`, and its `ensures` before those the function adds.
pub(crate) fn inherit(cx: &mut Cx) {
    if cx.hir.contracts.is_empty() {
        return;
    }
    let mut stated: BTreeMap<FuncId, Vec<FuncId>> = BTreeMap::new();
    let mut says = |f: FuncId, of: FuncId| {
        let all = stated.entry(f).or_default();
        if f != of && !all.contains(&of) {
            all.push(of);
        }
    };
    for (&f, &g) in &cx.hir.overrides {
        says(f, g);
    }
    let impls = cx.hir.adts.iter().flat_map(|a| &a.impls).chain(cx.hir.builtin_impls.iter().map(|b| &b.1));
    for i in impls {
        for (&f, m) in i.funcs.iter().zip(&cx.hir.traits[i.trait_ref.trait_.0 as usize].members) {
            says(f, m.func);
        }
    }
    for (_, tr, f, _) in &cx.primitive_impls {
        if let Some(m) = cx.hir.traits[tr.trait_.0 as usize].members.first() {
            says(*f, m.func);
        }
    }
    let mut done = HashSet::new();
    for f in stated.keys() {
        take(cx, &stated, &mut done, *f);
    }
}

/// The contract of `f` with what `stated` says it takes, once.
fn take(cx: &mut Cx, stated: &BTreeMap<FuncId, Vec<FuncId>>, done: &mut HashSet<FuncId>, f: FuncId) {
    if !done.insert(f) {
        return;
    }
    let Some(of) = stated.get(&f).filter(|of| !of.is_empty()) else { return };
    for g in of {
        take(cx, stated, done, *g);
    }
    let clauses = |cx: &Cx, f: FuncId, ensures: bool| -> Vec<Clause> {
        cx.hir.contracts.get(&f).into_iter().flatten().filter(|c| c.ensures == ensures).cloned().collect()
    };
    let name = |cx: &Cx, f: FuncId| cx.hir.funcs[f.0 as usize].name.clone();
    let span = cx.hir.funcs[f.0 as usize].span;
    let needs = clauses(cx, of[0], false);
    if let Some(own) = clauses(cx, f, false).first() {
        let (me, up) = (name(cx, f), name(cx, of[0]));
        let help = if needs.is_empty() {
            format!("write it on `{up}`, so that every caller meets it")
        } else {
            format!("remove it: the `requires` of `{up}` holds here")
        };
        let what = format!("`{me}` takes the `requires` of `{up}`, and cannot write one");
        cx.error(span.file, own.range, what, Some(help));
    }
    let same = |a: &Clause, b: &Clause| {
        let places = |c: &Clause| c.named.iter().map(|n| (n.param, n.count, n.old, n.part)).collect::<Vec<_>>();
        let calls = |c: &Clause| c.calls.iter().map(|c| (c.func, c.args.clone())).collect::<Vec<_>>();
        a.said == b.said && places(a) == places(b) && calls(a) == calls(b)
    };
    for g in &of[1..] {
        let others = clauses(cx, *g, false);
        if others.len() != needs.len() || !needs.iter().zip(&others).all(|(a, b)| same(a, b)) {
            let what = format!(
                "`{}` stands for both `{}` and `{}`, which do not have the same `requires`",
                name(cx, f),
                name(cx, of[0]),
                name(cx, *g)
            );
            cx.error(span.file, span.range, what, Some("write the same clauses on both".into()));
        }
    }
    let mut all = needs;
    for c in of.iter().flat_map(|g| clauses(cx, *g, true)).chain(clauses(cx, f, true)) {
        if !all.iter().any(|a| a.ensures && same(a, &c)) {
            all.push(c);
        }
    }
    if all.is_empty() {
        cx.hir.contracts.remove(&f);
        return;
    }
    // Code the compiler writes without a source has no place for a check.
    if !matches!(cx.sources[f.0 as usize], Source::Fun { .. } | Source::Generated { .. }) {
        let what = format!("the contract of `{}` is not checked yet in what stands for it here", name(cx, of[0]));
        cx.error(span.file, span.range, what, Some("write the member as a function (32.16)".into()));
    }
    cx.hir.contracts.insert(f, all);
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The contract of a function (chapter 32.6): `requires from <= to` and
//! `ensures result.count == to - from`, as written after its signature. A
//! clause is read here into comparisons of sums, whose places are the
//! parameters it names, or their counts, and `result`. `check/contract.rs`
//! says it of the arguments of a call and of what a `return` gives.

pub mod compat;

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use crate::check::known::{Linear, compared};
use crate::check::prove::{Form, MOST_PLACES};
use crate::conds::{number, one_line};
use crate::{AdtId, BinOp, Hir, Param, Ty};

/// The coefficients of a comparison add up to less than this, so that a
/// check adds two halves of 32 bits in an `Int` each.
const COEFF_END: i128 = 1 << 30;

const HELP: &str = "for now a clause compares sums of the function's integers and of the counts of its lists, \
                    joined by `and`, `or` and `not` (32.16)";

/// What a clause names: a parameter, by its index, or the result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Named {
    pub param: Option<usize>,
    /// Its count, for a list.
    pub count: bool,
}

/// A clause as written, over the places of its `Clause`.
#[derive(Debug, Clone)]
pub(crate) enum Said {
    All(Vec<Said>),
    Any(Vec<Said>),
    Not(Box<Said>),
    Compare(BinOp, Linear, Linear),
}

#[derive(Debug, Clone)]
pub(crate) struct Clause {
    pub ensures: bool,
    /// The condition as written, and where.
    pub text: String,
    pub range: TextRange,
    pub named: Vec<Named>,
    pub said: Said,
    pub form: Form,
}

/// Why a clause is refused, and where: the message, then its help.
type Refused = (TextRange, String, String);

struct Reader<'a> {
    hir: &'a Hir,
    list: Option<AdtId>,
    params: &'a [Param],
    /// The type of the result, in an `ensures`.
    result: Option<Ty>,
    named: Vec<Named>,
}

/// The clause `node` of a function with these parameters. `ret` is its
/// result type, when it is written, and `list` the type of lists.
pub(crate) fn read(
    hir: &Hir,
    list: Option<AdtId>,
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
    let mut r = Reader { hir, list, params, result, named: Vec::new() };
    let said = r.condition(&cond)?;
    if r.named.len() > MOST_PLACES {
        return Err((cond.text_range(), format!("a clause names at most {MOST_PLACES} places"), HELP.into()));
    }
    let form = form_of(&said)
        .ok_or_else(|| (cond.text_range(), "a number of this clause is too large".to_string(), HELP.to_string()))?;
    let text = one_line(&cond.text().to_string());
    Ok(Clause { ensures, text, range: cond.text_range(), named: r.named, said, form })
}

fn form_of(said: &Said) -> Option<Form> {
    let all = |parts: &[Said]| parts.iter().map(form_of).collect::<Option<Vec<_>>>();
    Some(match said {
        Said::All(parts) => Form::All(all(parts)?),
        Said::Any(parts) => Form::Any(all(parts)?),
        Said::Not(a) => form_of(a)?.contrary(),
        Said::Compare(op, a, b) => compared(*op, a, b)?,
    })
}

/// A sum, and the size its coefficients have before any cancels another.
struct Sum {
    sum: Linear,
    size: i128,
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
                Some(inner) => Ok(Said::Not(Box::new(self.condition(&inner)?))),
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
            _ => refuse(format!("`{}` is not a condition a clause can state", one_line(&node.text().to_string()))),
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
            PATH_EXPR => self.place(node, node, false),
            FIELD_EXPR if member(node) == "count" => Ok(Sum { sum: self.count(node)?, size: 1 }),
            BIN_EXPR => {
                let op = node.children_with_tokens().filter_map(|e| e.into_token()).find(|t| !t.kind().is_trivia());
                let mut sides = node.children();
                let (Some(l), Some(r), Some(op)) = (sides.next(), sides.next(), op) else {
                    return refuse("this is not a sum".into());
                };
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
            CALL_EXPR => refuse(format!("`{}` is a call, which a clause cannot make", text())),
            _ => refuse(format!("`{}` is not a sum a clause can state", text())),
        }
    }

    /// Whether neither side of a product is a constant.
    fn names_both(&self, l: &SyntaxNode, r: &SyntaxNode) -> bool {
        let names = |n: &SyntaxNode| n.descendants().any(|n| n.kind() == PATH_EXPR);
        names(l) && names(r)
    }

    /// The count of the list `node` reads a member of.
    fn count(&mut self, node: &SyntaxNode) -> Result<Linear, Refused> {
        match node.children().next() {
            Some(base) if base.kind() == PATH_EXPR => Ok(self.place(&base, node, true)?.sum),
            _ => {
                let what = format!("`{}` is not a sum a clause can state", one_line(&node.text().to_string()));
                Err((node.text_range(), what, HELP.into()))
            }
        }
    }

    /// The parameter or the result `node` names, in `whole`.
    fn place(&mut self, node: &SyntaxNode, whole: &SyntaxNode, count: bool) -> Result<Sum, Refused> {
        let name = node.text().to_string();
        let refuse = |what: String, help: &str| Err((whole.text_range(), what, help.to_string()));
        let (param, ty) = match self.params.iter().position(|p| p.name == name) {
            Some(i) => {
                let p = &self.params[i];
                if p.lazy {
                    let what = format!("`{name}` is `lazy`: a clause that names it would evaluate it");
                    return refuse(what, "name a parameter that is not `lazy`");
                }
                if p.inout {
                    let what = format!("a clause does not name an `inout` parameter yet, and `{name}` is one");
                    return refuse(what, HELP);
                }
                (Some(i), p.ty)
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
        let list = self.hir.adt_of(ty).is_some_and(|(a, _)| Some(a) == self.list);
        match ty {
            Ty::Error => {}
            Ty::Int(_) if !count => {}
            _ if count && list => {}
            _ if count => return refuse(format!("`{name}` is not a list"), HELP),
            _ if list => return refuse(format!("`{name}` is a list"), "compare its count: `xs.count`"),
            _ => return refuse(format!("`{name}` is not an integer"), HELP),
        }
        let named = Named { param, count };
        let at = self.named.iter().position(|n| *n == named).unwrap_or_else(|| {
            self.named.push(named);
            self.named.len() - 1
        });
        Ok(Sum { sum: Linear::place(at), size: 1 })
    }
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

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The contract of a function (chapter 32.6): `requires from <= to` and
//! `ensures result.count == to - from`, as written after its signature. A
//! clause is read here into comparisons of sums, whose places are the
//! parameters it names, or their counts, and `result`, and into bounds of
//! its floats, which `conds.rs` makes integers of. `check/contract.rs`
//! says it of the arguments of a call and of what a `return` gives.

pub mod compat;
pub(crate) mod fields;
pub(crate) mod kinds;
pub(crate) mod state;
pub(crate) mod sums;

use std::collections::{BTreeMap, HashSet};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::ast::{AstNode, CallExpr};
use dovy_syntax::{SyntaxNode, TextRange};

use crate::check::known::{Linear, compared};
use crate::check::opaque::{CALLED, said_true};
use crate::check::prove::{Form, MOST_PLACES};
use crate::collect::{Cx, Source};
use crate::conds::{at_least, at_most, float, number, one_line, rank, turned};
use crate::contracts::kinds::{Kind, KindOf, Of, Part, enum_of, no_kind, own_eq};
use crate::contracts::sums::{Divided, placed};
use crate::{AdtId, BinOp, FloatTy, FuncId, Hir, Param, Ty};

/// The coefficients of a comparison add up to less than this, so that a
/// check adds two halves of 32 bits in an `Int` each.
const COEFF_END: i128 = 1 << 30;

const HELP: &str = "for now a clause compares sums of the function's integers, of the counts of its collections and of the \
                    `byteCount` of its strings, or a float with a constant, or asks whether a `Bool` is true, whether a \
                    name is null, and which variant or type it is, joined by `and`, `or` and `not` (32.16)";

/// What a comparison of a float that is not a bound is told (32.1).
pub(crate) const NOT_BOUNDS: &str = "a clause compares a float with constants by `<`, `<=`, `>` and `>=`, joined by `and` and \
                          `or`: each is false for NaN, so NaN never meets it (32.1)";

const CALL_HELP: &str = "a predicate is a function that returns a `Bool`, called on parameters, `result` and integers: \
                         `isOrdered(xs)` (32.7)";

/// What of a value a clause asks for, or the facts of a body keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asks {
    /// The number it is.
    Itself,
    /// Its count, for a list, or its `byteCount`, for a string.
    Count,
    /// Whether it is `true`, and whether it is null: 1 or 0.
    Flag,
    Null,
    /// The number of its variant, for an enum.
    Variant,
    /// Whether it is of this type: 1 or 0.
    Is(Ty),
}

impl Asks {
    /// Whether the answer is yes or no.
    pub fn yes_or_no(self) -> bool {
        matches!(self, Asks::Flag | Asks::Null | Asks::Is(_))
    }

    /// Whether it is asked of a value that is not a number, nor has a count.
    pub fn of_kind(self) -> bool {
        self.yes_or_no() || self == Asks::Variant
    }
}

/// What a clause names: a parameter, by its index, or the result, or a
/// field of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Named {
    /// The object of a method comes after its parameters.
    pub param: Option<usize>,
    /// The fields that lead to it, by their numbers.
    pub path: Vec<usize>,
    pub asks: Asks,
    /// What it held on entry, for an `inout` parameter: `old(xs.count)`.
    pub old: bool,
    /// `/` or `%` and a positive constant, for what is divided by it. What
    /// it is made from is named too.
    pub part: Option<(BinOp, i64)>,
    /// The type of the number it is, or `Bool` for a yes or a no, or the
    /// enum it is a variant of.
    pub ty: Ty,
    /// As a message writes it: `to`, `xs.count`, `s.lo`, `old(n)`, `result`
    /// or `n / 2`.
    pub name: String,
}

impl Named {
    /// Whether both are the same part of the same parameter.
    pub fn same(&self, o: &Named) -> bool {
        (self.param, &self.path, self.asks) == (o.param, &o.path, o.asks)
    }

    /// The type of the float it is.
    pub fn float(&self) -> Option<FloatTy> {
        if let Ty::Float(t) = self.ty { Some(t) } else { None }
    }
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
    /// The file it is written in, when that is not the function's: a type
    /// is asked for, `xs is Sorted`, whose condition calls it.
    pub file: Option<usize>,
    /// That type.
    pub of: Option<String>,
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
    /// A `Bool`, or whether a name is null, or of a type.
    Yes(usize),
    /// Whether it is this variant of this enum.
    Variant(usize, AdtId, usize),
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
    /// The sums it divides, whose places come after those of `named`.
    pub sums: Vec<Divided>,
    /// Where there is one, the clause is opaque.
    pub calls: Vec<Called>,
    pub said: Said,
    /// Its places are those of `named`; then, in the same order, the rank
    /// from below of each that is a float (32.9); then those of `sums`.
    pub form: Form,
}

const OLD_HELP: &str = "`old` is for an `inout` parameter and what a `mut fun` changes: write the name alone";

/// How [`FieldOf`] begins to say that there is no field of that name.
const NO_SUCH: &str = "does not exist";

/// The types of the prelude whose count a condition can name.
pub(crate) const COUNTED: [&str; 3] = ["List", "Map", "Set"];

/// Why a clause is refused, and where: the message, then its help.
type Refused = (TextRange, String, String);

/// The number and the type of a field, given the type it is read from and
/// its name, or why a clause cannot read it, with a help.
type FieldOf<'a> = &'a dyn Fn(Option<&Part>, Ty, &str) -> Result<(usize, Ty), (String, String)>;

/// The types a condition is over, given by name, have no field to read.
fn no_field(_: Option<&Part>, _: Ty, _: &str) -> Result<(usize, Ty), (String, String)> {
    Err(Default::default())
}

/// The same, and no kind to ask for.
pub(crate) fn nothing_inside() -> (FieldOf<'static>, KindOf<'static>) {
    (&no_field, &no_kind)
}

/// A name of a clause, or a field reached from one.
#[derive(Clone)]
struct Reached {
    param: Option<usize>,
    path: Vec<usize>,
    ty: Ty,
    name: String,
}

struct Reader<'a> {
    hir: &'a Hir,
    field: FieldOf<'a>,
    kind: KindOf<'a>,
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
    sums: Vec<Divided>,
    calls: Vec<Called>,
    /// While the condition of a type is read, what it is asked of.
    it: Option<Of>,
}

impl<'a> Reader<'a> {
    fn new(
        hir: &'a Hir,
        field: FieldOf<'a>,
        counted: &'a [Option<AdtId>],
        params: &'a [Param],
        result: Option<Ty>,
        ensures: bool,
    ) -> Self {
        let (named, sums, calls) = (Vec::new(), Vec::new(), Vec::new());
        let (kind, old, entry): (KindOf, _, _) = (&no_kind, false, false);
        Reader { hir, field, kind, counted, params, result, ensures, old, entry, named, sums, calls, it: None }
    }
}

/// The clause `node` of a function with these parameters. `ret` is its
/// result type, when it is written, and `counted` the types of [`COUNTED`].
fn read(
    hir: &Hir,
    (field, kind): (FieldOf, KindOf),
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
    let r = Reader { kind, ..Reader::new(hir, field, counted, params, result, ensures) };
    condition_of(r, &cond)
}

/// The condition `cond` over these parameters, as a clause.
pub(crate) fn read_condition(
    hir: &Hir,
    (field, kind): (FieldOf, KindOf),
    counted: &[Option<AdtId>],
    cond: &SyntaxNode,
    params: &[Param],
    result: Option<Ty>,
    ensures: bool,
) -> Result<Clause, Refused> {
    condition_of(Reader { kind, ..Reader::new(hir, field, counted, params, result, ensures) }, cond)
}

fn condition_of(mut r: Reader, cond: &SyntaxNode) -> Result<Clause, Refused> {
    let ensures = r.ensures;
    let mut said = r.condition(cond)?;
    // A float counts for two.
    let floats = r.named.iter().filter(|n| n.float().is_some()).count();
    if r.named.len() + floats + r.sums.len() > MOST_PLACES {
        return Err((cond.text_range(), format!("a clause names at most {MOST_PLACES} places"), HELP.into()));
    }
    let named = r.named.len();
    said.each_sum(&mut |sum| placed(sum, named));
    r.sums.iter_mut().for_each(|s| placed(&mut s.sum, named));
    let form = form_of(&said, named)
        .ok_or_else(|| (cond.text_range(), "a number of this clause is too large".to_string(), HELP.to_string()))?;
    let text = one_line(&cond.text().to_string());
    Ok(Clause { ensures, text, range: cond.text_range(), named: r.named, sums: r.sums, calls: r.calls, said, form })
}

/// What `said`, which names this many places, says of them.
fn form_of(said: &Said, named: usize) -> Option<Form> {
    let all = |parts: &[Said]| parts.iter().map(|p| form_of(p, named)).collect::<Option<Vec<_>>>();
    Some(match said {
        Said::All(parts) => Form::All(all(parts)?),
        Said::Any(parts) => Form::Any(all(parts)?),
        Said::Not(a) => form_of(a, named)?.contrary(),
        Said::Compare(op, a, b) => compared(*op, a, b)?,
        Said::Yes(at) => at_least(*at, 1),
        Said::Variant(at, _, n) => Linear::place(*at).equals(&Linear::constant(*n as i128))?,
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
    fn each_sum(&mut self, f: &mut dyn FnMut(&mut Linear)) {
        match self {
            Said::All(parts) | Said::Any(parts) => parts.iter_mut().for_each(|p| p.each_sum(f)),
            Said::Not(a) => a.each_sum(f),
            Said::Compare(_, a, b) => {
                f(a);
                f(b);
            }
            _ => {}
        }
    }

    fn has_bound(&self) -> bool {
        match self {
            Said::All(parts) | Said::Any(parts) => parts.iter().any(Said::has_bound),
            Said::Not(a) => a.has_bound(),
            Said::Compare(..) | Said::Yes(_) | Said::Variant(..) | Said::Call(_) => false,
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
                    contrary(node, a)
                }
                None => refuse("this is not a condition".into()),
            },
            FIELD_EXPR
                if matches!(member(node).as_str(), "isEmpty" | "isNotEmpty")
                    && self.type_of(node) != Some(Ty::Bool) =>
            {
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
                    EQ2 | NEQ if is_null(&l) != is_null(&r) => {
                        let null = Said::Yes(self.yes_or_no(if is_null(&l) { &r } else { &l }, Asks::Null)?);
                        Ok(if op == EQ2 { null } else { Said::Not(Box::new(null)) })
                    }
                    EQ2 | NEQ if let Some((it, other)) = self.enum_side(&l, &r) => {
                        let said = self.kind_asked(it, other, true)?;
                        Ok(if op == EQ2 { said } else { Said::Not(Box::new(said)) })
                    }
                    EQ2 | NEQ if is_yes(&l) || is_yes(&r) || self.is_bool(&l) || self.is_bool(&r) => {
                        let same = self.same_answer(&l, &r)?;
                        if op == EQ2 { Ok(same) } else { contrary(node, same) }
                    }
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
            IS_EXPR => {
                let mut parts = node.children();
                let (Some(it), Some(pattern)) = (parts.next(), parts.next()) else {
                    return refuse("this is not a condition".into());
                };
                let said = self.kind_asked(&it, &pattern, false)?;
                let not = node.children_with_tokens().filter_map(|e| e.into_token()).any(|t| t.kind() == NOT_KW);
                if not { contrary(node, said) } else { Ok(said) }
            }
            _ if self.type_of(node) == Some(Ty::Bool) => Ok(Said::Yes(self.yes_or_no(node, Asks::Flag)?)),
            CALL_EXPR => self.call(node),
            _ => {
                if is_path(node) {
                    self.reached(node, node)?;
                }
                refuse(format!("`{}` is not a condition a clause can state", one_line(&node.text().to_string())))
            }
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
        if words.len() == 2
            && self.it.is_none()
            && (words[0] == "result" || self.params.iter().any(|p| p.name == words[0]))
        {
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
            if let Some(of) = &self.it {
                given.push(self.given_it(of, &e)?);
                continue;
            }
            given.push(match self.params.iter().position(|p| p.name == word) {
                Some(i) if self.params[i].lazy => {
                    return refuse(&e, format!("`{word}` is `lazy`: a clause that names it would evaluate it"));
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
        let (file, of) = self.asked_by();
        self.calls.push(Called { name, file, of, range: node.text_range(), args: given, func: None });
        Ok(Said::Call(self.calls.len() - 1))
    }

    /// The side of a comparison that is a value of an enum, and the other.
    fn enum_side<'n>(&self, l: &'n SyntaxNode, r: &'n SyntaxNode) -> Option<(&'n SyntaxNode, &'n SyntaxNode)> {
        let is = |n: &SyntaxNode| {
            let ty = self.type_of(n)?;
            enum_of(self.hir, self.hir.inner(ty).unwrap_or(ty))
        };
        if is(l).is_some() { Some((l, r)) } else { is(r).map(|_| (r, l)) }
    }

    fn is_bool(&self, node: &SyntaxNode) -> bool {
        self.type_of(node) == Some(Ty::Bool)
    }

    /// Whether `l` and `r` are both true, or both false.
    fn same_answer(&mut self, l: &SyntaxNode, r: &SyntaxNode) -> Result<Said, Refused> {
        for (yes, other) in [(l, r), (r, l)] {
            if is_yes(yes) {
                let said = self.condition(other)?;
                return if yes.text() == "true" { Ok(said) } else { contrary(other, said) };
            }
        }
        let (a, b) = (self.condition(l)?, self.condition(r)?);
        // Each is asked twice, and a predicate runs once.
        if !self.calls.is_empty() {
            let what = "a clause does not compare what a predicate says, yet";
            return Err((l.text_range(), what.into(), HELP.into()));
        }
        let neither = Said::All(vec![contrary(l, a.clone())?, contrary(r, b.clone())?]);
        Ok(Said::Any(vec![Said::All(vec![a, b]), neither]))
    }

    /// Whether `it` is the variant or of the type that `what` names, after
    /// `is` or, with `equals`, after `==`.
    fn kind_asked(&mut self, it: &SyntaxNode, what: &SyntaxNode, equals: bool) -> Result<Said, Refused> {
        let refuse = |at: &SyntaxNode, (what, help): (String, String)| {
            Err((at.text_range(), what, if help.is_empty() { HELP.to_string() } else { help }))
        };
        let ty = match self.type_of(it) {
            Some(Ty::Error) => return Ok(Said::Yes(self.yes_or_no(it, Asks::Flag)?)),
            Some(ty) => ty,
            None => {
                self.yes_or_no(it, Asks::Flag)?;
                Ty::Error
            }
        };
        if self.hir.inner(ty).is_some_and(|t| enum_of(self.hir, t).is_some()) {
            let name = one_line(&it.text().to_string());
            let help = "a clause asks for the variant of a value that is never null";
            return refuse(it, (format!("`{name}` may be null"), help.into()));
        }
        if equals && self.type_of(what).is_some() {
            let said = "a clause compares a value of an enum with one of its variants, not with another value";
            return refuse(it, (said.into(), String::new()));
        }
        match (self.kind)(self.part(), ty, what) {
            Err(why) => refuse(what, why),
            Ok(Kind::Type(Ty::Error)) => Ok(Said::Yes(self.yes_or_no(it, Asks::Flag)?)),
            Ok(Kind::Type(t)) => Ok(Said::Yes(self.yes_or_no(it, Asks::Is(t))?)),
            Ok(Kind::Meets(of)) => self.meets(it, what, &of),
            Ok(Kind::Variant(adt, n)) => {
                let def = self.hir.adt(adt);
                let v = &def.variants[n];
                if equals && (!v.fields.is_empty() || own_eq(self.hir, adt)) {
                    let help = format!("write `{} is {}`", one_line(&it.text().to_string()), v.name);
                    return refuse(what, ("a clause does not call the `==` of an enum".into(), help));
                }
                Ok(Said::Variant(self.yes_or_no(it, Asks::Variant)?, adt, n))
            }
        }
    }

    /// The type of the parameter, the result or the field `node` is.
    fn type_of(&self, node: &SyntaxNode) -> Option<Ty> {
        match node.kind() {
            PAREN_EXPR => self.type_of(&node.children().next()?),
            CALL_EXPR => self.type_of(&old_of(node)?),
            _ if is_path(node) => Some(self.reached(node, node).ok()?.ty),
            _ => None,
        }
    }

    /// The float `node` is.
    fn float(&self, node: &SyntaxNode) -> Option<FloatTy> {
        if let Some(Ty::Float(t)) = self.type_of(node) { Some(t) } else { None }
    }

    /// Whether what `node` names is true, or null.
    fn yes_or_no(&mut self, node: &SyntaxNode, asks: Asks) -> Result<usize, Refused> {
        match (node.kind(), node.children().next(), old_of(node)) {
            (PAREN_EXPR, Some(inner), _) => self.yes_or_no(&inner, asks),
            (CALL_EXPR, _, Some(inner)) => self.on_entry(node, &inner, |r, n| r.yes_or_no(n, asks)),
            _ if is_path(node) => {
                let at = self.reached(node, node)?;
                if asks == Asks::Null && !matches!(at.ty, Ty::Nullable(_) | Ty::Error) {
                    let what = format!("`{}` is never null", at.name);
                    return Err((node.text_range(), what, "leave the test out".into()));
                }
                Ok(self.numbered_at(at, asks))
            }
            _ => {
                let null = if asks == Asks::Null { " for null" } else { "" };
                let what = format!("`{}` is not a name a clause can test{null}", one_line(&node.text().to_string()));
                Err((node.text_range(), what, HELP.into()))
            }
        }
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
            _ => {
                let at = self.reached(node, node)?;
                Ok(self.numbered_at(at, Asks::Itself))
            }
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
            _ if is_path(node) => self.place(node),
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
        let one = match (of.sum.terms.as_slice(), of.sum.k) {
            (&[(p, 1)], 0) => self.named.get(p).filter(|n| n.part.is_none()).cloned(),
            _ => None,
        };
        let Some(base) = one else {
            return match i64::try_from(by.k) {
                Ok(by) if by < 1 << 31 => self.divided_sum(node, of.sum, by, op),
                _ => refuse("a number of this clause is too large"),
            };
        };
        // The divisor is a number of the type it divides.
        let most = if let Ty::Int(t) = base.ty { t.max() } else { i128::MAX };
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
        let names = |n: &SyntaxNode| n.descendants().any(|n| matches!(n.kind(), PATH_EXPR | SELF_EXPR));
        names(l) && names(r)
    }

    /// The count of the list, or of the string, `node` reads a member of.
    fn count(&mut self, node: &SyntaxNode) -> Result<Linear, Refused> {
        match node.children().next() {
            Some(base) if is_path(&base) => {
                let at = self.reached(&base, node)?;
                Ok(self.counted(at, node, &member(node))?.sum)
            }
            _ => {
                let what = format!("`{}` is not a sum a clause can state", one_line(&node.text().to_string()));
                Err((node.text_range(), what, HELP.into()))
            }
        }
    }

    /// The member that is the count of a value of the type `ty`.
    fn count_name(&self, ty: Ty) -> Option<&'static str> {
        if ty == Ty::Str { Some("byteCount") } else { self.kind(ty).map(|_| "count") }
    }

    /// Which of [`COUNTED`] a type is.
    fn kind(&self, ty: Ty) -> Option<usize> {
        self.hir.adt_of(ty).and_then(|(a, _)| self.counted.iter().position(|c| *c == Some(a)))
    }

    /// The number `node` names: a parameter, the result, a field of one of
    /// them, or a count.
    fn place(&mut self, node: &SyntaxNode) -> Result<Sum, Refused> {
        let what = member(node);
        if node.kind() == FIELD_EXPR
            && matches!(what.as_str(), "count" | "byteCount")
            && let Some(base) = node.children().next()
        {
            let of = self.reached(&base, node)?;
            // A field may be named `count` too.
            if self.count_name(of.ty).is_some() || (self.field)(self.part(), of.ty, &what).is_err() {
                return self.counted(of, node, &what);
            }
        }
        // In a member of a list, `count` is that of its object.
        if node.kind() == PATH_EXPR
            && let Some(i) = self.receiver()
            && self.count_name(self.params[i].ty).is_some_and(|c| node.text() == c)
            && !self.params.iter().any(|p| node.text() == p.name.as_str())
        {
            let name = "self".to_string();
            return self.counted(Reached { param: Some(i), path: Vec::new(), ty: self.params[i].ty, name }, node, "");
        }
        let at = self.reached(node, node)?;
        let refuse = |what: String, help: &str| Err((node.text_range(), what, help.to_string()));
        let name = &at.name;
        match (at.ty, self.count_name(at.ty)) {
            (Ty::Error | Ty::Int(_), _) => Ok(Sum { sum: Linear::place(self.numbered_at(at, Asks::Itself)), size: 1 }),
            (Ty::Float(_), _) => refuse(format!("`{name}` is a float"), NOT_BOUNDS),
            (ty, Some(count)) => {
                let what = self.kind(ty).map_or("string".into(), |k| COUNTED[k].to_lowercase());
                refuse(format!("`{name}` is a {what}"), &format!("compare its count: `{name}.{count}`"))
            }
            _ => refuse(format!("`{name}` is not an integer"), HELP),
        }
    }

    /// The count of `of`, which `whole` reads as its `member`: `isEmpty`
    /// compares the count.
    fn counted(&mut self, of: Reached, whole: &SyntaxNode, member: &str) -> Result<Sum, Refused> {
        let its = self.count_name(of.ty);
        let member = if matches!(member, "count" | "byteCount") { member } else { its.unwrap_or("count") };
        if of.ty != Ty::Error && Some(member) != its {
            let kind = if member == "count" { "a list, a map or a set" } else { "a string" };
            return Err((whole.text_range(), format!("`{}` is not {kind}", of.name), HELP.into()));
        }
        let of = Reached { name: format!("{}.{member}", of.name), ..of };
        Ok(Sum { sum: Linear::place(self.numbered_at(of, Asks::Count)), size: 1 })
    }

    fn numbered_at(&mut self, at: Reached, asks: Asks) -> usize {
        let Reached { param, path, ty, name } = at;
        let old = self.old || self.entry && param.is_some_and(|i| self.params[i].inout);
        let name = if old { format!("old({name})") } else { name };
        let ty = match asks {
            Asks::Itself | Asks::Variant => ty,
            Asks::Count => Ty::INT,
            Asks::Flag | Asks::Null | Asks::Is(_) => Ty::Bool,
        };
        self.numbered(Named { param, path, asks, old, part: None, ty, name })
    }

    /// The object of the method, among the parameters.
    fn receiver(&self) -> Option<usize> {
        self.params.iter().rposition(|p| p.name == "self")
    }

    /// The parameter or the result `node` names, or the field it reads, in
    /// `whole`.
    fn reached(&self, node: &SyntaxNode, whole: &SyntaxNode) -> Result<Reached, Refused> {
        let refuse = |what: String, help: &str| Err((whole.text_range(), what, help.to_string()));
        if node.kind() == FIELD_EXPR
            && let Some(base) = node.children().next()
        {
            let of = self.reached(&base, whole)?;
            let field = member(node);
            if of.ty == Ty::Error {
                return Ok(of);
            }
            let name = format!("{}.{field}", of.name);
            if self.count_name(of.ty).is_some() {
                return refuse(format!("`{name}` is not a sum a clause can state"), HELP);
            }
            return match (self.field)(self.part(), of.ty, &field) {
                Ok((index, ty)) => {
                    let path = of.path.iter().copied().chain([index]).collect();
                    Ok(Reached { param: of.param, path, ty, name })
                }
                Err((why, help)) => refuse(format!("`{name}` {why}"), if help.is_empty() { HELP } else { &help }),
            };
        }
        let name = node.text().to_string();
        if let Some(of) = &self.it {
            return if name == "it" { Ok(of.at.clone()) } else { refuse(format!("`{name}` is not `it`"), HELP) };
        }
        let (param, ty) = match self.params.iter().position(|p| p.name == name) {
            Some(i) => {
                let p = &self.params[i];
                if p.lazy {
                    let what = format!("`{name}` is `lazy`: a clause that names it would evaluate it");
                    return refuse(what, "name a parameter that is not `lazy`");
                }
                if self.old && !p.inout {
                    return refuse(format!("`{name}` never changes, so `old` says nothing of it"), OLD_HELP);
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
                // A field of the object of the method, by its name alone.
                if let Some(i) = self.receiver() {
                    match (self.field)(self.part(), self.params[i].ty, &name) {
                        Ok(_) if self.old && !self.params[i].inout => {
                            return refuse(format!("`{name}` never changes, so `old` says nothing of it"), OLD_HELP);
                        }
                        Ok((index, ty)) => return Ok(Reached { param: Some(i), path: vec![index], ty, name }),
                        Err((why, help)) if !why.is_empty() && !why.starts_with(NO_SUCH) => {
                            return refuse(format!("`{name}` {why}"), if help.is_empty() { HELP } else { &help });
                        }
                        Err(_) => {}
                    }
                }
                let what = if name == "self" {
                    "`self` is named in a clause of a method, an extension or a member of a trait".into()
                } else if self.receiver().is_some() {
                    format!("a clause names the function's parameters and the fields of its object, not `{name}`")
                } else {
                    format!("a clause names the function's parameters, and `{name}` is not one")
                };
                return refuse(what, HELP);
            }
        };
        Ok(Reached { param, path: Vec::new(), ty, name })
    }
}

/// Whether `node` is a name, or a field read from one.
fn is_path(node: &SyntaxNode) -> bool {
    let plain = || !node.children_with_tokens().filter_map(|e| e.into_token()).any(|t| t.kind() == QUESTION_DOT);
    match node.kind() {
        PATH_EXPR | SELF_EXPR => true,
        FIELD_EXPR => plain() && node.children().next().is_some_and(|b| is_path(&b)),
        _ => false,
    }
}

/// Whether `node` is `null`.
/// Whether `node` is `true` or `false`.
fn is_yes(node: &SyntaxNode) -> bool {
    node.kind() == LITERAL && (node.text() == "true" || node.text() == "false")
}

/// `not` of what `node` says.
fn contrary(node: &SyntaxNode, said: Said) -> Result<Said, Refused> {
    if said.has_bound() {
        let what = "`not` over a comparison of floats is not a condition: NaN would meet it";
        return Err((node.text_range(), what.into(), NOT_BOUNDS.into()));
    }
    Ok(Said::Not(Box::new(said)))
}

fn is_null(node: &SyntaxNode) -> bool {
    node.kind() == LITERAL && node.text() == "null"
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
    let stated = stated(cx);
    let mut done = HashSet::new();
    for f in stated.keys() {
        take(cx, &stated, &mut done, *f);
    }
}

/// What each function stands for: the members of traits it implements, and
/// the method of a superclass it replaces.
pub(crate) fn stated(cx: &Cx) -> BTreeMap<FuncId, Vec<FuncId>> {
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
    stated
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
        let places = |c: &Clause| {
            let one = |n: &Named| (n.param, n.path.clone(), n.asks, n.old, n.part);
            (c.named.iter().map(one).collect::<Vec<_>>(), c.sums.clone())
        };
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
    // A field that is a member of the trait checks an `ensures` where it is
    // read as one. The rest has no place for a check.
    let checked = matches!(
        cx.sources[f.0 as usize],
        Source::Fun { .. } | Source::Generated { .. } | Source::FieldGetter { .. } | Source::LazyField { .. }
    );
    if !checked {
        let what = format!("the contract of `{}` is not checked yet in what stands for it here", name(cx, of[0]));
        cx.error(span.file, span.range, what, Some("write the member as a function (32.16)".into()));
    }
    cx.hir.contracts.insert(f, all);
}

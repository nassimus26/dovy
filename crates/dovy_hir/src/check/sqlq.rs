// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Typed queries (chapter 24.6): a lambda written where `sql.Where<T>` or
//! `sql.Column<T>` is expected is not a function. It is read here, at
//! compile time, after being checked like any lambda over a `T`, and
//! becomes the SQL it stands for: fields become columns, operators SQL
//! operators, and every part that does not depend on the row (a captured
//! variable, a call, a literal) a parameter evaluated where the query is
//! built. Anything else inside is an error that names it.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use super::{BodyCk, Expect, child};
use crate::collect::Item;
use crate::{BinOp, ExprId, ExprKind, Lit, LocalId, Logic, Ty, UnOp};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SqlKind {
    /// `Where<T>`: a condition, `filter { ... }`.
    Where,
    /// `Column<T>`: an expression to order by, `orderBy { ... }`.
    Column,
}

/// The SQL written so far, and the expressions its `?` stand for.
#[derive(Default)]
struct Out {
    text: String,
    params: Vec<ExprId>,
    /// The parameters compared with an `@Encrypted` field: sealed as it
    /// is, so the database compares ciphertexts.
    sealed: Vec<usize>,
    /// Whether the column read next may be an `@Encrypted` one: it is the
    /// side of an equality or `in` (deterministic only), or of `is null`
    /// (`nulls`, either).
    allow: bool,
    nulls: bool,
}

/// Why a part of the lambda has no SQL.
struct NoSql(TextRange, String);

impl BodyCk<'_> {
    /// The package `sql` of the standard library, when the program uses it.
    fn sql_package(&self) -> Option<usize> {
        self.cx.pkgs.names.iter().position(|n| n == "std.sql")
    }

    /// Whether `expect` asks for a typed query's lambda: `Where<T>` or
    /// `Column<T>` of the `sql` package, with the row type `T`.
    pub(super) fn sql_lambda_target(&self, expect: Expect) -> Option<(SqlKind, Ty, Ty)> {
        let t = expect.hint()?;
        let (adt, args) = self.cx.hir.adt_of(t)?;
        let pkg = self.sql_package()?;
        if self.cx.adt_pkg.get(adt.0 as usize) != Some(&pkg) || args.len() != 1 {
            return None;
        }
        let kind = match self.cx.hir.adt(adt).name.as_str() {
            "Where" => SqlKind::Where,
            "Column" => SqlKind::Column,
            _ => return None,
        };
        Some((kind, args[0], t))
    }

    /// `{ it.city == city }` where a `Where<T>` or `Column<T>` is expected:
    /// the value `Where(sql, [parameters])` the lambda stands for.
    pub(super) fn sql_lambda(&mut self, node: &SyntaxNode, kind: SqlKind, row: Ty, whole: Ty) -> ExprId {
        let range = node.text_range();
        let written: Vec<SyntaxNode> = child(node, LAMBDA_PARAMS)
            .map(|ps| ps.children().filter(|n| n.kind() == LAMBDA_PARAM).collect())
            .unwrap_or_default();
        let name = match written.as_slice() {
            [] => "it".to_string(),
            [p] if p.children().any(|n| crate::collect::is_type_node(n.kind())) => {
                self.error_help(
                    p.text_range(),
                    "the row of a typed query has the query's type",
                    "leave the type out: `{ c -> ... }`",
                );
                return self.error_expr(range);
            }
            [p] => p.text().to_string().trim().to_string(),
            _ => {
                self.error_help(range, "the lambda of a typed query takes one row", "write `{ it.field ... }`");
                return self.error_expr(range);
            }
        };
        // The row is a local no code reads: the lambda is never run, and
        // what it captures is read here, where the query is built.
        let start = self.body.locals.len() as u32;
        self.scopes.push();
        let row_local = self.add_local(name, row, false, false);
        let outer_ret = self.ret.replace(Ty::Error);
        let outer_exits = self.exits.replace(Vec::new());
        let outer_loops = std::mem::take(&mut self.loops);
        let outer_rows = self.query_rows.replace(start);
        let body = match kind {
            SqlKind::Where => self.block(node, Expect::Ty(Ty::Bool)),
            SqlKind::Column => self.block(node, Expect::Infer),
        };
        self.query_rows = outer_rows;
        self.loops = outer_loops;
        self.ret = outer_ret;
        self.exits = outer_exits;
        self.scopes.pop();
        if self.ty(body) == Ty::Error {
            return self.error_expr(range);
        }
        let mut out = Out::default();
        let table = self.cx.hir.adt_of(row).and_then(|(a, _)| self.sql_table(a)).unwrap_or_default();
        let ctx = vec![(row_local, table)];
        if let Err(NoSql(at, message)) = self.sqlify(body, &ctx, start, &mut out) {
            self.error_help(
                at,
                message,
                "a typed query's lambda holds fields, comparisons, `and`, `or`, `not`, arithmetic, `contains`, `startsWith`, `endsWith`, `lower`, `upper`, `in` and values from outside it",
            );
            return self.error_expr(range);
        }
        self.sql_value(kind, row, whole, out, range)
    }

    /// `Where<T>(text, [sql.toValue(p), ...])`.
    fn sql_value(&mut self, kind: SqlKind, row: Ty, whole: Ty, out: Out, range: TextRange) -> ExprId {
        let Some(pkg) = self.sql_package() else { return self.error_expr(range) };
        let items = &self.cx.pkgs.items[pkg];
        let (Some(Item::Func(to_value)), Some(Item::Adt(value_adt)), Some(Item::Adt(target))) = (
            items.get("toValue").copied(),
            items.get("SqlValue").copied(),
            items.get(if kind == SqlKind::Where { "Where" } else { "Column" }).copied(),
        ) else {
            return self.error_expr(range);
        };
        let sql_value = Ty::Adt(value_adt);
        let mut values = Vec::new();
        for p in out.params.clone() {
            let ty = self.ty(p);
            let call = match self.expand(to_value, &[ty], range) {
                Some(Some(x)) => ExprKind::Call {
                    func: x,
                    receiver: None,
                    args: vec![(0, p)],
                    defaults: Vec::new(),
                    targs: Vec::new(),
                },
                Some(None) => return self.error_expr(range),
                None => ExprKind::Call {
                    func: to_value,
                    receiver: None,
                    args: vec![(0, p)],
                    defaults: Vec::new(),
                    targs: vec![ty],
                },
            };
            let mut value = self.alloc(call, sql_value, range);
            if out.sealed.contains(&values.len()) {
                let Some(Item::Func(seal)) = self.cx.pkgs.items[pkg].get("sealed").copied() else {
                    return self.error_expr(range);
                };
                let yes = self.alloc(ExprKind::Lit(Lit::Bool(true)), Ty::Bool, range);
                let call = ExprKind::Call {
                    func: seal,
                    receiver: None,
                    args: vec![(0, value), (1, yes)],
                    defaults: Vec::new(),
                    targs: Vec::new(),
                };
                value = self.alloc(call, sql_value, range);
            }
            values.push(value);
        }
        let Some(list_adt) = self.cx.hir.list else { return self.error_expr(range) };
        let list_ty = self.cx.hir.app(list_adt, vec![sql_value]);
        let list = self.alloc(ExprKind::ListLit(values), list_ty, range);
        let text = self.alloc(ExprKind::Lit(Lit::Str(out.text)), Ty::Str, range);
        let ctor = self.cx.hir.adt(target).ctor;
        let call = ExprKind::Call {
            func: ctor,
            receiver: None,
            args: vec![(0, text), (1, list)],
            defaults: Vec::new(),
            targs: vec![row],
        };
        self.alloc(call, whole, range)
    }

    /// Whether `e` reads the row or a local of the lambda's own.
    pub(super) fn reads_row(&self, e: ExprId, start: u32) -> bool {
        if let ExprKind::Local(l) = &self.body.exprs[e.0 as usize].kind
            && l.0 >= start
        {
            return true;
        }
        crate::effects::children(&self.body, e).into_iter().any(|c| self.reads_row(c, start))
    }

    fn range_of(&self, e: ExprId) -> TextRange {
        self.body.exprs[e.0 as usize].span.range
    }

    /// The column a field path of the row stands for: `it.title` is
    /// `title`, and `it.address.city`, through an `@Embedded` value,
    /// `addressCity`.
    fn sql_column(&self, e: ExprId, ctx: &[(LocalId, String)]) -> Option<String> {
        match &self.body.exprs[e.0 as usize].kind {
            ExprKind::Field { base, index } => {
                let base_ty = self.ty(*base);
                let (adt, _) = self.cx.hir.adt_of(base_ty)?;
                let name = self.cx.hir.adt(adt).fields.get(*index)?.name.clone();
                if let ExprKind::Local(l) = self.body.exprs[base.0 as usize].kind
                    && let Some((_, table)) = ctx.iter().find(|(r, _)| *r == l)
                {
                    return Some(if table.is_empty() { name } else { format!("{table}.{name}") });
                }
                let prefix = self.sql_column(*base, ctx)?;
                Some(format!("{prefix}{}", crate::repo::upper_first(&name)))
            }
            ExprKind::NonNull(x) | ExprKind::Lift(x) => self.sql_column(*x, ctx),
            _ => None,
        }
    }

    /// The declaration of a value or class, from its constructor.
    fn sql_decl(&self, adt: crate::AdtId) -> Option<SyntaxNode> {
        let ctor = self.cx.hir.adt(adt).ctor;
        match self.cx.sources.get(ctor.0 as usize)? {
            crate::collect::Source::Ctor { node, .. } => Some(node.clone()),
            _ => None,
        }
    }

    /// The table of a row type: its `@Table("name")`.
    fn sql_table(&self, adt: crate::AdtId) -> Option<String> {
        let decl = self.sql_decl(adt)?;
        let a = crate::web::annotation_named(&decl, "Table")?;
        crate::web::annotation_string(&a)
    }

    /// The field of `adt` named `name` as declared, with its annotations.
    fn sql_field_decl(&self, adt: crate::AdtId, name: &str) -> Option<SyntaxNode> {
        let decl = self.sql_decl(adt)?;
        let header = decl.children().find(|n| n.kind() == HEADER)?;
        header
            .children()
            .filter(|n| matches!(n.kind(), FIELD | PARAM))
            .find(|f| crate::repo::name_of(f).as_deref() == Some(name))
    }

    /// The key column of a row type: its `@Id` field.
    fn sql_key(&self, adt: crate::AdtId) -> Option<String> {
        let fields = self.cx.hir.adt(adt).fields.clone();
        fields
            .iter()
            .find(|f| {
                self.sql_field_decl(adt, &f.name).is_some_and(|d| crate::web::annotation_named(&d, "Id").is_some())
            })
            .map(|f| f.name.clone())
    }

    /// How the field `e` reads is `@Encrypted`: "deterministic", "random",
    /// or "" when it is not.
    fn sql_sealing(&self, e: ExprId) -> &'static str {
        match &self.body.exprs[e.0 as usize].kind {
            ExprKind::NonNull(x) | ExprKind::Lift(x) => self.sql_sealing(*x),
            ExprKind::Field { base, index } => {
                let Some((adt, _)) = self.cx.hir.adt_of(self.ty(*base)) else { return "" };
                let Some(name) = self.cx.hir.adt(adt).fields.get(*index).map(|f| f.name.clone()) else { return "" };
                let Some(decl) = self.sql_field_decl(adt, &name) else { return "" };
                match crate::web::annotation_named(&decl, "Encrypted") {
                    Some(a) if a.text().to_string().replace(' ', "").contains("deterministic=true") => "deterministic",
                    Some(_) => "random",
                    None => "",
                }
            }
            _ => "",
        }
    }

    /// One side of an equality or `in`: an `@Encrypted` column is read as
    /// it is, and the parameters of a side that is not one are sealed.
    fn sql_side(
        &mut self,
        e: ExprId,
        other: ExprId,
        ctx: &[(LocalId, String)],
        start: u32,
        out: &mut Out,
    ) -> Result<(), NoSql> {
        let first = out.params.len();
        out.allow = !self.sql_sealing(e).is_empty() && self.sql_column(e, ctx).is_some();
        let done = self.sqlify(e, ctx, start, out);
        out.allow = false;
        done?;
        if self.sql_sealing(e).is_empty() && !self.sql_sealing(other).is_empty() {
            out.sealed.extend(first..out.params.len());
        }
        Ok(())
    }

    /// `it.orders.value.any { o -> ... }` (or `all`): an `exists` over the
    /// related rows, joined by the relation's key.
    fn sql_relation(
        &mut self,
        list: ExprId,
        lambda: ExprId,
        all: bool,
        ctx: &[(LocalId, String)],
        start: u32,
        out: &mut Out,
        at: TextRange,
    ) -> Result<(), NoSql> {
        let not_relation = || {
            NoSql(
                at,
                "`any` and `all` in a typed query are for a relation of the row: `it.orders.value.any { ... }`".into(),
            )
        };
        // `x.value`, the related rows, with `x` a relation of a row.
        let ExprKind::Call { func, receiver: Some(rel), .. } = self.body.exprs[list.0 as usize].kind.clone() else {
            return Err(not_relation());
        };
        if !self.cx.hir.funcs[func.0 as usize].name.ends_with("value") {
            return Err(not_relation());
        }
        let ExprKind::Field { base, index } = self.body.exprs[rel.0 as usize].kind.clone() else {
            return Err(not_relation());
        };
        let ExprKind::Local(owner_row) = self.body.exprs[base.0 as usize].kind else { return Err(not_relation()) };
        let Some((_, owner_table)) = ctx.iter().find(|(r, _)| *r == owner_row).cloned() else {
            return Err(not_relation());
        };
        let Some((owner, _)) = self.cx.hir.adt_of(self.ty(base)) else { return Err(not_relation()) };
        let field = self.cx.hir.adt(owner).fields[index].name.clone();
        let decl = self.sql_field_decl(owner, &field).ok_or_else(not_relation)?;
        let Some(a) = ["HasMany", "HasOne"].iter().find_map(|k| crate::web::annotation_named(&decl, k)) else {
            return Err(NoSql(
                at,
                format!("`{field}` is not a `@HasMany` or `@HasOne` relation, which a typed query reads with `exists`"),
            ));
        };
        let by = crate::repo::arg_named(&a, "by").unwrap_or_default();
        // The related type: `T` of the `List<T>` or `T?` the relation holds.
        let held = self.ty(list);
        let held = self.cx.hir.inner(held).unwrap_or(held);
        let target = match self.cx.hir.adt_of(held) {
            Some((l, args)) if Some(l) == self.cx.hir.list && args.len() == 1 => {
                self.cx.hir.adt_of(args[0]).map(|(x, _)| x)
            }
            Some((x, _)) => Some(x),
            None => None,
        };
        let target = target.ok_or_else(not_relation)?;
        let (Some(table), Some(key)) = (self.sql_table(target), self.sql_key(owner)) else {
            return Err(NoSql(at, format!("`{field}` relates rows without a `@Table` or an `@Id`")));
        };
        let ExprKind::Lambda { params, body, .. } = self.body.exprs[lambda.0 as usize].kind.clone() else {
            return Err(NoSql(at, "`any` and `all` take a lambda here".into()));
        };
        let [p] = params.as_slice() else { return Err(NoSql(at, "the lambda takes one row".into())) };
        let mut inner = ctx.to_vec();
        inner.push((*p, table.clone()));
        let key_col = if owner_table.is_empty() { key } else { format!("{owner_table}.{key}") };
        out.text.push_str(if all { "not exists (select 1 from " } else { "exists (select 1 from " });
        out.text.push_str(&format!("{table} where {table}.{by} = {key_col} and "));
        if all {
            out.text.push_str("not ");
        }
        out.text.push('(');
        self.sqlify(body, &inner, start, out)?;
        out.text.push_str("))");
        Ok(())
    }

    fn sqlify(&mut self, e: ExprId, ctx: &[(LocalId, String)], start: u32, out: &mut Out) -> Result<(), NoSql> {
        if !self.reads_row(e, start) {
            if matches!(self.body.exprs[e.0 as usize].kind, ExprKind::Lit(Lit::Null)) {
                out.text.push_str("null");
            } else {
                out.text.push('?');
                out.params.push(e);
            }
            return Ok(());
        }
        let at = self.range_of(e);
        if let Some(c) = self.sql_column(e, ctx) {
            let ty = self.ty(e);
            let shown = self.show(ty);
            if shown.starts_with("Rel<") {
                return Err(NoSql(at, format!("`{c}` is a relation, which a typed query cannot read yet")));
            }
            match self.sql_sealing(e) {
                _ if out.nulls => {}
                "random" => {
                    return Err(NoSql(
                        at,
                        format!(
                            "`{c}` is `@Encrypted` with a random nonce, so no query can compare it: make it `@Encrypted(deterministic = true)`"
                        ),
                    ));
                }
                "deterministic" if !out.allow => {
                    return Err(NoSql(
                        at,
                        format!(
                            "`{c}` is `@Encrypted`, so a typed query compares it for equality only (`==`, `!=`, `in`)"
                        ),
                    ));
                }
                _ => {}
            }
            out.text.push_str(&c);
            return Ok(());
        }
        let kind = self.body.exprs[e.0 as usize].kind.clone();
        match kind {
            ExprKind::Block { stmts, tail: Some(t) } if stmts.is_empty() => self.sqlify(t, ctx, start, out),
            ExprKind::NonNull(x) | ExprKind::Lift(x) => self.sqlify(x, ctx, start, out),
            ExprKind::Local(l) if ctx.iter().any(|(r, _)| *r == l) => {
                Err(NoSql(at, "a typed query compares the row's fields, not the row".into()))
            }
            ExprKind::Logic(op, a, b) => {
                out.text.push('(');
                self.sqlify(a, ctx, start, out)?;
                out.text.push_str(if op == Logic::And { " and " } else { " or " });
                self.sqlify(b, ctx, start, out)?;
                out.text.push(')');
                Ok(())
            }
            ExprKind::Unary(UnOp::Not, x) => {
                out.text.push_str("not (");
                self.sqlify(x, ctx, start, out)?;
                out.text.push(')');
                Ok(())
            }
            ExprKind::Unary(UnOp::Neg, x) => {
                out.text.push_str("-(");
                self.sqlify(x, ctx, start, out)?;
                out.text.push(')');
                Ok(())
            }
            ExprKind::IsNull { value, negated } => {
                out.nulls = self.sql_column(value, ctx).is_some();
                let done = self.sqlify(value, ctx, start, out);
                out.nulls = false;
                done?;
                out.text.push_str(if negated { " is not null" } else { " is null" });
                Ok(())
            }
            ExprKind::Binary(op, a, b) => {
                let text_op = match op {
                    BinOp::Eq => "=",
                    BinOp::Ne => "<>",
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    BinOp::Ge => ">=",
                    BinOp::Add if self.ty(e) == Ty::Str => "||",
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Div => "/",
                    BinOp::Rem => "%",
                    _ => return Err(NoSql(at, "this operator has no SQL in a typed query".into())),
                };
                out.text.push('(');
                if matches!(op, BinOp::Eq | BinOp::Ne) {
                    self.sql_side(a, b, ctx, start, out)?;
                    out.text.push_str(&format!(" {text_op} "));
                    self.sql_side(b, a, ctx, start, out)?;
                } else {
                    self.sqlify(a, ctx, start, out)?;
                    out.text.push_str(&format!(" {text_op} "));
                    self.sqlify(b, ctx, start, out)?;
                }
                out.text.push(')');
                Ok(())
            }
            ExprKind::Call { func, receiver, args, .. } => {
                let full = self.cx.hir.funcs[func.0 as usize].name.clone();
                let name = full.rsplit('.').next().unwrap_or(&full).to_string();
                let arg = args.first().map(|a| a.1);
                match (receiver, name.as_str(), arg) {
                    // `it.title.contains(word)` and its kin: `like`, with
                    // the word's `%` and `_` escaped.
                    (Some(r), "contains" | "startsWith" | "endsWith", Some(a))
                        if self.ty(r) == Ty::Str && self.reads_row(r, start) && !self.reads_row(a, start) =>
                    {
                        let (before, after) = match name.as_str() {
                            "contains" => (true, true),
                            "startsWith" => (false, true),
                            _ => (true, false),
                        };
                        self.sqlify(r, ctx, start, out)?;
                        out.text.push_str(" like ? escape '\\'");
                        let p = self.sql_pattern(a, before, after, at)?;
                        out.params.push(p);
                        Ok(())
                    }
                    (Some(r), "lower" | "upper", None) if self.ty(r) == Ty::Str => {
                        out.text.push_str(&format!("{name}("));
                        self.sqlify(r, ctx, start, out)?;
                        out.text.push(')');
                        Ok(())
                    }
                    // `ids.contains(it.id)`: `id in (...)`.
                    (Some(r), "contains", Some(a)) if !self.reads_row(r, start) => {
                        out.allow = !self.sql_sealing(a).is_empty() && self.sql_column(a, ctx).is_some();
                        let done = self.sqlify(a, ctx, start, out);
                        out.allow = false;
                        done?;
                        out.text.push_str(" in (?)");
                        if !self.sql_sealing(a).is_empty() {
                            out.sealed.push(out.params.len());
                        }
                        out.params.push(r);
                        Ok(())
                    }
                    // `it.orders.value.any { o -> ... }`: `exists`.
                    (Some(r), "any" | "all", Some(a)) if self.reads_row(r, start) => {
                        self.sql_relation(r, a, name == "all", ctx, start, out, at)
                    }
                    // `==` on values that compare by `equals`.
                    (Some(r), "equals" | "eq", Some(a)) => {
                        out.text.push('(');
                        self.sql_side(r, a, ctx, start, out)?;
                        out.text.push_str(" = ");
                        self.sql_side(a, r, ctx, start, out)?;
                        out.text.push(')');
                        Ok(())
                    }
                    _ => Err(NoSql(at, format!("`{full}` cannot be called inside a typed query: the database runs the query, and has no `{name}`"))),
                }
            }
            ExprKind::Field { .. } => Err(NoSql(
                at,
                "this field is not a column of the row: a typed query reads the row's fields and the fields of its `@Embedded` values".into(),
            )),
            _ => Err(NoSql(at, "this has no SQL in a typed query".into())),
        }
    }

    /// `sql.pattern(a, before, after)`: the text of `a` as a `like`
    /// pattern.
    fn sql_pattern(&mut self, a: ExprId, before: bool, after: bool, at: TextRange) -> Result<ExprId, NoSql> {
        let pkg = self.sql_package().ok_or_else(|| NoSql(at, "import `sql`".into()))?;
        let Some(Item::Func(f)) = self.cx.pkgs.items[pkg].get("pattern").copied() else {
            return Err(NoSql(at, "the `sql` package has no `pattern`".into()));
        };
        let ret = self.cx.hir.funcs[f.0 as usize].ret;
        let b = self.alloc(ExprKind::Lit(Lit::Bool(before)), Ty::Bool, at);
        let c = self.alloc(ExprKind::Lit(Lit::Bool(after)), Ty::Bool, at);
        let call = ExprKind::Call {
            func: f,
            receiver: None,
            args: vec![(0, a), (1, b), (2, c)],
            defaults: Vec::new(),
            targs: Vec::new(),
        };
        Ok(self.alloc(call, ret, at))
    }
}

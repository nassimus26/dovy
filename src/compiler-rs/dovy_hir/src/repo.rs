// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Repositories (chapter 24.6): a trait marked `@Repository` that extends
//! `sql.Crud<T, K>` or `sql.Repository<T, K>` gets a class `<Trait>Impl`
//! written at the end of its file, before declarations are collected.
//! `@Query` methods run the SQL written; a method whose name reads as a
//! query (`findByTitleContainingOrderByIdDesc`) gets SQL written from its
//! name and checked against the fields of the row type here, at compile
//! time. The class calls the `sql` package.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode, TextRange, TextSize};

use crate::web::{annotation_named, annotation_string};

/// A field of a row type, as written.
#[derive(Clone)]
struct Field {
    name: String,
    ty: String,
    id: bool,
    generated: bool,
    version: bool,
    /// How the field is read from a row: `address.city` for the column
    /// `addressCity` of an `@Embedded` value.
    path: String,
    /// What the repository writes into it (24.6): `CreatedAt`, `UpdatedAt`,
    /// `CreatedBy`, `UpdatedBy`, `DeletedAt`, `TenantId`, or "".
    role: &'static str,
    /// How an `@Encrypted` field is sealed: "deterministic", "random", or
    /// "" when it is not encrypted.
    sealed: &'static str,
}

/// The annotations that give a field its role.
const ROLES: [&str; 7] = ["CreatedAt", "UpdatedAt", "CreatedBy", "UpdatedBy", "DeletedAt", "TenantId", "NaturalId"];

/// A lifecycle hook of a row type: a method marked `@BeforeInsert`,
/// `@BeforeUpdate` or `@BeforeWrite`, and whether it returns a `Result`.
#[derive(Clone)]
struct Hook {
    kind: &'static str,
    name: String,
    result: bool,
}

/// A relation of a row type: `@HasMany`, `@HasOne` or `@BelongsTo`.
#[derive(Clone)]
struct Relation {
    field: String,
    kind: &'static str,
    by: String,
    /// `@ManyToMany`: the table linking the rows, and its column holding
    /// the related row's key.
    through: String,
    to: String,
    /// The type the relation holds, as written: `Rel<List<Order>>`.
    ty: String,
    /// `owned = true`: the related rows are part of this row's aggregate,
    /// written and deleted with it.
    owned: bool,
}

impl Relation {
    /// The related row type: `Order` for `Rel<List<Order>>`.
    fn target(&self) -> String {
        let t = self.ty.trim();
        let t = t.strip_prefix("Rel<").and_then(|t| t.strip_suffix('>')).unwrap_or(t).trim();
        let t = t.strip_prefix("List<").and_then(|t| t.strip_suffix('>')).unwrap_or(t);
        t.trim_end_matches('?').trim().to_string()
    }
}

#[derive(Clone)]
struct RowType {
    table: Option<String>,
    /// The columns: every field but the relations.
    fields: Vec<Field>,
    rels: Vec<Relation>,
    /// Every field's name, in order, for the constructor.
    order: Vec<String>,
    /// `@SoftDelete` on the type.
    soft: bool,
    hooks: Vec<Hook>,
    /// `@History` on the type.
    history: bool,
    /// The arguments of `@CachedRows` on the type, as written.
    cached: Option<String>,
    /// `@Filter(name, condition)` on the type: its arguments as written,
    /// and the condition as a Dovy string literal holds it.
    filter: Option<(String, String)>,
    /// The field holding a composite key: `@Id @Embedded key: LineKey`.
    composite: Option<String>,
    /// The field `@Owned(by = ...)` names: whose id a row's owner has
    /// (chapter 24.12).
    owner: Option<String>,
}

impl RowType {
    /// The field that holds a row's owner.
    fn owned_by(&self) -> Option<&Field> {
        self.owner.as_ref().and_then(|o| self.fields.iter().find(|f| f.path == *o))
    }

    fn id(&self) -> Option<&Field> {
        self.fields.iter().find(|f| f.id)
    }

    /// The key: its columns, one for a plain key, one per field of the
    /// embedded value for a composite one.
    fn key(&self) -> Key {
        let idx: Vec<usize> = (0..self.fields.len()).filter(|i| self.fields[*i].id).collect();
        let cols = idx.iter().map(|i| self.fields[*i].name.clone()).collect();
        // The path of each column inside the key value, `order` for `key.order`.
        let inner = match &self.composite {
            Some(c) => idx
                .iter()
                .map(|i| Some(self.fields[*i].path.trim_start_matches(&format!("{c}.")).to_string()))
                .collect(),
            None => idx.iter().map(|_| None).collect(),
        };
        Key { idx, cols, inner, field: self.composite.clone() }
    }

    /// The columns a relation's `by` names on this row type, with their
    /// paths: one for a plain field, one per field of an `@Embedded` value
    /// (which holds a composite key of the related row).
    fn by_columns(&self, by: &str) -> Vec<(String, String)> {
        if let Some(f) = self.fields.iter().find(|f| f.path == by) {
            return vec![(f.name.clone(), f.path.clone())];
        }
        let inside = format!("{by}.");
        self.fields.iter().filter(|f| f.path.starts_with(&inside)).map(|f| (f.name.clone(), f.path.clone())).collect()
    }

    /// The key's columns with their paths.
    fn key_columns(&self) -> Vec<(String, String)> {
        self.fields.iter().filter(|f| f.id).map(|f| (f.name.clone(), f.path.clone())).collect()
    }

    /// The field with this role, if any.
    fn role(&self, role: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.role == role)
    }

    /// The row as the hooks of `kind` give it, from `x`.
    fn hooked(&self, kind: &str) -> String {
        let mut out = "x".to_string();
        for h in self.hooks.iter().filter(|h| h.kind == kind || h.kind == "BeforeWrite") {
            out = format!("{out}.{}(){}", h.name, if h.result { "?" } else { "" });
        }
        out
    }
}

/// The string given to an annotation for `name`, or its first string when
/// `name` is not written.
pub(crate) fn arg_named(a: &SyntaxNode, name: &str) -> Option<String> {
    let list = a.children().find(|n| n.kind() == ARG_LIST)?;
    for arg in list.children().filter(|n| n.kind() == ARG) {
        let named = arg.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string());
        if (named.as_deref() == Some(name) || named.is_none())
            && let Some(lit) = arg.descendants().find(|n| n.kind() == STRING_LIT)
        {
            return Some(lit.text().to_string().trim_matches('"').to_string());
        }
    }
    None
}

/// Every string given to an annotation, in order.
/// Every string given to an annotation, in order.
pub(crate) fn arg_strings_of(a: &SyntaxNode) -> Vec<String> {
    arg_strings(a)
}

fn arg_strings(a: &SyntaxNode) -> Vec<String> {
    a.descendants()
        .filter(|n| n.kind() == STRING_LIT)
        .map(|l| l.text().to_string().trim_matches('"').to_string())
        .collect()
}

pub(crate) fn name_of(node: &SyntaxNode) -> Option<String> {
    node.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string())
}

/// The value or class named `name` in any of `files`, with its table and
/// fields.
fn row_type(files: &[Parse], name: &str) -> Option<RowType> {
    row_type_in(files, name, "", "", 0)
}

pub(crate) fn lower_first(s: &str) -> String {
    let mut cs = s.chars();
    match cs.next() {
        Some(c) => c.to_lowercase().collect::<String>() + cs.as_str(),
        None => String::new(),
    }
}

/// The key of a row type as generated code writes it: plain (one column)
/// or composite (the fields of an `@Embedded` value marked `@Id`).
struct Key {
    /// The key's fields, as indices into the row's columns.
    idx: Vec<usize>,
    cols: Vec<String>,
    /// For a composite key, each column's path inside the key's value.
    inner: Vec<Option<String>>,
    /// For a composite key, the row's field that holds it.
    field: Option<String>,
}

impl Key {
    fn composite(&self) -> bool {
        self.field.is_some()
    }

    /// The condition that picks one row: `id = ?`, or `keyA = ? and keyB = ?`.
    fn cond(&self) -> String {
        self.cols.iter().map(|c| format!("{c} = ?")).collect::<Vec<_>>().join(" and ")
    }

    /// The columns in order, for `order by`.
    fn order(&self) -> String {
        self.cols.join(", ")
    }

    /// The parameters of `cond` from a key held in the variable `var`.
    fn params(&self, var: &str) -> String {
        self.inner
            .iter()
            .map(|p| match p {
                Some(p) => format!("sql.toValue({var}.{p})"),
                None => format!("sql.toValue({var})"),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The parameters of `cond` from the row's values `v`.
    fn values(&self) -> String {
        self.idx.iter().map(|i| format!("v[{i}]")).collect::<Vec<_>>().join(", ")
    }

    /// The key of the row's values `v`, as text inside a string literal.
    fn shown(&self) -> String {
        self.idx.iter().map(|i| format!("${{v[{i}].show()}}")).collect::<Vec<_>>().join(", ")
    }
}

/// The fields of `name` as columns, each named `prefix` then the field's
/// name and read through `path`, for an `@Embedded` value inside a row.
fn row_type_in(files: &[Parse], name: &str, prefix: &str, path: &str, depth: usize) -> Option<RowType> {
    if depth > 8 {
        return None;
    }
    for parse in files {
        for decl in parse.tree().decls() {
            if !matches!(decl.kind(), VALUE_DECL | CLASS_DECL) || name_of(&decl).as_deref() != Some(name) {
                continue;
            }
            let table = annotation_named(&decl, "Table").and_then(|a| annotation_string(&a));
            let mut fields = Vec::new();
            let mut rels = Vec::new();
            let mut order = Vec::new();
            let mut composite = None;
            let header = decl.children().find(|n| n.kind() == HEADER);
            for f in header.iter().flat_map(|h| h.children()).filter(|n| matches!(n.kind(), FIELD | PARAM)) {
                let Some(fname) = name_of(&f) else { continue };
                order.push(fname.clone());
                let ty = f.children().find(is_type).map(|t| t.text().to_string()).unwrap_or_default();
                let ty = crate::conds::unaliased(files, &ty);
                let rel = ["HasMany", "HasOne", "BelongsTo", "ManyToMany"]
                    .into_iter()
                    .find_map(|k| annotation_named(&f, k).map(|a| (k, a)));
                if let Some((kind, a)) = rel {
                    let named = |n: &str| {
                        let list = a.children().find(|c| c.kind() == ARG_LIST);
                        list.iter().flat_map(|l| l.children()).filter(|c| c.kind() == ARG).find_map(|arg| {
                            let given = arg.children().find(|c| c.kind() == NAME)?.text().to_string();
                            if given != n {
                                return None;
                            }
                            arg.descendants()
                                .find(|c| c.kind() == STRING_LIT)
                                .map(|l| l.text().to_string().trim_matches('"').to_string())
                        })
                    };
                    let mut r = Relation {
                        field: fname,
                        kind,
                        by: String::new(),
                        through: String::new(),
                        to: String::new(),
                        ty,
                        owned: a.text().to_string().replace(' ', "").contains("owned=true"),
                    };
                    if kind == "ManyToMany" {
                        r.through = arg_named(&a, "through").unwrap_or_default();
                        r.by = named("by").unwrap_or_else(|| format!("{}Id", lower_first(name)));
                        r.to = named("to").unwrap_or_else(|| format!("{}Id", lower_first(&r.target())));
                    } else {
                        r.by = arg_named(&a, "by").unwrap_or_default();
                    }
                    if prefix.is_empty() {
                        rels.push(r);
                    }
                    continue;
                }
                let column = if prefix.is_empty() { fname.clone() } else { format!("{prefix}{}", upper_first(&fname)) };
                let at = if path.is_empty() { fname.clone() } else { format!("{path}.{fname}") };
                if annotation_named(&f, "Embedded").is_some() {
                    let inner = ty.trim().trim_end_matches('?').to_string();
                    let mut e = row_type_in(files, &inner, &column, &at, depth + 1)?;
                    // `@Id` on an embedded value: a composite key (24.6).
                    if annotation_named(&f, "Id").is_some() && prefix.is_empty() {
                        for k in e.fields.iter_mut() {
                            k.id = true;
                        }
                        composite = Some(fname.clone());
                    }
                    fields.extend(e.fields);
                    continue;
                }
                let id = annotation_named(&f, "Id");
                let generated =
                    id.as_ref().is_some_and(|a| a.text().to_string().replace(' ', "").contains("generated=true"));
                let version = annotation_named(&f, "Version").is_some();
                let role = ROLES.into_iter().find(|r| annotation_named(&f, r).is_some()).unwrap_or("");
                let sealed = match annotation_named(&f, "Encrypted") {
                    Some(a) if a.text().to_string().replace(' ', "").contains("deterministic=true") => "deterministic",
                    Some(_) => "random",
                    None => "",
                };
                fields.push(Field { name: column, ty, id: id.is_some(), generated, version, path: at, role, sealed });
            }
            let soft = annotation_named(&decl, "SoftDelete").is_some();
            let mut hooks = Vec::new();
            let body = decl.children().find(|n| n.kind() == BODY);
            for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
                let Some(kind) = ["BeforeInsert", "BeforeUpdate", "BeforeWrite"]
                    .into_iter()
                    .find(|k| annotation_named(&fun, k).is_some())
                else {
                    continue;
                };
                let Some(fname) = name_of(&fun) else { continue };
                let ret =
                    fun.children().find(|n| n.kind() == RET_TYPE).map(|r| r.text().to_string()).unwrap_or_default();
                let result = ret.trim().trim_start_matches(':').trim().starts_with("Result");
                hooks.push(Hook { kind, name: fname, result });
            }
            let history = annotation_named(&decl, "History").is_some();
            let cached = annotation_named(&decl, "CachedRows").map(|a| {
                let list =
                    a.children().find(|n| n.kind() == ARG_LIST).map(|l| l.text().to_string()).unwrap_or_default();
                list.trim().trim_start_matches('(').trim_end_matches(')').trim().to_string()
            });
            let owner = owned_annotation(&decl).map(|a| arg_named(&a, "by").unwrap_or_default());
            let filter = annotation_named(&decl, "Filter").and_then(|a| {
                let list =
                    a.children().find(|n| n.kind() == ARG_LIST).map(|l| l.text().to_string()).unwrap_or_default();
                let args = list.trim().trim_start_matches('(').trim_end_matches(')').trim().to_string();
                let strings = string_literals(&args);
                strings.get(1).map(|c| (args, c.clone()))
            });
            return Some(RowType {
                table,
                fields,
                rels,
                order,
                soft,
                hooks,
                history,
                cached,
                filter,
                composite,
                owner,
            });
        }
    }
    None
}

pub(crate) fn is_type(n: &SyntaxNode) -> bool {
    format!("{:?}", n.kind()).ends_with("_TYPE")
}

/// The text of a string literal as it is read: escapes undone.
pub(crate) fn unescape(raw: &str) -> String {
    let mut out = String::new();
    let mut cs = raw.chars();
    while let Some(c) = cs.next() {
        if c == '\\' {
            match cs.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

pub(crate) fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Text put inside a Dovy string literal.
pub(crate) fn literal(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

/// The type `T` of `Result<T>` or `Result<T, E>`, as written.
pub(crate) fn result_ok(text: &str) -> Option<String> {
    let inner = text.trim().strip_prefix("Result<")?.strip_suffix('>')?;
    let mut depth = 0;
    for (i, c) in inner.char_indices() {
        match c {
            '<' | '(' => depth += 1,
            '>' | ')' => depth -= 1,
            ',' if depth == 0 => return Some(inner[..i].trim().to_string()),
            _ => {}
        }
    }
    Some(inner.trim().to_string())
}

/// What a method's result asks for.
enum Shape {
    List(String),
    Slice(String),
    PageOf(String),
    Stream(String),
    Optional(String),
    One(String),
    Int,
    Bool,
    Unit,
}

fn shape(ok: &str) -> Shape {
    let ok = ok.trim();
    if let Some(e) = ok.strip_prefix("List<").and_then(|s| s.strip_suffix('>')) {
        return Shape::List(e.trim().to_string());
    }
    let bare = ok.strip_prefix("sql.").unwrap_or(ok);
    for (name, make) in
        [("Slice<", Shape::Slice as fn(String) -> Shape), ("PageOf<", Shape::PageOf), ("RowStream<", Shape::Stream)]
    {
        if let Some(e) = bare.strip_prefix(name).and_then(|s| s.strip_suffix('>')) {
            return make(e.trim().to_string());
        }
    }
    if let Some(e) = ok.strip_suffix('?') {
        return Shape::Optional(e.trim().to_string());
    }
    match ok {
        "Int" => Shape::Int,
        "Bool" => Shape::Bool,
        "Unit" | "()" => Shape::Unit,
        _ => Shape::One(ok.to_string()),
    }
}

/// The call that runs `sql` with `params` and gives the method's result.
fn run(shape: &Shape, sql: &str, params: &[String], first: bool, select: bool) -> String {
    let sql = literal(sql);
    let params = format!("[{}]", params.join(", "));
    match shape {
        Shape::List(e) => format!("return Ok(sql.list<{e}>(db, \"{sql}\", {params})?)"),
        Shape::Stream(e) => format!("return sql.stream<{e}>(db, \"{sql}\", {params})"),
        Shape::Slice(_) | Shape::PageOf(_) => "fail(\"not generated\")".to_string(),
        Shape::Optional(e) => format!("return Ok(sql.one<{e}>(db, \"{sql}\", {params}, {first})?)"),
        Shape::One(e) => format!("return Ok(sql.exactlyOne<{e}>(db, \"{sql}\", {params})?)"),
        Shape::Int if select => format!("return Ok(sql.number(db, \"{sql}\", {params})?)"),
        Shape::Int => format!("return Ok(sql.changed(db, \"{sql}\", {params})?)"),
        Shape::Bool => format!("return Ok(sql.exists(db, \"{sql}\", {params})?)"),
        Shape::Unit => format!("sql.changed(db, \"{sql}\", {params})?\n        return Ok(())"),
    }
}

/// A parameter of a method: its name and type, as written.
#[derive(Clone)]
pub(crate) struct Param {
    pub(crate) name: String,
    pub(crate) ty: String,
    pub(crate) text: String,
}

pub(crate) fn params_of(fun: &SyntaxNode) -> Vec<Param> {
    let list = fun.children().filter(|n| n.kind() == PARAM_LIST).flat_map(|l| l.children());
    list.filter(|n| n.kind() == PARAM)
        .filter_map(|p| {
            let name_node = p.children().find(|n| n.kind() == NAME)?;
            let start = usize::from(name_node.text_range().start() - p.text_range().start());
            let text = p.text().to_string()[start..].to_string();
            let ty = p.children().find(is_type).map(|t| t.text().to_string()).unwrap_or_default();
            Some(Param { name: name_node.text().to_string(), ty, text })
        })
        .collect()
}

pub(crate) const OPERATORS: [&str; 24] = [
    "GreaterThanEqual",
    "LessThanEqual",
    "NotContaining",
    "StartingWith",
    "GreaterThan",
    "EndingWith",
    "Containing",
    "IsNotNull",
    "LessThan",
    "NotNull",
    "Between",
    "NotLike",
    "Equals",
    "IsNull",
    "Before",
    "After",
    "NotIn",
    "False",
    "True",
    "Like",
    "Not",
    "Is",
    "In",
    "",
];

/// The SQL and parameters derived from a method's name.
struct Derived {
    sql: String,
    /// The count of the rows it reads, for `PageOf`.
    count: String,
    params: Vec<String>,
    first: bool,
    verb: &'static str,
}

/// The name of `names` closest to `word`, if close enough.
pub(crate) fn closest_field_name(word: &str, names: &[String]) -> Option<String> {
    let w = word.to_lowercase();
    names
        .iter()
        .map(|n| (distance(&w, &n.to_lowercase()), n.clone()))
        .filter(|(d, n)| *d <= n.len().max(2) / 2)
        .min()
        .map(|(_, n)| n)
}

fn closest_field(word: &str, fields: &[Field]) -> Option<String> {
    let w = word.to_lowercase();
    fields
        .iter()
        .map(|f| (distance(&w, &f.name.to_lowercase()), f.name.clone()))
        .filter(|(d, n)| *d <= n.len().max(2) / 2)
        .min()
        .map(|(_, n)| n)
}

fn unknown_field(name: &str, rest: &str, row: &str, fields: &[Field]) -> String {
    // The field asked for runs to the next `And`, `Or` or operator.
    let mut end = rest.len();
    // Past the first character, which may take several bytes (`r²`).
    let skip = rest.chars().next().map_or(0, char::len_utf8);
    for cut in ["And", "Or", "OrderBy"].iter().chain(OPERATORS.iter().filter(|o| !o.is_empty())) {
        if let Some(i) = rest[skip..].find(cut) {
            end = end.min(i + skip);
        }
    }
    let word = &rest[..end];
    let mut lower = word.to_string();
    if let Some(f) = lower.get_mut(0..1) {
        f.make_ascii_lowercase();
    }
    match closest_field(word, fields) {
        Some(s) => format!("`{name}`: `{row}` has no field `{lower}`; did you mean `{s}`?"),
        None => format!("`{name}`: `{row}` has no field `{lower}`"),
    }
}

fn derive(
    name: &str,
    row: &str,
    table: &str,
    fields: &[Field],
    params: &[Param],
    columns: &str,
    scope: &Scope,
    soft: Option<&str>,
) -> Result<Derived, String> {
    let words: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
    let parsed = crate::names::parse(name, &words, || {
        format!(
            "`{name}` is not a query: a method without `@Query` is named for one, as in `findByTitle`; give it `@Query` or rename it"
        )
    });
    let q = match parsed {
        Ok(q) => q,
        Err(crate::names::NameError::Message(m)) => return Err(m),
        Err(crate::names::NameError::UnknownField(here)) => return Err(unknown_field(name, &here, row, fields)),
        Err(crate::names::NameError::NoOperator { field, after }) => {
            return Err(format!("`{name}`: cannot read what follows `{}`: `{after}`", fields[field].name));
        }
    };
    let verb = &q.verb;
    let (distinct, limit, first) = (q.distinct, q.limit, q.first());
    let mut wheres = String::new();
    let mut bound: Vec<String> = Vec::new();
    let mut next = 0usize;
    let mut take = |n: usize, field: &Field, op: &str| -> Result<Vec<&Param>, String> {
        let mut out = Vec::new();
        for _ in 0..n {
            let Some(p) = params.get(next) else {
                return Err(format!(
                    "`{name}`: `{op}` on `{}` needs a parameter, and there are {} only",
                    field.name,
                    params.len()
                ));
            };
            next += 1;
            out.push(p);
        }
        Ok(out)
    };
    for c in &q.conds {
        match c.join {
            Some(crate::names::Join::And) => wheres.push_str(" and "),
            Some(crate::names::Join::Or) => wheres.push_str(" or "),
            None => {}
        }
        let field = &fields[c.field];
        let op = &c.op;
        let ignore = c.ignore_case;
        let col = if ignore { format!("lower({})", field.name) } else { field.name.clone() };
        let ph = if ignore { "lower(?)" } else { "?" };
        let base = field.ty.trim_end_matches('?').trim();
        let first_bound = bound.len();
        let check = |p: &Param, want: &str| -> Result<(), String> {
            if p.ty.trim_end_matches('?').trim() != want {
                return Err(format!(
                    "`{name}`: the parameter `{}` has the type `{}`, and `{op}` on `{}` takes a `{want}`",
                    p.name,
                    p.ty,
                    field.name,
                    op = if op.is_empty() { "=" } else { op }
                ));
            }
            Ok(())
        };
        let cond = match *op {
            "" | "Is" | "Equals" | "Not" | "LessThan" | "LessThanEqual" | "GreaterThan" | "GreaterThanEqual"
            | "Before" | "After" => {
                let p = take(1, field, op)?[0];
                check(p, base)?;
                bound.push(format!("sql.toValue({})", p.name));
                let sym = match *op {
                    "Not" => "<>",
                    "LessThan" | "Before" => "<",
                    "LessThanEqual" => "<=",
                    "GreaterThan" | "After" => ">",
                    "GreaterThanEqual" => ">=",
                    _ => "=",
                };
                format!("{col} {sym} {ph}")
            }
            "Between" => {
                let ps = take(2, field, op)?;
                for p in &ps {
                    check(p, base)?;
                    bound.push(format!("sql.toValue({})", p.name));
                }
                format!("{col} between {ph} and {ph}")
            }
            "In" | "NotIn" => {
                let p = take(1, field, op)?[0];
                let elem = p.ty.trim().strip_prefix("List<").or_else(|| p.ty.trim().strip_prefix("Set<"));
                if elem.and_then(|e| e.strip_suffix('>')).map(str::trim) != Some(base) {
                    return Err(format!(
                        "`{name}`: the parameter `{}` of `{op}` has the type `List<{base}>`, not `{}`",
                        p.name, p.ty
                    ));
                }
                bound.push(format!("sql.toValue({})", p.name));
                if *op == "In" { format!("{col} in (?)") } else { format!("not ({col} in (?))") }
            }
            "Like" | "NotLike" => {
                let p = take(1, field, op)?[0];
                check(p, "String")?;
                bound.push(format!("sql.toValue({})", p.name));
                if *op == "Like" { format!("{col} like {ph}") } else { format!("not ({col} like {ph})") }
            }
            "StartingWith" | "EndingWith" | "Containing" | "NotContaining" => {
                let p = take(1, field, op)?[0];
                check(p, "String")?;
                let (b, a) = match *op {
                    "StartingWith" => (false, true),
                    "EndingWith" => (true, false),
                    _ => (true, true),
                };
                bound.push(format!("sql.pattern({}, {b}, {a})", p.name));
                let like = format!("{col} like {ph} escape '\\'");
                if *op == "NotContaining" { format!("not ({like})") } else { like }
            }
            "IsNull" => format!("{} is null", field.name),
            "IsNotNull" | "NotNull" => format!("{} is not null", field.name),
            "True" | "False" => {
                if base != "Bool" {
                    return Err(format!(
                        "`{name}`: `{op}` is for a `Bool` field, and `{}` is a `{}`",
                        field.name, field.ty
                    ));
                }
                format!("{} = {}", field.name, op.to_lowercase())
            }
            _ => unreachable!(),
        };
        if !field.sealed.is_empty() && !matches!(*op, "IsNull" | "IsNotNull" | "NotNull") {
            if field.sealed == "random" {
                return Err(format!(
                    "`{name}`: `{}` is `@Encrypted` with a random nonce, so no query can compare it: make it `@Encrypted(deterministic = true)`",
                    field.name
                ));
            }
            if ignore || !matches!(*op, "" | "Is" | "Equals" | "Not" | "In" | "NotIn") {
                return Err(format!(
                    "`{name}`: `{}` is `@Encrypted`, so a query compares it for equality only (`Is`, `Not`, `In`), not with `{}`",
                    field.name,
                    if ignore { "IgnoreCase" } else { op }
                ));
            }
            for b in &mut bound[first_bound..] {
                *b = format!("sql.sealed({b}, true)");
            }
        }
        wheres.push_str(&cond);
    }
    if next != params.len() {
        return Err(format!("`{name}`: its name takes {next} parameter(s), and it has {}", params.len()));
    }
    let orders: Vec<String> = q
        .order
        .iter()
        .map(|(f, desc)| if *desc { format!("{} desc", fields[*f].name) } else { fields[*f].name.clone() })
        .collect();
    // The conditions of the type's scope (24.6) go after the name's.
    let deleting = *verb == "delete";
    let extra = scope.conds(!deleting || soft.is_some());
    let mut conds: Vec<String> = Vec::new();
    if !wheres.is_empty() {
        conds.push(if !extra.is_empty() && wheres.contains(" or ") { format!("({wheres})") } else { wheres.clone() });
    }
    conds.extend(extra.iter().cloned());
    bound.extend(scope.args());
    let filter = if conds.is_empty() { String::new() } else { format!(" where {}", conds.join(" and ")) };
    let order_sql = if orders.is_empty() { String::new() } else { format!(" order by {}", orders.join(", ")) };
    let limit_sql = limit.map(|n| format!(" limit {n}")).unwrap_or_default();
    let sql = match *verb {
        "count" => format!("select count(*) from {table}{filter}"),
        "exists" => format!("select {columns} from {table}{filter} limit 1"),
        "delete" => match soft {
            Some(d) => {
                bound.insert(0, "sql.toValue(db.now())".to_string());
                format!("update {table} set {d} = ?{filter}")
            }
            None => format!("delete from {table}{filter}"),
        },
        _ => format!(
            "select {}{columns} from {table}{filter}{order_sql}{limit_sql}",
            if distinct { "distinct " } else { "" }
        ),
    };
    let count = format!("select count(*) from {table}{filter}");
    Ok(Derived { sql, count, params: bound, first, verb })
}

/// Where the SQL of the annotation `q` writes the table or the column a
/// problem of the schema names first (`... has no column `x``): the error
/// is shown on that word, in the query. `None` when it is not found as a
/// whole word, and the error stays on the method.
fn named_in(q: &SyntaxNode, problem: &str) -> Option<TextRange> {
    let word = problem.split("column `").nth(1).or_else(|| problem.split("the table `").nth(1))?.split('`').next()?;
    let lit = q.descendants().find(|n| n.kind() == STRING_LIT)?;
    let text = lit.text().to_string();
    let part = |c: char| c.is_alphanumeric() || c == '_';
    let mut from = 0;
    while let Some(k) = text[from..].find(word) {
        let (a, b) = (from + k, from + k + word.len());
        if !text[..a].chars().next_back().is_some_and(part) && !text[b..].chars().next().is_some_and(part) {
            let start = lit.text_range().start() + TextSize::from(a as u32);
            return Some(TextRange::at(start, TextSize::from(word.len() as u32)));
        }
        from = b;
    }
    None
}

/// `:name` parameters of an `@Query` turned into `?`, with the names in
/// order; the text is left alone inside quotes.
fn named_params(sql: &str) -> (String, Vec<String>, usize) {
    let mut out = String::new();
    let mut names = Vec::new();
    let mut marks = 0;
    let mut quoted = false;
    let cs: Vec<char> = sql.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c == '\'' {
            quoted = !quoted;
        }
        if !quoted && c == ':' && cs.get(i + 1).is_some_and(|n| n.is_alphabetic() || *n == '_') {
            let mut j = i + 1;
            while j < cs.len() && (cs[j].is_alphanumeric() || cs[j] == '_') {
                j += 1;
            }
            names.push(cs[i + 1..j].iter().collect());
            out.push('?');
            i = j;
            continue;
        }
        if !quoted && c == '?' {
            marks += 1;
        }
        out.push(c);
        i += 1;
    }
    (out, names, marks)
}

/// The methods a repository trait gets from `Crud<T, K>`, as the text of
/// a trait.
fn crud_signatures(row: &str, key: &str, soft: bool, history: bool) -> String {
    let mut soft = if soft {
        format!(
            "    fun restore(id: {key}): Result<Bool>\n    fun purge(id: {key}): Result<Bool>\n    fun allDeleted(): Result<List<{row}>>\n"
        )
    } else {
        String::new()
    };
    if history {
        soft.push_str(&format!(
            "    fun history(id: {key}): Result<List<sql.Version<{row}>>>\n    fun asOf(time: sql.Instant): sql.Query<{row}>\n"
        ));
    }
    format!(
        "trait Inherited {{\n    fun find(id: {key}): Result<{row}?>\n    fun get(id: {key}): Result<{row}>\n    fun all(): Result<List<{row}>>\n    fun insert(x: {row}): Result<{row}>\n    fun update(x: {row}): Result<Unit>\n    fun save(x: {row}): Result<{row}>\n    fun delete(id: {key}): Result<Bool>\n    fun remove(x: {row}): Result<Bool>\n{soft}    fun count(): Result<Int>\n    fun exists(id: {key}): Result<Bool>\n    fun insertAll(xs: List<{row}>): Result<List<{row}>>\n    fun deleteAll(ids: List<{key}>): Result<Int>\n    fun load(x: {row}, path: String): Result<{row}>\n    fun query(): sql.Query<{row}>\n}}\n"
    )
}

/// The parent a repository trait names: whether it is `Crud`, its row type
/// and its key, as written.
pub(crate) fn parent_of(decl: &SyntaxNode) -> Option<(bool, String, String)> {
    let mut found = None;
    for parent in decl.children().filter(|n| n.kind() == PARENTS).flat_map(|p| p.children()) {
        let Some(path) = parent.descendants().find(|n| n.kind() == PATH) else { continue };
        let last = path.children().filter(|n| n.kind() == NAME_REF).last().map(|n| n.text().to_string());
        let kind = match last.as_deref() {
            Some("Crud") | Some("Paging") => true,
            Some("Repository") => false,
            _ => continue,
        };
        let args: Vec<String> = parent
            .descendants()
            .find(|n| n.kind() == TYPE_ARGS)
            .map(|a| a.children().filter(is_type).map(|t| t.text().to_string()).collect())
            .unwrap_or_default();
        if args.len() == 2 {
            found = Some((kind, args[0].clone(), args[1].clone()));
        }
    }
    found
}

/// Whether a repository trait extends `Paging`.
fn is_paging(decl: &SyntaxNode) -> bool {
    decl.children()
        .filter(|n| n.kind() == PARENTS)
        .flat_map(|p| p.descendants())
        .any(|n| n.kind() == NAME_REF && n.text() == "Paging")
}

/// What the `@Repository` traits of a file are given: a class each, and
/// the members their parent adds.
pub(crate) struct Generated {
    pub classes: String,
    /// The trait, and the members of its parent as the text of a trait.
    pub inherited: Vec<(String, String)>,
}

/// The text of the class for each `@Repository` trait of `parse`, and the
/// errors found.
pub(crate) fn repository_classes(parse: &Parse, files: &[Parse], errors: &mut Vec<(TextRange, String)>) -> Generated {
    let mut out = String::new();
    let mut inherited = Vec::new();
    for decl in parse.tree().decls().filter(|d| d.kind() == TRAIT_DECL) {
        if annotation_named(&decl, "Repository").is_none() {
            continue;
        }
        let Some(name) = name_of(&decl) else { continue };
        if let Some((row, key)) = crate::docrepo::parent(&decl) {
            inherited.push((name.clone(), crate::docrepo::signatures(&row, &key)));
            let at = decl.children().find(|n| n.kind() == NAME).map(|n| n.text_range()).unwrap_or(decl.text_range());
            if is_owned(files, &row) {
                errors.push((
                    at,
                    format!("the repository `{name}`: `{row}` is `@Owned`, which only the repositories of `sql` check"),
                ));
            }
            match crate::docrepo::repository(&decl, &name, &row, &key, parse, files, errors) {
                Ok(text) => out.push_str(&text),
                Err(message) => errors.push((at, format!("the repository `{name}`: {message}"))),
            }
            continue;
        }
        match parent_of(&decl) {
            Some((true, row, key)) if row_type(files, &row).is_some() => {
                let soft = row_type(files, &row).is_some_and(|t| t.soft);
                let history = row_type(files, &row).is_some_and(|t| t.history);
                let mut sigs = crud_signatures(&row, &key, soft, history);
                if let Some(n) =
                    row_type(files, &row).and_then(|t| t.role("NaturalId").map(|f| f.ty.trim().to_string()))
                {
                    sigs = sigs.replacen(
                        "}\n",
                        &format!("    fun findByNaturalId(v: {n}): Result<{row}?>\n    fun getByNaturalId(v: {n}): Result<{row}>\n}}\n"),
                        1,
                    );
                }
                if is_paging(&decl) {
                    sigs = sigs.replacen("}\n", &format!("    fun page(page: sql.Page): Result<sql.PageOf<{row}>>\n    fun pageSorted(page: sql.Page, sort: sql.Sort): Result<sql.PageOf<{row}>>\n    fun allSorted(sort: sql.Sort): Result<List<{row}>>\n}}\n"), 1);
                }
                inherited.push((name.clone(), sigs))
            }
            // A row type that no file declares is reported below, once.
            Some((_, row, _)) => {
                let title = if row_type(files, &row).is_some() { "Inherited" } else { "Unknown" };
                inherited.push((name.clone(), format!("trait {title} {{\n}}\n")))
            }
            None => {}
        }
        let at = decl.children().find(|n| n.kind() == NAME).map(|n| n.text_range()).unwrap_or(decl.text_range());
        match repository(&decl, &name, parse, files, errors) {
            Ok(text) => out.push_str(&text),
            Err(message) => errors.push((at, format!("the repository `{name}`: {message}"))),
        }
    }
    Generated { classes: out, inherited }
}

fn repository(
    decl: &SyntaxNode,
    name: &str,
    parse: &Parse,
    files: &[Parse],
    errors: &mut Vec<(TextRange, String)>,
) -> Result<String, String> {
    let text = parse.syntax().text().to_string();
    if !text.lines().any(|l| {
        let l = crate::packages::plain_import(l.trim());
        l == "import sql" || l.starts_with("import sql.") || l.starts_with("import sql ")
    }) {
        return Err("import `sql`, whose functions its generated code calls".into());
    }
    let (crud, row, key) = parent_of(decl)
        .ok_or("a repository extends `sql.Crud<T, K>` or `sql.Repository<T, K>`, which name its row type and key")?;
    let rt =
        row_type(files, &row).ok_or_else(|| format!("its row type `{row}` is not a value or class of this program"))?;
    let table = rt.table.clone().ok_or_else(|| format!("its row type `{row}` has no `@Table(\"name\")`"))?;
    let columns: Vec<String> = rt.fields.iter().map(|f| f.name.clone()).collect();
    let cols = columns.join(", ");
    let id = rt.fields.iter().position(|f| f.id);
    let mut methods: Vec<String> = Vec::new();
    check_relations(&row, &rt, files)?;
    check_owner(&row, &rt)?;
    if let Some(c) = &rt.composite {
        if rt.fields.iter().any(|f| f.generated) {
            return Err(format!(
                "the composite key `{c}` of `{row}` cannot be generated: the program gives its fields"
            ));
        }
        if rt.cached.is_some() {
            return Err(format!("`{row}` has the composite key `{c}`, which `@CachedRows` does not cache by yet"));
        }
    }
    // With migrations, the row type is checked against its table.
    let schema = match crate::schema::current() {
        Some(Ok(s)) => Some(s),
        Some(Err(m)) => return Err(format!("its schema cannot be read: {m}")),
        None => None,
    };
    if let Some(s) = &schema {
        let Some(t) = s.table(&table) else {
            let known: Vec<&str> = s.tables.iter().map(|t| t.name.as_str()).collect();
            return Err(match crate::check::closest(&table, known.iter().copied()) {
                Some(c) => {
                    format!("`{row}` is mapped to the table `{table}`, which no migration creates; did you mean `{c}`?")
                }
                None => format!("`{row}` is mapped to the table `{table}`, which no migration creates"),
            });
        };
        for r in rt.rels.iter().filter(|r| r.kind == "ManyToMany") {
            let Some(link) = s.table(&r.through) else {
                return Err(format!(
                    "the relation `{}` of `{row}` is through the table `{}`, which no migration creates",
                    r.field, r.through
                ));
            };
            for c in [&r.by, &r.to] {
                if !link.columns.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                    return Err(format!(
                        "the relation `{}` of `{row}` reads the column `{c}` of `{}`, which has not (its columns, from {}: {})",
                        r.field,
                        r.through,
                        link.from,
                        link.columns.join(", ")
                    ));
                }
            }
        }
        for f in &rt.fields {
            if !t.columns.iter().any(|c| c.eq_ignore_ascii_case(&f.name)) {
                return Err(format!(
                    "`{row}` has a field `{}`, which the table `{table}` has not (its columns, from {}: {})",
                    f.name,
                    t.from,
                    t.columns.join(", ")
                ));
            }
        }
        // The condition of `@Filter` is SQL on this table: every column it
        // names must be one of the table's.
        if let Some((_, c)) = &rt.filter
            && let Some(m) = crate::schema::check_query(&format!("select * from {table} where {c}"), s).first()
        {
            return Err(format!("the condition of `@Filter` on `{row}`, `{c}`: {m}"));
        }
    }
    let mut loaders = Loaders::default();
    let owner = rt.owner.is_some();
    if crud {
        let k = id.ok_or_else(|| format!("`Crud` needs the key of `{row}`: mark one field `@Id`"))?;
        check_roles(&row, &rt)?;
        methods.push(crud_methods(&row, &key, &table, &rt, k, !owned_of(&rt).is_empty()));
        let mut seen = Vec::new();
        owned_functions(&row, &rt, files, (owner, rt.role("TenantId").is_some()), &mut methods, &mut seen)?;
        let scope = Scope::of(&rt);
        let (whr, list) = (scope.whr(true), scope.list());
        if is_paging(decl) {
            let idc = &rt.key().order();
            methods.push(format!(
                r#"    pub fun page(page: sql.Page): Result<sql.PageOf<{row}>> {{
        return Ok(sql.pageOf<{row}>(db, "select {cols} from {table}{whr} order by {idc}", "select count(*) from {table}{whr}", [{list}], page)?)
    }}

    pub fun pageSorted(page: sql.Page, sort: sql.Sort): Result<sql.PageOf<{row}>> {{
        let text = sql.sorted<{row}>("select {cols} from {table}{whr} order by {idc}", sort)?
        return Ok(sql.pageOf<{row}>(db, text, "select count(*) from {table}{whr}", [{list}], page)?)
    }}

    pub fun allSorted(sort: sql.Sort): Result<List<{row}>> {{
        let text = sql.sorted<{row}>("select {cols} from {table}{whr} order by {idc}", sort)?
        return Ok(sql.list<{row}>(db, text, [{list}])?)
    }}
"#
            ));
        }
        // `load(x, path)`: each relation, and theirs, however deep.
        let known = loaders.paths(&row, &rt, files)?;
        let (one, all) = match &known {
            Some(f) => (
                format!(
                    "        if __knows(path) {{\n            let all = {f}([x], path.split(\".\"), 0)?\n            return Ok(all[0])\n        }}\n"
                ),
                format!(
                    "        if __knows(path) {{\n            return Ok({f}(xs, path.split(\".\"), 0)?)\n        }}\n"
                ),
            ),
            None => Default::default(),
        };
        methods.push(format!(
            "    pub fun load(x: {row}, path: String): Result<{row}> {{\n{one}        return Err(sql.DbError(sql.DbErrorKind.Mapping, \"`{row}` has no relation `$path`\"))\n    }}\n"
        ));
        methods.push(format!(
            "    fun __loadAll(xs: List<{row}>, path: String): Result<List<{row}>> {{\n{all}        return Err(sql.DbError(sql.DbErrorKind.Mapping, \"`{row}` has no relation `$path`\"))\n    }}\n\n    pub fun query(): sql.Query<{row}> = sql.Query(db, \"{table}\", \"{cols}\", {{ rows -> sql.decodeAll<{row}>(rows) }}, {{ xs, path -> __loadAll(xs, path) }}{})\n",
            query_args(&rt)
        ));
    }
    let body = decl.children().find(|n| n.kind() == BODY);
    // A method in error gets a body that is never run, so that the class
    // compiles and the error stands alone.
    let stub = |sig: &str| format!("{sig} {{\n        fail(\"not generated\")\n    }}\n");
    for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
        let Some(fname) = name_of(&fun) else { continue };
        let at = fun.children().find(|n| n.kind() == NAME).map(|n| n.text_range()).unwrap_or(fun.text_range());
        if fun.children().any(|n| n.kind() == FUN_BODY) {
            continue;
        }
        let ret = fun.children().find(|n| n.kind() == RET_TYPE).map(|r| r.text().to_string()).unwrap_or_default();
        let ret = ret.trim().trim_start_matches(':').trim().to_string();
        let mut ps = params_of(&fun);
        ps.iter_mut().for_each(|p| p.ty = crate::conds::unaliased(files, &p.ty));
        let sig =
            format!("    pub fun {fname}({}): {ret}", ps.iter().map(|p| p.text.clone()).collect::<Vec<_>>().join(", "));
        macro_rules! fail {
            ($e:expr) => {{
                errors.push($e);
                methods.push(stub(&sig));
                continue;
            }};
        }
        let streamed = matches!(shape(&ret), Shape::Stream(_));
        let ok = match result_ok(&ret) {
            Some(ok) => ok,
            None if streamed => ret.clone(),
            None => fail!((at, format!("`{fname}` returns a `Result`, since a query can fail"))),
        };
        if streamed && owner {
            fail!((
                at,
                format!(
                    "`{fname}`: the rows of `{row}` are `@Owned`, which a stream does not check: return a `Result` of a list or a page"
                )
            ));
        }
        let sh = shape(&ok);
        let made = if let Some(q) = annotation_named(&fun, "Query") {
            if matches!(sh, Shape::Slice(_) | Shape::PageOf(_)) {
                fail!((at, format!("`{fname}`: an `@Query` method pages with `limit` and `offset` in its SQL")));
            }
            let Some(sql) = annotation_string(&q) else {
                fail!((at, format!("`{fname}`: `@Query` is given its SQL")));
            };
            let (sql, names, marks) = named_params(&sql);
            let bound: Vec<String> = if names.is_empty() {
                if marks != ps.len() {
                    fail!((at, format!("`{fname}`: its query has {marks} `?` for {} parameter(s)", ps.len())));
                }
                ps.iter().map(|p| format!("sql.toValue({})", p.name)).collect()
            } else {
                if marks > 0 {
                    fail!((at, format!("`{fname}`: its query mixes `?` and `:name` parameters")));
                }
                let mut b = Vec::new();
                let mut bad = None;
                for n in &names {
                    if ps.iter().any(|p| &p.name == n) {
                        b.push(format!("sql.toValue({n})"));
                    } else {
                        bad = Some(n.clone());
                    }
                }
                if let Some(n) = bad {
                    fail!((at, format!("`{fname}`: its query names `:{n}`, which is not one of its parameters")));
                }
                b
            };
            if let Some(s) = &schema {
                for m in crate::schema::check_query(&unescape(&sql), s) {
                    errors.push((named_in(&q, &m).unwrap_or(at), format!("`{fname}`: {m}")));
                }
            }
            let select = sql.trim_start().to_lowercase().starts_with("select");
            run(&sh, &unescape(&sql), &bound, false, select)
        } else {
            let proj = match &sh {
                Shape::List(e)
                | Shape::Optional(e)
                | Shape::One(e)
                | Shape::Slice(e)
                | Shape::PageOf(e)
                | Shape::Stream(e)
                    if *e != row =>
                {
                    let Some(p) = row_type(files, e) else {
                        fail!((at, format!("`{fname}`: `{e}` is not a value or class of this program")));
                    };
                    let mut cs = Vec::new();
                    for f in &p.fields {
                        if !rt.fields.iter().any(|r| r.name == f.name) {
                            errors.push((
                                at,
                                format!(
                                    "`{fname}`: the projection `{e}` has a field `{}`, which `{row}` has not",
                                    f.name
                                ),
                            ));
                        }
                        cs.push(f.name.clone());
                    }
                    cs.join(", ")
                }
                _ => cols.clone(),
            };
            // A trailing `sort: Sort`, and before it a `page: Page`, are
            // not conditions.
            let typed = |p: &Param, n: &str| p.ty.trim() == n || p.ty.trim() == format!("sql.{n}");
            let mut qps = ps.clone();
            let sort = if qps.last().is_some_and(|p| typed(p, "Sort")) { qps.pop() } else { None };
            let page = if qps.last().is_some_and(|p| typed(p, "Page")) { qps.pop() } else { None };
            let soft = rt.role("DeletedAt").filter(|_| rt.soft).map(|f| f.name.as_str());
            match derive(&fname, &row, &table, &rt.fields, &qps, &proj, &Scope::of(&rt), soft) {
                Ok(d) => {
                    let fits = matches!(
                        (d.verb, &sh),
                        ("count", Shape::Int)
                            | ("exists", Shape::Bool)
                            | ("delete", Shape::Int | Shape::Unit)
                            | ("find", Shape::List(_) | Shape::Optional(_) | Shape::Slice(_) | Shape::PageOf(_))
                            | ("get", Shape::One(_) | Shape::List(_))
                            | ("stream", Shape::Stream(_))
                    );
                    if !fits {
                        let want = match d.verb {
                            "count" => "`Result<Int>`",
                            "exists" => "`Result<Bool>`",
                            "delete" => "`Result<Int>` or `Result<Unit>`",
                            "get" => &format!("`Result<{row}>`"),
                            "stream" => &format!("`sql.RowStream<{row}>`"),
                            _ => &format!("`Result<{row}?>` or `Result<List<{row}>>`"),
                        };
                        fail!((at, format!("`{fname}`: a `{}` query returns {want}, not `{ret}`", d.verb)));
                    }
                    let paged = matches!(sh, Shape::Slice(_) | Shape::PageOf(_));
                    if paged != page.is_some() {
                        fail!((
                            at,
                            if paged {
                                format!(
                                    "`{fname}`: a `Slice` or `PageOf` is read with a trailing `page: Page` parameter"
                                )
                            } else {
                                format!(
                                    "`{fname}`: a `Page` parameter is for a result of `Slice<{row}>` or `PageOf<{row}>`"
                                )
                            }
                        ));
                    }
                    if paged && d.first {
                        fail!((at, format!("`{fname}`: a page is not also limited by `First` or `Top`")));
                    }
                    if sort.is_some() && !matches!(sh, Shape::List(_) | Shape::Slice(_) | Shape::PageOf(_)) {
                        fail!((at, format!("`{fname}`: a `Sort` parameter is for a list or a page of rows")));
                    }
                    let elem = match &sh {
                        Shape::List(e) | Shape::Slice(e) | Shape::PageOf(e) => e.clone(),
                        _ => row.clone(),
                    };
                    let params = format!("[{}]", d.params.join(", "));
                    let text = match &sort {
                        Some(s) => {
                            format!("let text = sql.sorted<{row}>(\"{}\", {})?\n        ", literal(&d.sql), s.name)
                        }
                        None => format!("let text = \"{}\"\n        ", literal(&d.sql)),
                    };
                    let pg = page.as_ref().map(|p| p.name.clone()).unwrap_or_default();
                    match &sh {
                        Shape::Slice(_) => format!("{text}return Ok(sql.slice<{elem}>(db, text, {params}, {pg})?)"),
                        Shape::PageOf(_) => format!(
                            "{text}return Ok(sql.pageOf<{elem}>(db, text, \"{}\", {params}, {pg})?)",
                            literal(&d.count)
                        ),
                        Shape::List(_) if sort.is_some() => {
                            format!("{text}return Ok(sql.list<{elem}>(db, text, {params})?)")
                        }
                        _ => run(&sh, &d.sql, &d.params, d.first, !matches!(d.verb, "delete")),
                    }
                }
                Err(message) => {
                    fail!((at, message));
                }
            }
        };
        let made = match annotation_named(&fun, "Load") {
            Some(a) => {
                let paths = arg_strings(&a);
                let loader = match loaders.node(&row, &paths, files) {
                    Ok(f) => f,
                    Err(m) => fail!((at, format!("`{fname}`: {m}"))),
                };
                let Some(expr) = made.strip_prefix("return Ok(").and_then(|m| m.strip_suffix(')')) else {
                    fail!((at, format!("`{fname}`: `@Load` is for a query that returns `{row}` rows")));
                };
                match &sh {
                    Shape::List(e) if *e == row => format!("let found = {expr}\n        return Ok({loader}(found)?)"),
                    Shape::Optional(e) if *e == row => format!(
                        "let found = {expr}\n        if found == null {{\n            return Ok(null)\n        }}\n        let one: {row} = found\n        let all = {loader}([one])?\n        return Ok(all[0])"
                    ),
                    Shape::One(e) if *e == row => {
                        format!("let one = {expr}\n        let all = {loader}([one])?\n        return Ok(all[0])")
                    }
                    _ => fail!((at, format!("`{fname}`: `@Load` is for a query that returns `{row}` rows"))),
                }
            }
            None => made,
        };
        // The SQL of an `@Query` is the program's: nothing says that it
        // keeps to the caller's rows, so it runs as the system only.
        let guard = if owner && annotation_named(&fun, "Query").is_some() {
            format!("security.__everyRow(\"{name}.{fname}\")?\n        ")
        } else {
            String::new()
        };
        methods.push(format!("{sig} {{\n        {guard}{made}\n    }}\n"));
    }
    methods.extend(loaders.functions);
    // `@History` and `@CachedRows` are kept by the database, which learns
    // of them when the repository is made.
    let mut kept = String::new();
    if let Some(k) = id.filter(|_| crud) {
        let idc = &rt.fields[k].name;
        if rt.history {
            kept.push_str(&format!("    let __history = db.keepHistory(\"{table}\", \"{idc}\")\n"));
        }
        if let Some((args, _)) = &rt.filter {
            kept.push_str(&format!("    let __filter = db.keepFilter(\"{table}\", {args})\n"));
        }
        if let Some(args) = &rt.cached {
            let more = if args.is_empty() { String::new() } else { format!(", {args}") };
            kept.push_str(&format!("    let __cached = db.cacheRows(\"{table}\", \"{idc}\"{more})\n"));
        }
        if !kept.is_empty() {
            kept.push('\n');
        }
    }
    let class = format!(
        "\n// Generated for `@Repository` on `{name}` (chapter 24.6).\npub class {name}Impl(pub db: sql.Database) : {name} {{\n{kept}{}}}\n",
        methods.join("\n")
    );
    if class.contains("security.__")
        && !text.lines().any(|l| crate::packages::plain_import(l.trim()) == "import security")
    {
        return Err("it reads `@Owned` rows, so write `import dovy.security` too, which says who the caller is".into());
    }
    Ok(class.replace(OWNED_FROM, "${security.__owned(\"").replace(OWNED_TO, "\")}"))
}

/// Around the column of an `@Owned` condition in the SQL of a generated
/// method, until the method is written: the condition is chosen when it
/// runs, since `security.asSystem` lifts it.
const OWNED_FROM: &str = "\u{1}";
const OWNED_TO: &str = "\u{2}";

/// The condition that a row of `f`'s type is the caller's.
fn owned_cond(f: &Field) -> String {
    format!("{OWNED_FROM}{}{OWNED_TO}", f.name)
}

/// The parameter of that condition.
fn owned_param(f: &Field) -> String {
    let number = f.ty.trim().trim_end_matches('?') == "Int";
    format!("sql.toValue(security.{}()?)", if number { "__ownerNumber" } else { "__ownerText" })
}

/// The use of `@Owned` on a type, under whatever name its package has in
/// the file: one written `@security.Owned` must not go unseen.
fn owned_annotation(decl: &SyntaxNode) -> Option<SyntaxNode> {
    decl.children().filter(|n| n.kind() == ANNOTATION).find(|a| {
        a.children()
            .find(|n| n.kind() == PATH)
            .is_some_and(|p| p.text().to_string().rsplit('.').next().map(str::trim) == Some("Owned"))
    })
}

/// Whether the type `row` is `@Owned`.
fn is_owned(files: &[Parse], row: &str) -> bool {
    files.iter().any(|p| {
        p.tree().decls().any(|d| {
            matches!(d.kind(), VALUE_DECL | CLASS_DECL)
                && name_of(&d).as_deref() == Some(row)
                && owned_annotation(&d).is_some()
        })
    })
}

/// Check what `@Owned` names.
fn check_owner(row: &str, rt: &RowType) -> Result<(), String> {
    let Some(by) = &rt.owner else { return Ok(()) };
    let Some(f) = rt.owned_by() else {
        return Err(format!("`@Owned(by = \"{by}\")` of `{row}` names no field of it"));
    };
    if !matches!(f.ty.trim().trim_end_matches('?'), "String" | "Int") {
        return Err(format!(
            "`@Owned(by = \"{by}\")` of `{row}` names a `{}`: an owner is a `String` or an `Int`, compared with the caller's id",
            f.ty.trim()
        ));
    }
    if !f.sealed.is_empty() {
        return Err(format!("`@Owned(by = \"{by}\")` of `{row}` names an `@Encrypted` field, which no query compares"));
    }
    if rt.cached.is_some() {
        return Err(format!("`{row}` is `@Owned`, and `@CachedRows` would give its rows to anyone: keep one of them"));
    }
    Ok(())
}

/// Check what `@Version`, the roles of fields (`@CreatedAt`...), `@SoftDelete`
/// and the hooks of a row type ask of it (24.6).
fn check_roles(row: &str, rt: &RowType) -> Result<(), String> {
    let versions: Vec<&Field> = rt.fields.iter().filter(|f| f.version).collect();
    if versions.len() > 1 {
        return Err(format!(
            "`{row}` has two `@Version` fields, `{}` and `{}`: a row has one version",
            versions[0].path, versions[1].path
        ));
    }
    if let Some(v) = versions.first() {
        if v.path.contains('.') {
            return Err(format!(
                "the `@Version` field `{}` of `{row}` is inside an `@Embedded` value: put it on the row",
                v.path
            ));
        }
        if v.id {
            return Err(format!(
                "the `@Version` field `{}` of `{row}` is its key: a version is a field of its own",
                v.path
            ));
        }
        if v.ty.trim() != "Int" {
            return Err(format!(
                "the `@Version` field `{}` of `{row}` has the type `{}`: a version is an `Int`",
                v.path,
                v.ty.trim()
            ));
        }
    }
    for role in ROLES {
        let with: Vec<&Field> = rt.fields.iter().filter(|f| f.role == role).collect();
        if with.len() > 1 {
            return Err(format!("`{row}` has two `@{role}` fields, `{}` and `{}`", with[0].path, with[1].path));
        }
        let Some(f) = with.first() else { continue };
        if f.path.contains('.') {
            return Err(format!(
                "the `@{role}` field `{}` of `{row}` is inside an `@Embedded` value: put it on the row",
                f.path
            ));
        }
        let ty = f.ty.trim();
        let want = match role {
            "CreatedAt" | "UpdatedAt" => (ty.trim_end_matches('?').trim() != "Instant").then_some("an `Instant`"),
            "CreatedBy" | "UpdatedBy" => {
                (ty.trim_end_matches('?').trim() != "String").then_some("a `String` or `String?`")
            }
            "DeletedAt" => (ty != "Instant?").then_some("an `Instant?`, null until the row is deleted"),
            _ => None,
        };
        if let Some(want) = want {
            return Err(format!("the `@{role}` field `{}` of `{row}` has the type `{ty}`: it is {want}", f.path));
        }
        if f.id {
            return Err(format!("the `@{role}` field `{}` of `{row}` is its key", f.path));
        }
    }
    match (rt.soft, rt.role("DeletedAt")) {
        (true, None) => {
            return Err(format!(
                "`{row}` is `@SoftDelete`, so a field says when a row was deleted: add `@DeletedAt deletedAt: Instant? = null`"
            ));
        }
        (false, Some(f)) => {
            return Err(format!("the `@DeletedAt` field `{}` of `{row}` is for a type marked `@SoftDelete`", f.path));
        }
        _ => {}
    }
    Ok(())
}

/// The conditions a repository adds to the SQL it writes for a row type
/// (24.6): reads skip soft-deleted rows and keep to the tenant in
/// context; writes keep to the tenant.
struct Scope {
    read: Vec<String>,
    write: Vec<String>,
    tenant: bool,
    /// The parameter of the condition `@Owned` adds.
    owner: Option<String>,
}

impl Scope {
    fn of(rt: &RowType) -> Scope {
        let mut read = Vec::new();
        let mut write = Vec::new();
        if let Some(d) = rt.role("DeletedAt").filter(|_| rt.soft) {
            read.push(format!("{} is null", d.name));
        }
        let tenant = rt.role("TenantId");
        if let Some(t) = tenant {
            read.push(format!("{} = ?", t.name));
            write.push(format!("{} = ?", t.name));
        }
        let owner = rt.owned_by();
        if let Some(f) = owner {
            read.push(owned_cond(f));
            write.push(owned_cond(f));
        }
        // A named filter goes in every read as written, in parentheses:
        // `db.without(name)` finds it there to turn it off.
        if let Some((_, c)) = &rt.filter {
            read.push(format!("({})", c.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$")));
        }
        Scope { read, write, tenant: tenant.is_some(), owner: owner.map(owned_param) }
    }

    fn conds(&self, read: bool) -> &[String] {
        if read { &self.read } else { &self.write }
    }

    /// ` and c1 and c2`, after a condition.
    fn and(&self, read: bool) -> String {
        self.conds(read).iter().map(|c| format!(" and {c}")).collect()
    }

    /// ` where c1 and c2`, or nothing.
    fn whr(&self, read: bool) -> String {
        let c = self.conds(read);
        if c.is_empty() { String::new() } else { format!(" where {}", c.join(" and ")) }
    }

    /// The parameters of the conditions, in their order.
    fn args(&self) -> Vec<String> {
        self.tenant.then(|| "db.currentTenant()?".to_string()).into_iter().chain(self.owner.clone()).collect()
    }

    /// The same, each after a comma: they follow another parameter.
    fn params(&self) -> String {
        self.args().iter().map(|a| format!(", {a}")).collect()
    }

    /// The parameters alone.
    fn list(&self) -> String {
        self.args().join(", ")
    }
}

/// The named arguments `query()` gives `sql.Query` for the columns of a
/// row type's roles, after a comma, or nothing.
fn query_args(rt: &RowType) -> String {
    let mut out = String::new();
    if let Some(v) = rt.fields.iter().find(|f| f.version) {
        out.push_str(&format!(", version = \"{}\"", v.name));
    }
    if let Some(u) = rt.role("UpdatedAt") {
        out.push_str(&format!(", stamped = \"{}\"", u.name));
    }
    if let Some(d) = rt.role("DeletedAt").filter(|_| rt.soft) {
        out.push_str(&format!(", softDelete = \"{}\"", d.name));
    }
    if let Some(t) = rt.role("TenantId") {
        out.push_str(&format!(", tenant = \"{}\"", t.name));
    }
    if rt.history {
        out.push_str(&format!(", history = \"{}_history\"", rt.table.as_deref().unwrap_or_default()));
    }
    if let Some(f) = rt.owned_by() {
        out.push_str(&format!(
            ", owned = {{ security.__owned(\"{}\") }}, owner = {{ Ok({}) }}",
            f.name,
            owned_param(f)
        ));
    }
    out
}

/// The bodies of inserting and updating one row `x` of `row` in `table`:
/// the update gives the row as written.
fn write_bodies(row: &str, table: &str, rt: &RowType, k: usize) -> (String, String) {
    let fields = &rt.fields;
    let id = &fields[k].name;
    let key_of = rt.key();
    let cols: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    let all = cols.join(", ");
    let marks = |n: usize| vec!["?"; n].join(", ");
    let has = |role: &str| rt.role(role).is_some();
    let scope = Scope::of(rt);
    // What is read once, before the statement.
    let mut head = Vec::new();
    let stamps = |at: &[&str], by: &[&str], tenant: bool| {
        let mut h = Vec::new();
        if at.iter().any(|r| has(r)) {
            h.push("let now = db.now()".to_string());
        }
        if by.iter().any(|r| has(r)) {
            h.push("let who = db.currentAuditor()".to_string());
        }
        if tenant && scope.tenant {
            h.push("let tenant = db.currentTenant()?".to_string());
        }
        h
    };
    // The value written into column `i` on insert.
    let inserted_value = |i: usize| match fields[i].role {
        "CreatedAt" | "UpdatedAt" => "sql.toValue(now)".to_string(),
        "CreatedBy" | "UpdatedBy" => "sql.toValue(who)".to_string(),
        "TenantId" => "tenant".to_string(),
        _ => format!("v[{i}]"),
    };
    // The row as written: `w` with what the repository wrote into it.
    let written = |roles: &[&str], version: bool| {
        let mut changes = Vec::new();
        for f in fields {
            if version && f.version {
                changes.push(format!("{} = w.{} + 1", f.path, f.path));
            }
            if roles.contains(&f.role) {
                let v = match f.role {
                    "CreatedAt" | "UpdatedAt" => "now".to_string(),
                    "CreatedBy" | "UpdatedBy" => "who".to_string(),
                    _ => format!("sql.fromValue<{}>(tenant, \"{}\")?", f.ty.trim(), f.name),
                };
                changes.push(format!("{} = {v}", f.path));
            }
        }
        if changes.is_empty() { "w".to_string() } else { format!("w.copy({})", changes.join(", ")) }
    };
    head.push(format!("let w = {}", rt.hooked("BeforeInsert")));
    // A row is written for the caller only, and stays the caller's.
    let mine = rt.owned_by().map(|f| format!("security.__mustOwn(w.{}, \"{table}\")?", f.path));
    head.extend(mine.clone());
    head.extend(stamps(&["CreatedAt", "UpdatedAt"], &["CreatedBy", "UpdatedBy"], true));
    head.push("let v = sql.values(w)".to_string());
    let insert_head = head.join("\n        ");
    // What is given back has the relations of `x`: no column holds them, so
    // a row that is read again, or made by a hook, may not have them.
    let related = |given: String, again: bool| {
        if rt.rels.is_empty() || !again {
            return format!("return Ok({given})");
        }
        let args: Vec<String> = rt
            .order
            .iter()
            .map(|f| format!("{f} = {}.{f}", if rt.rels.iter().any(|r| r.field == *f) { "x" } else { "back" }))
            .collect();
        format!("let back = {given}\n        return Ok({row}({}))", args.join(", "))
    };
    let insert = if fields[k].generated {
        let others: Vec<usize> = (0..fields.len()).filter(|i| *i != k).collect();
        format!(
            "{insert_head}\n        let key = sql.inserted(db, \"insert into {table} ({}) values ({})\", [{}], \"{id}\")?\n        {}",
            others.iter().map(|i| cols[*i]).collect::<Vec<_>>().join(", "),
            marks(others.len()),
            others.iter().map(|i| inserted_value(*i)).collect::<Vec<_>>().join(", "),
            related(
                format!(
                    "sql.exactlyOne<{row}>(db, \"select {all} from {table} where {id} = ?\", [sql.SqlValue.Integer(key)])?"
                ),
                true
            )
        )
    } else {
        format!(
            "{insert_head}\n        sql.changed(db, \"insert into {table} ({all}) values ({})\", [{}])?\n        {}",
            marks(fields.len()),
            (0..fields.len()).map(inserted_value).collect::<Vec<_>>().join(", "),
            related(
                written(&["CreatedAt", "UpdatedAt", "CreatedBy", "UpdatedBy", "TenantId"], false),
                rt.hooked("BeforeInsert") != "x"
            )
        )
    };
    // The update writes every column but the key and what only an insert
    // writes; the version goes up by one.
    let mut head = vec![format!("let w = {}", rt.hooked("BeforeUpdate"))];
    head.extend(mine);
    head.extend(stamps(&["UpdatedAt"], &["UpdatedBy"], true));
    head.push("let v = sql.values(w)".to_string());
    let kept: Vec<usize> = (0..fields.len())
        .filter(|i| !key_of.idx.contains(i) && !matches!(fields[*i].role, "CreatedAt" | "CreatedBy" | "TenantId"))
        .collect();
    let sets: Vec<String> = kept.iter().map(|i| format!("{} = ?", cols[*i])).collect();
    let mut vals: Vec<String> = kept
        .iter()
        .map(|i| {
            let f = &fields[*i];
            if f.version {
                format!("sql.SqlValue.Integer(w.{} + 1)", f.path)
            } else if f.role == "UpdatedAt" {
                "sql.toValue(now)".to_string()
            } else if f.role == "UpdatedBy" {
                "sql.toValue(who)".to_string()
            } else {
                format!("v[{i}]")
            }
        })
        .collect();
    vals.push(key_of.values());
    let version = fields.iter().position(|f| f.version);
    let mut cond = key_of.cond();
    if let Some(vk) = version {
        cond.push_str(&format!(" and {} = ?", fields[vk].name));
        vals.push(format!("v[{vk}]"));
    }
    if scope.tenant {
        vals.push("tenant".to_string());
    }
    vals.extend(scope.owner.clone());
    cond.push_str(&scope.and(false));
    let missing = format!(
        "return Err(sql.DbError(sql.DbErrorKind.NotFound, \"no row of `{table}` has the key {}\"))",
        key_of.shown()
    );
    let on_none = match version {
        Some(_) => format!(
            "if sql.exists(db, \"select {id} from {table} where {}{}\", [{}{}{}])? {{\n                return Err(sql.DbError(sql.DbErrorKind.Conflict, \"the row of `{table}` with the key {} was changed since it was read\"))\n            }}\n            {missing}",
            key_of.cond(),
            scope.and(false),
            key_of.values(),
            if scope.tenant { ", tenant" } else { "" },
            scope.owner.iter().map(|o| format!(", {o}")).collect::<String>(),
            key_of.shown()
        ),
        None => missing,
    };
    let update = format!(
        "{}\n        let n = sql.changed(db, \"update {table} set {} where {cond}\", [{}])?\n        if n == 0 {{\n            {on_none}\n        }}\n        {}",
        head.join("\n        "),
        sets.join(", "),
        vals.join(", "),
        related(written(&["UpdatedAt", "UpdatedBy"], version.is_some()), rt.hooked("BeforeUpdate") != "x")
    );
    (insert, update)
}

fn crud_methods(row: &str, key: &str, table: &str, rt: &RowType, k: usize, owned: bool) -> String {
    let fields = &rt.fields;
    let id = &fields[k].name;
    let key_of = rt.key();
    // `remove(x)` deletes by the row's key: its field, or the embedded value.
    let idp = key_of.field.clone().unwrap_or_else(|| fields[k].path.clone());
    let (kc, kid, kv, korder) = (key_of.cond(), key_of.params("id"), key_of.values(), key_of.order());
    let cols: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    let all = cols.join(", ");
    let scope = Scope::of(rt);
    let (rand, wand, ps, list) = (scope.and(true), scope.and(false), scope.params(), scope.list());
    let by_id = format!("select {all} from {table} where {kc}{rand}");
    let (insert, _) = write_bodies(row, table, rt, k);
    let ty = upper_first(row);
    let soft = rt.role("DeletedAt").filter(|_| rt.soft).map(|f| f.name.clone());
    // With owned relations, the rows of the aggregate are written after
    // the row itself, and deleted before it (not when the row is only
    // marked deleted: its owned rows stay with it).
    let (insert, update, saved_update) = if owned {
        (
            format!("let saved = __insert{ty}(x)?\n        return Ok(__owned{ty}(x, saved)?)"),
            format!("let saved = __update{ty}(x)?\n        __owned{ty}(x, saved)?\n        return Ok(())"),
            format!("let saved = __update{ty}(x)?\n            return Ok(__owned{ty}(x, saved)?)"),
        )
    } else {
        (insert, format!("__update{ty}(x)?\n        return Ok(())"), format!("return Ok(__update{ty}(x)?)"))
    };
    let drop_one = if owned { format!("__dropOwned{ty}([sql.toValue(id)])?\n        ") } else { String::new() };
    // The rows of the aggregate go first, so whose it is is asked before.
    let mine = owned && (scope.owner.is_some() || scope.tenant);
    let drop_one = if mine {
        format!(
            "if not sql.exists(db, \"select {id} from {table} where {kc}{wand}\", [{kid}{ps}])? {{\n            return Ok(false)\n        }}\n        {drop_one}"
        )
    } else {
        drop_one
    };
    let drop_all = if owned {
        "var keys: List<sql.SqlValue> = []\n        for i in ids {\n            keys.add(sql.toValue(i))\n        }\n        if keys.count > 0 {\n            __dropOwned".to_string()
            + &ty
            + "(keys)?\n        }\n        "
    } else {
        String::new()
    };
    let (delete_one, delete_all) = match &soft {
        Some(d) => (
            format!(
                "return Ok(sql.changed(db, \"update {table} set {d} = ? where {kc} and {d} is null{wand}\", [sql.toValue(db.now()), {kid}{ps}])? > 0)"
            ),
            format!(
                "return Ok(sql.changed(db, \"update {table} set {d} = ? where {id} in (?) and {d} is null{wand}\", [sql.toValue(db.now()), sql.toValue(ids){ps}])?)"
            ),
        ),
        None => (
            format!("{drop_one}return Ok(sql.changed(db, \"delete from {table} where {kc}{wand}\", [{kid}{ps}])? > 0)"),
            format!(
                "{drop_all}return Ok(sql.changed(db, \"delete from {table} where {id} in (?){wand}\", [sql.toValue(ids){ps}])?)"
            ),
        ),
    };
    // A composite key cannot be given as a list to `in (?)`: one at a time.
    let delete_all = if key_of.composite() || (mine && soft.is_none()) {
        "var n = 0\n        for id in ids {\n            if delete(id)? {\n                n += 1\n            }\n        }\n        return Ok(n)".to_string()
    } else {
        delete_all
    };
    // `remove(x)`: the row as read, refused when its version changed.
    let checked = match fields.iter().position(|f| f.version) {
        Some(vk) => format!(
            "let v = sql.values(x)\n        if not sql.exists(db, \"select {id} from {table} where {kc} and {} = ?{wand}\", [{kv}, v[{vk}]{ps}])? {{\n            if sql.exists(db, \"select {id} from {table} where {kc}{wand}\", [{kv}{ps}])? {{\n                return Err(sql.DbError(sql.DbErrorKind.Conflict, \"the row of `{table}` with the key {} was changed since it was read\"))\n            }}\n            return Ok(false)\n        }}\n        ",
            fields[vk].name,
            key_of.shown()
        ),
        None => String::new(),
    };
    let soft_fns = match &soft {
        Some(d) => format!(
            r#"
    pub fun restore(id: {key}): Result<Bool> {{
        return Ok(sql.changed(db, "update {table} set {d} = null where {kc}{wand}", [{kid}{ps}])? > 0)
    }}

    pub fun purge(id: {key}): Result<Bool> {{
        {drop_one}return Ok(sql.changed(db, "delete from {table} where {kc}{wand}", [{kid}{ps}])? > 0)
    }}

    pub fun allDeleted(): Result<List<{row}>> {{
        return Ok(sql.list<{row}>(db, "select {all} from {table} where {d} is not null{wand} order by {korder}", [{list}])?)
    }}
"#
        ),
        None => String::new(),
    };
    // Of the versions of a row, only those that were the caller's and the
    // tenant's: the conditions of a write, which soft deletion is not in.
    let history_fns = if rt.history {
        format!(
            r#"
    pub fun history(id: {key}): Result<List<sql.Version<{row}>>> {{
        return Ok(sql.versions<{row}>(db, "select {all}, validFrom, validTo, changedBy from {table}_history where {kc}{wand} order by validFrom", [{kid}{ps}])?)
    }}

    pub fun asOf(time: sql.Instant): sql.Query<{row}> = query().asOf(time)
"#
        )
    } else {
        String::new()
    };
    // `@NaturalId`: the row by its business key.
    let history_fns = match rt.role("NaturalId") {
        Some(n) => format!(
            r#"{history_fns}
    pub fun findByNaturalId(v: {ty}): Result<{row}?> {{
        return Ok(sql.one<{row}>(db, "select {all} from {table} where {col} = ?{rand}", [sql.toValue(v){ps}])?)
    }}

    pub fun getByNaturalId(v: {ty}): Result<{row}> {{
        return Ok(sql.exactlyOne<{row}>(db, "select {all} from {table} where {col} = ?{rand}", [sql.toValue(v){ps}])?)
    }}
"#,
            ty = n.ty.trim(),
            col = n.name
        ),
        None => history_fns,
    };
    let (i, u) = write_bodies(row, table, rt, k);
    let row_fns = if owned {
        format!(
            "\n    fun __insert{ty}(x: {row}): Result<{row}> {{\n        {i}\n    }}\n\n    fun __update{ty}(x: {row}): Result<{row}> {{\n        {u}\n    }}\n"
        )
    } else {
        format!("\n    fun __update{ty}(x: {row}): Result<{row}> {{\n        {u}\n    }}\n")
    };
    format!(
        r#"    pub fun find(id: {key}): Result<{row}?> {{
        return Ok(sql.one<{row}>(db, "{by_id}", [{kid}{ps}])?)
    }}

    pub fun get(id: {key}): Result<{row}> {{
        return Ok(sql.exactlyOne<{row}>(db, "{by_id}", [{kid}{ps}])?)
    }}

    pub fun all(): Result<List<{row}>> {{
        return Ok(sql.list<{row}>(db, "select {all} from {table}{} order by {korder}", [{list}])?)
    }}

    pub fun insert(x: {row}): Result<{row}> {{
        {insert}
    }}

    pub fun update(x: {row}): Result<Unit> {{
        {update_call}
    }}

    pub fun save(x: {row}): Result<{row}> {{
        let v = sql.values(x)
        if sql.exists(db, "select {id} from {table} where {kc}{wand}", [{kv}{ps}])? {{
            {saved_update}
        }}
        return insert(x)
    }}

    pub fun delete(id: {key}): Result<Bool> {{
        {delete_one}
    }}

    pub fun remove(x: {row}): Result<Bool> {{
        {checked}return delete(x.{idp})
    }}

    pub fun count(): Result<Int> {{
        return Ok(sql.number(db, "select count(*) from {table}{}", [{list}])?)
    }}

    pub fun exists(id: {key}): Result<Bool> {{
        return Ok(sql.exists(db, "select {id} from {table} where {kc}{rand}", [{kid}{ps}])?)
    }}

    pub fun insertAll(xs: List<{row}>): Result<List<{row}>> {{
        var out: List<{row}> = []
        for x in xs {{
            out.add(insert(x)?)
        }}
        return Ok(out)
    }}

    pub fun deleteAll(ids: List<{key}>): Result<Int> {{
        {delete_all}
    }}
{soft_fns}{history_fns}{row_fns}"#,
        scope.whr(true),
        scope.whr(true),
        update_call = update,
    )
}

/// The owned relations of a row type, each with the row type it holds.
fn owned_of(rt: &RowType) -> Vec<&Relation> {
    rt.rels.iter().filter(|r| r.owned).collect()
}

/// The functions that write and delete the owned rows of `row` (24.6):
/// `__owned<Row>(x, saved)` saves the rows of each loaded owned relation of
/// `x` under the key of `saved` and deletes the ones no longer listed, and
/// `__dropOwned<Row>(keys)` deletes the owned rows of the rows with `keys`,
/// deepest first. Each owned type gets its own, once.
fn owned_functions(
    row: &str,
    rt: &RowType,
    files: &[Parse],
    // Whether the aggregate is of an `@Owned` type, and of a tenant's.
    (guarded, tenant): (bool, bool),
    out: &mut Vec<String>,
    seen: &mut Vec<String>,
) -> Result<(), String> {
    let owned = owned_of(rt);
    if owned.is_empty() || seen.iter().any(|s| s == row) {
        return Ok(());
    }
    seen.push(row.to_string());
    let ty = upper_first(row);
    let Some(id) = rt.id() else {
        return Err(format!("`{row}` owns rows, so it needs a key: mark one field `@Id`"));
    };
    let mut write = String::new();
    let mut drop = String::new();
    for r in owned {
        let target = r.target();
        let ct =
            row_type(files, &target).ok_or_else(|| format!("`{target}` is not a value or class of this program"))?;
        let ctable = ct.table.clone().unwrap_or_default();
        let Some(ck) = ct.fields.iter().position(|f| f.id) else {
            return Err(format!(
                "the relation `{}` of `{row}` is `owned`, so `{target}` needs a key: mark one field `@Id`",
                r.field
            ));
        };
        let cid = ct.fields[ck].name.clone();
        let cpath = ct.fields[ck].path.clone();
        let cty = upper_first(&target);
        let deeper = !owned_of(&ct).is_empty();
        let (f, by, idp) = (&r.field, &r.by, &id.path);
        // Of the rows below one that several share, only those of the
        // caller and the tenant: the others are not listed, nor deleted.
        let whose = Scope::of(&ct);
        let (cs, cps) = (whose.and(false), whose.params());
        let drop_gone = if deeper { format!("\n            __dropOwned{cty}(goneKeys)?") } else { String::new() };
        let sync = format!(
            "        var goneRows = sql.Rows([], [])\n        if keys.count == 0 {{\n            goneRows = db.query(\"select {cid} from {ctable} where {by} = ?{cs}\", [key{cps}])?\n        }} else {{\n            goneRows = db.query(\"select {cid} from {ctable} where {by} = ? and {cid} not in (?){cs}\", [key, sql.SqlValue.Many(keys){cps}])?\n        }}\n        var goneKeys: List<sql.SqlValue> = []\n        for g in goneRows.rows {{\n            goneKeys.add(g[0])\n        }}\n        if goneKeys.count > 0 {{{drop_gone}\n            sql.changed(db, \"delete from {ctable} where {cid} in (?)\", [sql.SqlValue.Many(goneKeys)])?\n        }}\n"
        );
        if r.kind == "HasMany" {
            write.push_str(&format!(
                "    if x.{f}.isLoaded {{\n        var kept: List<{target}> = []\n        var keys: List<sql.SqlValue> = []\n        for c in x.{f}.value {{\n            let s = __saveOwned{cty}(c.copy({by} = saved.{idp}))?\n            keys.add(sql.toValue(s.{cpath}))\n            kept.add(s)\n        }}\n{}        out = out.copy({f} = sql.loaded(kept))\n    }}\n",
                sync
            ));
        } else {
            write.push_str(&format!(
                "    if x.{f}.isLoaded {{\n        var kept: {target}? = null\n        var keys: List<sql.SqlValue> = []\n        let one = x.{f}.value\n        if one != null {{\n            let s = __saveOwned{cty}(one.copy({by} = saved.{idp}))?\n            keys.add(sql.toValue(s.{cpath}))\n            kept = s\n        }}\n{sync}        out = out.copy({f} = sql.loaded(kept))\n    }}\n"
            ));
        }
        let drop_deeper = if deeper {
            format!(
                "    let below{cty} = db.query(\"select {cid} from {ctable} where {by} in (?){cs}\", [sql.SqlValue.Many(keys){cps}])?\n    var keys{cty}: List<sql.SqlValue> = []\n    for g in below{cty}.rows {{\n        keys{cty}.add(g[0])\n    }}\n    if keys{cty}.count > 0 {{\n        __dropOwned{cty}(keys{cty})?\n    }}\n"
            )
        } else {
            String::new()
        };
        drop.push_str(&format!(
            "{drop_deeper}    sql.changed(db, \"delete from {ctable} where {by} in (?){cs}\", [sql.SqlValue.Many(keys){cps}])?\n"
        ));
        if !seen.iter().any(|s| *s == format!("save {target}")) {
            seen.push(format!("save {target}"));
            let (ins, upd) = write_bodies(&target, &ctable, &ct, ck);
            let after = if deeper { format!("return Ok(__owned{cty}(x, saved)?)") } else { "return Ok(saved)".into() };
            // Under an `@Owned` row, a row of another parent is not taken
            // over: it is inserted, and its key is taken. The same under a
            // tenant's row, unless the row says whose it is itself.
            let (under, parent) = if guarded || (tenant && ct.role("TenantId").is_none()) {
                let path = ct.fields.iter().find(|f| f.name == *by).map_or(by, |f| &f.path);
                (format!(" and {by} = ?"), format!(", sql.toValue(x.{path})"))
            } else {
                Default::default()
            };
            out.push(format!(
                "    fun __insert{cty}(x: {target}): Result<{target}> {{\n        {ins}\n    }}\n\n    fun __update{cty}(x: {target}): Result<{target}> {{\n        {upd}\n    }}\n\n    fun __saveOwned{cty}(x: {target}): Result<{target}> {{\n        var saved = x\n        if sql.exists(db, \"select {cid} from {ctable} where {cid} = ?{under}\", [sql.toValue(x.{cpath}){parent}])? {{\n            saved = __update{cty}(x)?\n        }} else {{\n            saved = __insert{cty}(x)?\n        }}\n        {after}\n    }}\n"
            ));
        }
        owned_functions(&target, &ct, files, (guarded, tenant), out, seen)?;
    }
    // Indent the bodies one level, inside the function.
    let write = write
        .lines()
        .map(|l| if l.is_empty() { String::new() } else { format!("    {l}") })
        .collect::<Vec<_>>()
        .join("\n");
    let drop = drop
        .lines()
        .map(|l| if l.is_empty() { String::new() } else { format!("    {l}") })
        .collect::<Vec<_>>()
        .join("\n");
    out.push(format!(
        "    fun __owned{ty}(x: {row}, saved: {row}): Result<{row}> {{\n        var out = saved\n        let key = sql.toValue(saved.{})\n{write}\n        return Ok(out)\n    }}\n\n    fun __dropOwned{ty}(keys: List<sql.SqlValue>): Result<Unit> {{\n{drop}\n        return Ok(())\n    }}\n",
        id.path
    ));
    Ok(())
}

/// Check the relations of a row type: the related type has a table, the
/// field's type fits the kind, and the key named by `by` is a field of the
/// side that holds it.
fn check_relations(row: &str, rt: &RowType, files: &[Parse]) -> Result<(), String> {
    for r in &rt.rels {
        let target = r.target();
        let t = row_type(files, &target).ok_or_else(|| {
            format!(
                "the relation `{}` of `{row}` holds `{target}`, which is not a value or class of this program",
                r.field
            )
        })?;
        if t.table.is_none() {
            return Err(format!("the relation `{}` of `{row}` holds `{target}`, which has no `@Table`", r.field));
        }
        if (rt.composite.is_some() || t.composite.is_some()) && (r.kind == "ManyToMany" || r.owned) {
            return Err(format!(
                "the relation `{}` of `{row}` joins a row with a composite key, which `{}` relations do not take yet: give the row a plain `@Id` and keep the composite key as `@NaturalId` columns",
                r.field,
                if r.owned { "owned" } else { "@ManyToMany" }
            ));
        }
        let ty = r.ty.replace(' ', "");
        if r.owned && !matches!(r.kind, "HasMany" | "HasOne") {
            return Err(format!(
                "the relation `{}` of `{row}` is `@{}`, which cannot be `owned`: only the rows that hold this row's key (`@HasMany`, `@HasOne`) belong to its aggregate",
                r.field, r.kind
            ));
        }
        if r.owned && t.id().is_none() {
            return Err(format!(
                "the relation `{}` of `{row}` is `owned`, so `{target}` needs a key to tell its rows apart: mark one field `@Id`",
                r.field
            ));
        }
        if r.kind == "ManyToMany" {
            let want = format!("Rel<List<{target}>>");
            if ty != want {
                return Err(format!(
                    "the relation `{}` of `{row}` is `@ManyToMany`, so its type is `{want}`, not `{}`",
                    r.field, r.ty
                ));
            }
            if r.through.is_empty() {
                return Err(format!(
                    "the relation `{}` of `{row}` names the table linking the rows: `@ManyToMany(through = \"...\")`",
                    r.field
                ));
            }
            for (side, side_name) in [(rt, row), (&t, target.as_str())] {
                if side.id().is_none() {
                    return Err(format!(
                        "the relation `{}` of `{row}` needs the key of `{side_name}`: mark one field `@Id`",
                        r.field
                    ));
                }
            }
            continue;
        }
        let (want, side, side_name) = match r.kind {
            "HasMany" => (format!("Rel<List<{target}>>"), &t, target.as_str()),
            "HasOne" => (format!("Rel<{target}?>"), &t, target.as_str()),
            _ => (format!("Rel<{target}>"), rt, row),
        };
        if ty != want {
            return Err(format!(
                "the relation `{}` of `{row}` is `@{}`, so its type is `{want}`, not `{}`",
                r.field, r.kind, r.ty
            ));
        }
        if r.by.is_empty() {
            return Err(format!("the relation `{}` of `{row}` names its key: `@{}(by = \"...\")`", r.field, r.kind));
        }
        let by = side.by_columns(&r.by);
        if by.is_empty() {
            return Err(format!(
                "the relation `{}` of `{row}` is by `{}`, which is not a field of `{side_name}`",
                r.field, r.by
            ));
        }
        let keyed = if r.kind == "BelongsTo" { (&t, target.as_str()) } else { (rt, row) };
        if keyed.0.id().is_none() {
            return Err(format!(
                "the relation `{}` of `{row}` needs the key of `{}`: mark one field `@Id`",
                r.field, keyed.1
            ));
        }
        let key = keyed.0.key_columns();
        if by.len() != key.len() {
            return Err(format!(
                "the relation `{}` of `{row}` is by `{}`, {} column{} of `{side_name}`, but the key of `{}` has {}: {}",
                r.field,
                r.by,
                by.len(),
                if by.len() == 1 { "" } else { "s" },
                keyed.1,
                key.len(),
                if key.len() > 1 {
                    format!("name an `@Embedded` field of `{side_name}` that holds a key of `{}`", keyed.1)
                } else {
                    "name one field".to_string()
                }
            ));
        }
    }
    Ok(())
}

/// The functions that load relations, written once each: one per node of
/// the paths asked for, and one per relation it loads.
#[derive(Default)]
struct Loaders {
    functions: Vec<String>,
    names: std::collections::HashMap<String, String>,
}

impl Loaders {
    /// The function loading `paths` (`orders.lines`, `profile`) on a list
    /// of `row`s.
    fn node(&mut self, row: &str, paths: &[String], files: &[Parse]) -> Result<String, String> {
        let mut firsts: Vec<(String, Vec<String>)> = Vec::new();
        for p in paths {
            let (head, rest) = match p.split_once('.') {
                Some((h, r)) => (h.to_string(), Some(r.to_string())),
                None => (p.clone(), None),
            };
            match firsts.iter_mut().find(|(h, _)| *h == head) {
                Some((_, subs)) => subs.extend(rest),
                None => firsts.push((head, rest.into_iter().collect())),
            }
        }
        let key = format!(
            "{row}:{}",
            firsts.iter().map(|(h, s)| format!("{h}({})", s.join(","))).collect::<Vec<_>>().join(";")
        );
        if let Some(n) = self.names.get(&key) {
            return Ok(n.clone());
        }
        let rt = row_type(files, row).ok_or_else(|| format!("`{row}` is not a value or class of this program"))?;
        let mut calls = String::new();
        for (head, subs) in &firsts {
            let Some(r) = rt.rels.iter().find(|r| r.field == *head) else {
                let known: Vec<String> = rt.rels.iter().map(|r| format!("`{}`", r.field)).collect();
                return Err(if known.is_empty() {
                    format!("`{row}` has no relation `{head}`")
                } else {
                    format!("`{row}` has no relation `{head}`; its relations are {}", known.join(", "))
                });
            };
            let deeper = if subs.is_empty() {
                String::new()
            } else {
                format!("        found = {}(found)?\n", self.node(&r.target(), subs, files)?)
            };
            let f = self.relation(row, &rt, r, "", &deeper, files)?;
            calls.push_str(&format!("        out = {f}(out)?\n"));
        }
        let name = format!("__load{}", self.functions.len());
        self.names.insert(key, name.clone());
        self.functions.push(format!(
            "    fun {name}(xs: List<{row}>): Result<List<{row}>> {{\n        var out = xs\n{calls}        return Ok(out)\n    }}\n"
        ));
        Ok(name)
    }

    /// The function loading a path known when the program runs, and those
    /// it calls, one for each type and relation the paths of `row` reach;
    /// `None` when it has no relation. `__knows` says which paths there are.
    fn paths(&mut self, row: &str, rt: &RowType, files: &[Parse]) -> Result<Option<String>, String> {
        if rt.rels.is_empty() {
            return Ok(None);
        }
        // Each type reached, with its relations; those of `row`, and of
        // what they name, lead to a type of the program.
        let mut types: Vec<(String, RowType, usize)> = vec![(row.to_string(), rt.clone(), 0)];
        let mut steps = String::new();
        let mut i = 0;
        while i < types.len() {
            let (name, mut t, depth) = types[i].clone();
            t.rels = std::mem::take(&mut t.rels)
                .into_iter()
                .filter_map(|r| {
                    let target = r.target();
                    match row_type(files, &target) {
                        Some(to) => {
                            steps.push_str(&format!("                \"{name}.{}\" -> \"{target}\"\n", r.field));
                            if !types.iter().any(|(n, ..)| *n == target) {
                                types.push((target, to, depth + 1));
                            }
                            Some(Ok(r))
                        }
                        None if depth < 2 => Some(Err(format!("`{target}` is not a value or class of this program"))),
                        None => None,
                    }
                })
                .collect::<Result<_, _>>()?;
            types[i].1 = t;
            i += 1;
        }
        self.functions.push(format!(
            r#"    fun __knows(path: String): Bool {{
        var at = "{row}"
        for step in path.split(".") {{
            at = match "$at.$step" {{
{steps}                _ -> return false
            }}
        }}
        return true
    }}
"#
        ));
        for (n, (name, t, _)) in types.iter().enumerate().filter(|(_, (_, t, _))| !t.rels.is_empty()) {
            let mut calls = String::new();
            for r in &t.rels {
                let to = types.iter().position(|(n, ..)| *n == r.target()).unwrap_or_default();
                let deeper = if types[to].1.rels.is_empty() {
                    String::new()
                } else {
                    format!("        found = __path{to}(found, steps, at)?\n")
                };
                let f = self.relation(name, t, r, ", steps: List<String>, at: Int", &deeper, files)?;
                calls.push_str(&format!(
                    "        if steps[at] == \"{}\" {{\n            return Ok({f}(xs, steps, at + 1)?)\n        }}\n",
                    r.field
                ));
            }
            self.functions.push(format!(
                "    fun __path{n}(xs: List<{name}>, steps: List<String>, at: Int): Result<List<{name}>> {{\n        if at == steps.count {{\n            return Ok(xs)\n        }}\n{calls}        return Ok(xs)\n    }}\n"
            ));
        }
        Ok(Some("__path0".into()))
    }

    /// The function loading the relation `r`: `deeper` loads what is below
    /// the rows `found`, from what the parameters `more` say.
    fn relation(
        &mut self,
        row: &str,
        rt: &RowType,
        r: &Relation,
        more: &str,
        deeper: &str,
        files: &[Parse],
    ) -> Result<String, String> {
        let target = r.target();
        let t =
            row_type(files, &target).ok_or_else(|| format!("`{target}` is not a value or class of this program"))?;
        let table = t.table.clone().unwrap_or_default();
        let cols = t.fields.iter().map(|f| f.name.clone()).collect::<Vec<_>>().join(", ");
        // A relation to many or to one child skips the soft-deleted ones;
        // a parent (`@BelongsTo`) is the row it names, deleted or not.
        let live = t
            .role("DeletedAt")
            .filter(|_| t.soft && r.kind != "BelongsTo")
            .map(|d| format!(" and {} is null", d.name))
            .unwrap_or_default();
        // Another's rows are not there, a parent either.
        let whose = Scope::of(&t);
        let (live, mine) = (format!("{live}{}", whose.and(false)), whose.params());
        if r.kind == "ManyToMany" {
            let id = rt.id().map(|f| f.path.clone()).unwrap_or_default();
            let tid = t.id().map(|f| f.name.clone()).unwrap_or_default();
            let tpath = t.id().map(|f| f.path.clone()).unwrap_or_default();
            let args: Vec<String> = rt
                .order
                .iter()
                .map(|f| if *f == r.field { format!("{f} = sql.loaded(mine)") } else { format!("{f} = x.{f}") })
                .collect();
            let name = format!("__load{}", self.functions.len());
            self.functions.push(format!(
                r#"    fun {name}(xs: List<{row}>{more}): Result<List<{row}>> {{
        if xs.count == 0 {{
            return Ok(xs)
        }}
        var keys: List<sql.SqlValue> = []
        for x in xs {{
            keys.add(sql.toValue(x.{id}))
        }}
        let links = db.query("select {by}, {to} from {through} where {by} in (?)", [sql.SqlValue.Many(keys)])?
        var others: List<sql.SqlValue> = []
        for link in links.rows {{
            others.add(link[1])
        }}
        var found: List<{target}> = []
        if others.count > 0 {{
            found = sql.list<{target}>(db, "select {cols} from {table} where {tid} in (?){live}", [sql.SqlValue.Many(others){mine}])?
        }}
{deeper}        var out: List<{row}> = []
        for x in xs {{
            let mineKey = sql.toValue(x.{id})
            var mine: List<{target}> = []
            for link in links.rows {{
                if link[0] == mineKey {{
                    for c in found {{
                        if sql.toValue(c.{tpath}) == link[1] {{
                            mine.add(c)
                        }}
                    }}
                }}
            }}
            out.add({row}({args}))
        }}
        return Ok(out)
    }}
"#,
                by = r.by,
                to = r.to,
                through = r.through,
                args = args.join(", ")
            ));
            return Ok(name);
        }
        // A composite key on the side the relation reads by: one condition
        // per row, on each column of the key.
        let (row_cols, found_cols) = match r.kind {
            "BelongsTo" => (rt.by_columns(&r.by), t.key_columns()),
            _ => (rt.key_columns(), t.by_columns(&r.by)),
        };
        if row_cols.len() > 1 {
            let cond = found_cols.iter().map(|(c, _)| format!("{c} = ?")).collect::<Vec<_>>().join(" and ");
            let adds: String =
                row_cols.iter().map(|(_, p)| format!("            keys.add(sql.toValue(x.{p}))\n")).collect();
            let same = row_cols
                .iter()
                .zip(&found_cols)
                .map(|((_, rp), (_, fp))| format!("c.{fp} == x.{rp}"))
                .collect::<Vec<_>>()
                .join(" and ");
            let (init, add, value) = match r.kind {
                "HasMany" => (format!("var mine: List<{target}> = []"), "mine.add(c)", "mine".to_string()),
                "HasOne" => (format!("var mine: {target}? = null"), "mine = c", "mine".to_string()),
                _ => (format!("var mine: {target}? = null"), "mine = c", "one".to_string()),
            };
            let found_check = if r.kind == "BelongsTo" {
                format!(
                    "            let one = mine ?? return Err(sql.DbError(sql.DbErrorKind.NotFound, \"no row of `{table}` for the `{}` of a `{row}`\"))\n",
                    r.field
                )
            } else {
                String::new()
            };
            let last: String = whose.args().iter().map(|a| format!("        keys.add({a})\n")).collect();
            let args: Vec<String> = rt
                .order
                .iter()
                .map(|f| if *f == r.field { format!("{f} = sql.loaded({value})") } else { format!("{f} = x.{f}") })
                .collect();
            let name = format!("__load{}", self.functions.len());
            self.functions.push(format!(
                r#"    fun {name}(xs: List<{row}>{more}): Result<List<{row}>> {{
        if xs.count == 0 {{
            return Ok(xs)
        }}
        var conds: List<String> = []
        var keys: List<sql.SqlValue> = []
        for x in xs {{
            conds.add("({cond})")
{adds}        }}
{last}        var found = sql.list<{target}>(db, "select {cols} from {table} where (" + conds.join(" or ") + "){live}", keys)?
{deeper}        var out: List<{row}> = []
        for x in xs {{
            {init}
            for c in found {{
                if {same} {{
                    {add}
                }}
            }}
{found_check}            out.add({row}({args}))
        }}
        return Ok(out)
    }}
"#,
                args = args.join(", ")
            ));
            return Ok(name);
        }
        let (key_of_row, column, key_of_found) = match r.kind {
            "BelongsTo" => {
                let tid = t.id().map(|f| f.name.clone()).unwrap_or_default();
                (r.by.clone(), tid.clone(), tid)
            }
            _ => {
                let id = rt.id().map(|f| f.name.clone()).unwrap_or_default();
                (id, r.by.clone(), r.by.clone())
            }
        };
        let (init, add, value) = match r.kind {
            "HasMany" => (format!("var mine: List<{target}> = []"), "mine.add(c)", "mine".to_string()),
            "HasOne" => (format!("var mine: {target}? = null"), "mine = c", "mine".to_string()),
            _ => (format!("var mine: {target}? = null"), "mine = c", "one".to_string()),
        };
        let found_check = if r.kind == "BelongsTo" {
            format!(
                "            let one = mine ?? return Err(sql.DbError(sql.DbErrorKind.NotFound, \"no row of `{table}` for the `{}` of a `{row}`\"))\n",
                r.field
            )
        } else {
            String::new()
        };
        let args: Vec<String> = rt
            .order
            .iter()
            .map(|f| if *f == r.field { format!("{f} = sql.loaded({value})") } else { format!("{f} = x.{f}") })
            .collect();
        let name = format!("__load{}", self.functions.len());
        self.functions.push(format!(
            r#"    fun {name}(xs: List<{row}>{more}): Result<List<{row}>> {{
        if xs.count == 0 {{
            return Ok(xs)
        }}
        var keys: List<sql.SqlValue> = []
        for x in xs {{
            keys.add(sql.toValue(x.{key_of_row}))
        }}
        var found = sql.list<{target}>(db, "select {cols} from {table} where {column} in (?){live}", [sql.SqlValue.Many(keys){mine}])?
{deeper}        var out: List<{row}> = []
        for x in xs {{
            {init}
            for c in found {{
                if c.{key_of_found} == x.{key_of_row} {{
                    {add}
                }}
            }}
{found_check}            out.add({row}({args}))
        }}
        return Ok(out)
    }}
"#,
            args = args.join(", ")
        ));
        Ok(name)
    }
}

/// `@Loaded` (24.6): a function that reads a relation of a parameter,
/// `c.orders.value`, says so on the parameter, so that what it needs loaded
/// shows in its signature.
pub(crate) fn loaded_checks(files: &[Parse]) -> Vec<(usize, TextRange, String)> {
    let mut rels: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for parse in files {
        for decl in parse.tree().decls().filter(|d| matches!(d.kind(), VALUE_DECL | CLASS_DECL)) {
            let Some(name) = name_of(&decl) else { continue };
            if let Some(rt) = row_type(std::slice::from_ref(parse), &name)
                && !rt.rels.is_empty()
            {
                rels.insert(name, rt.rels.iter().map(|r| r.field.clone()).collect());
            }
        }
    }
    let mut out = Vec::new();
    if rels.is_empty() {
        return out;
    }
    for (file, parse) in files.iter().enumerate() {
        for fun in parse.syntax().descendants().filter(|n| n.kind() == FUN_DECL) {
            let Some(body) = fun.children().find(|n| n.kind() == FUN_BODY) else { continue };
            let text = body.text().to_string();
            let list = fun.children().filter(|n| n.kind() == PARAM_LIST).flat_map(|l| l.children());
            for p in list.filter(|n| n.kind() == PARAM) {
                let Some(pname) = p.children().find(|n| n.kind() == NAME) else { continue };
                let ty = p.children().find(is_type).map(|t| t.text().to_string()).unwrap_or_default();
                let Some(fields) = rels.get(ty.trim_end_matches('?').trim()) else { continue };
                let asked: Vec<String> = annotation_named(&p, "Loaded").map(|a| arg_strings(&a)).unwrap_or_default();
                let pn = pname.text().to_string();
                for f in fields {
                    let read = format!("{pn}.{f}.value");
                    let covered = asked.iter().any(|a| a == f || a.starts_with(&format!("{f}.")));
                    if text.contains(&read) && !covered {
                        out.push((
                            file,
                            pname.text_range(),
                            format!("`{f}` is read from `{pn}`, which does not ask for it: mark the parameter `@Loaded(\"{f}\")`"),
                        ));
                    }
                }
            }
        }
    }
    out
}

/// Every `@Repository` of `files`, with each method of its generated
/// class and the SQL that method runs (`dovy db queries`).
pub(crate) fn queries(files: &[Parse]) -> Vec<(String, Vec<(String, Vec<String>)>)> {
    let mut out = Vec::new();
    for parse in files {
        let mut errors = Vec::new();
        let generated = repository_classes(parse, files, &mut errors);
        for class in generated.classes.split("\npub class ").skip(1) {
            let name = class.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default();
            let name = name.strip_suffix("Impl").unwrap_or(name).to_string();
            let mut methods = Vec::new();
            for m in class.split("\n    pub fun ").skip(1) {
                let mname = m.split('(').next().unwrap_or_default().to_string();
                let mut sql = Vec::new();
                let mut rest = m;
                while let Some(i) = rest.find('"') {
                    let after = &rest[i + 1..];
                    let bytes = after.as_bytes();
                    let mut end = 0;
                    while end < bytes.len() && bytes[end] != b'"' {
                        end += if bytes[end] == b'\\' { 2 } else { 1 };
                    }
                    let end = end.min(after.len());
                    let lit = &after[..end];
                    let lower = lit.trim_start().to_lowercase();
                    let text = unescape(lit);
                    if ["select ", "insert ", "update ", "delete "].iter().any(|k| lower.starts_with(k))
                        && !sql.contains(&text)
                    {
                        sql.push(text);
                    }
                    rest = &after[(end + 1).min(after.len())..];
                }
                if !sql.is_empty() {
                    methods.push((mname, sql));
                }
            }
            out.push((name, methods));
        }
    }
    out
}

/// The SQL type of a column for a field's type, as written, and whether it
/// may be null.
fn sql_type(ty: &str) -> (&'static str, bool) {
    let t = ty.trim();
    let nullable = t.ends_with('?');
    let base = t.trim_end_matches('?').trim();
    let kind = match base {
        "Int" | "i64" | "i32" | "i16" | "i8" | "u64" | "u32" | "u16" | "u8" => "integer",
        "f64" | "f32" | "Decimal" => "real",
        "Bool" => "boolean",
        _ => "text",
    };
    (kind, nullable)
}

/// The SQL type of a column for a field's type in `dialect` ("postgres",
/// "mysql", "sqlite", "dovydb", or "" for the portable types of
/// `sql_type`), and whether it may be null.
fn dialect_type(ty: &str, dialect: &str) -> (&'static str, bool) {
    let (portable, nullable) = sql_type(ty);
    let base = ty.trim().trim_end_matches('?').trim();
    let kind = match dialect {
        "postgres" | "dovydb" => match base {
            "Int" | "i64" | "u32" | "u64" => "bigint",
            "i32" | "i16" | "i8" | "u16" | "u8" => "integer",
            "f64" => "double precision",
            "f32" => "real",
            "Decimal" => "numeric",
            "Instant" => "timestamptz",
            "Bytes" => "bytea",
            "Uuid" => "uuid",
            _ => portable,
        },
        "mysql" => match base {
            "Int" | "i64" | "u32" | "u64" => "bigint",
            "i32" | "i16" | "i8" | "u16" | "u8" => "integer",
            "f64" => "double",
            "f32" => "float",
            "Decimal" => "decimal(38, 10)",
            "Instant" => "datetime(6)",
            "Bytes" => "blob",
            "Uuid" => "char(36)",
            "Bool" => "boolean",
            _ => "varchar(255)",
        },
        "sqlite" => match base {
            "Bytes" => "blob",
            _ => portable,
        },
        _ => portable,
    };
    (kind, nullable)
}

/// `create index` and its undoing, for a relation's key columns.
fn index_pair(table: &str, columns: &[String], dialect: &str) -> (String, String) {
    let name = format!("ix_{}_{}", table, columns.join("_")).to_ascii_lowercase();
    let up = format!("create index {name} on {table} ({});", columns.join(", "));
    let down =
        if dialect == "mysql" { format!("drop index {name} on {table};") } else { format!("drop index {name};") };
    (up, down)
}

/// `dovy db diff` (24.6): the statements that bring the schema built from
/// the migrations to the mapped types of `files`, in `dialect`'s types: a
/// table for each `@Table` type and `@ManyToMany` link that has none, the
/// columns missing, renamed (`@Renamed("old")`) or no longer mapped, the
/// last as a comment, since dropping data is a decision to write by hand,
/// and an index on each relation's key columns that has none. Then the
/// statements that undo them, newest first, for the `-- down` section.
pub(crate) fn diff(files: &[Parse], schema: &crate::schema::Schema, dialect: &str) -> (Vec<String>, Vec<String>) {
    let mut out = Vec::new();
    let mut down = Vec::new();
    let mut made: Vec<String> = Vec::new();
    // The (table, first column) of every index made here or before.
    let mut indexed: Vec<(String, String)> = schema.indexes.clone();
    let mut index = |table: &str, columns: Vec<String>, out: &mut Vec<String>, down: &mut Vec<String>| {
        let Some(first) = columns.first() else { return };
        let key = (table.to_ascii_lowercase(), first.to_ascii_lowercase());
        if indexed.contains(&key) {
            return;
        }
        indexed.push(key);
        let (u, d) = index_pair(table, &columns, dialect);
        out.push(u);
        down.push(d);
    };
    for parse in files {
        for decl in parse.tree().decls().filter(|d| matches!(d.kind(), VALUE_DECL | CLASS_DECL)) {
            let Some(name) = name_of(&decl) else { continue };
            let Some(rt) = row_type(files, &name) else {
                continue;
            };
            let Some(table) = rt.table.clone() else { continue };
            let renamed: Vec<(String, String)> = decl
                .children()
                .filter(|n| n.kind() == HEADER)
                .flat_map(|h| h.children())
                .filter_map(|f| {
                    let a = annotation_named(&f, "Renamed")?;
                    Some((annotation_string(&a)?, name_of(&f)?))
                })
                .collect();
            let column = |f: &Field| {
                let (kind, nullable) = dialect_type(&f.ty, dialect);
                let mut c = format!("{} {kind}", f.name);
                if f.id {
                    if f.generated {
                        c = match dialect {
                            "postgres" | "dovydb" => {
                                format!("{} {kind} generated by default as identity primary key", f.name)
                            }
                            "mysql" => format!("{c} primary key auto_increment"),
                            _ => format!("{c} primary key"),
                        };
                    } else {
                        c.push_str(" primary key");
                    }
                } else if !nullable {
                    c.push_str(" not null");
                }
                c
            };
            match schema.table(&table) {
                None => {
                    let cols: Vec<String> = rt.fields.iter().map(column).collect();
                    out.push(format!("create table {table} ({});", cols.join(", ")));
                    down.push(format!("drop table {table};"));
                }
                Some(t) => {
                    for (old, new) in &renamed {
                        if t.columns.iter().any(|c| c.eq_ignore_ascii_case(old))
                            && !t.columns.iter().any(|c| c.eq_ignore_ascii_case(new))
                        {
                            out.push(format!("alter table {table} rename column {old} to {new};"));
                            down.push(format!("alter table {table} rename column {new} to {old};"));
                        }
                    }
                    for f in &rt.fields {
                        let renamed_here = renamed
                            .iter()
                            .any(|(old, new)| *new == f.name && t.columns.iter().any(|c| c.eq_ignore_ascii_case(old)));
                        if !renamed_here && !t.columns.iter().any(|c| c.eq_ignore_ascii_case(&f.name)) {
                            let (kind, _) = dialect_type(&f.ty, dialect);
                            out.push(format!("alter table {table} add column {} {kind};", f.name));
                            down.push(format!("alter table {table} drop column {};", f.name));
                        }
                    }
                    for c in &t.columns {
                        let mapped = rt.fields.iter().any(|f| f.name.eq_ignore_ascii_case(c))
                            || renamed.iter().any(|(old, _)| old.eq_ignore_ascii_case(c));
                        if !mapped {
                            out.push(format!(
                                "-- `{name}` no longer maps the column `{c}`: alter table {table} drop column {c};"
                            ));
                        }
                    }
                }
            }
            for r in &rt.rels {
                match r.kind {
                    "ManyToMany" => {
                        if schema.table(&r.through).is_none() && !made.contains(&r.through) {
                            made.push(r.through.clone());
                            let (key, _) = dialect_type("Int", dialect);
                            out.push(format!(
                                "create table {} ({} {key} not null, {} {key} not null);",
                                r.through, r.by, r.to
                            ));
                            down.push(format!("drop table {};", r.through));
                        }
                        index(&r.through, vec![r.by.clone()], &mut out, &mut down);
                        index(&r.through, vec![r.to.clone()], &mut out, &mut down);
                    }
                    "BelongsTo" => {
                        index(&table, rt.by_columns(&r.by).into_iter().map(|c| c.0).collect(), &mut out, &mut down)
                    }
                    _ => {
                        if let Some(child) = row_type(files, &r.target())
                            && let Some(ct) = child.table.clone()
                        {
                            index(&ct, child.by_columns(&r.by).into_iter().map(|c| c.0).collect(), &mut out, &mut down);
                        }
                    }
                }
            }
        }
    }
    down.reverse();
    (out, down)
}

/// The texts of the string literals in `text`, in order, unescaped.
fn string_literals(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        while let Some(d) = chars.next() {
            match d {
                '"' => break,
                '\\' => {
                    if let Some(e) = chars.next() {
                        s.push(e);
                    }
                }
                _ => s.push(d),
            }
        }
        out.push(s);
    }
    out
}

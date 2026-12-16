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
use dovy_syntax::{Parse, SyntaxNode, TextRange};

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

struct RowType {
    table: Option<String>,
    /// The columns: every field but the relations.
    fields: Vec<Field>,
    rels: Vec<Relation>,
    /// Every field's name, in order, for the constructor.
    order: Vec<String>,
}

impl RowType {
    fn id(&self) -> Option<&Field> {
        self.fields.iter().find(|f| f.id)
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
            let header = decl.children().find(|n| n.kind() == HEADER);
            for f in header.iter().flat_map(|h| h.children()).filter(|n| matches!(n.kind(), FIELD | PARAM)) {
                let Some(fname) = name_of(&f) else { continue };
                order.push(fname.clone());
                let ty = f.children().find(is_type).map(|t| t.text().to_string()).unwrap_or_default();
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
                    let e = row_type_in(files, &inner, &column, &at, depth + 1)?;
                    fields.extend(e.fields);
                    continue;
                }
                let id = annotation_named(&f, "Id");
                let generated =
                    id.as_ref().is_some_and(|a| a.text().to_string().replace(' ', "").contains("generated=true"));
                let version = annotation_named(&f, "Version").is_some();
                fields.push(Field { name: column, ty, id: id.is_some(), generated, version, path: at });
            }
            return Some(RowType { table, fields, rels, order });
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
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$")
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
    for cut in ["And", "Or", "OrderBy"].iter().chain(OPERATORS.iter().filter(|o| !o.is_empty())) {
        if let Some(i) = rest[1.min(rest.len())..].find(cut) {
            end = end.min(i + 1);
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
    let filter = if wheres.is_empty() { String::new() } else { format!(" where {wheres}") };
    let order_sql = if orders.is_empty() { String::new() } else { format!(" order by {}", orders.join(", ")) };
    let limit_sql = limit.map(|n| format!(" limit {n}")).unwrap_or_default();
    let sql = match *verb {
        "count" => format!("select count(*) from {table}{filter}"),
        "exists" => format!("select {columns} from {table}{filter} limit 1"),
        "delete" => format!("delete from {table}{filter}"),
        _ => format!(
            "select {}{columns} from {table}{filter}{order_sql}{limit_sql}",
            if distinct { "distinct " } else { "" }
        ),
    };
    let count = format!("select count(*) from {table}{filter}");
    Ok(Derived { sql, count, params: bound, first, verb })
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
fn crud_signatures(row: &str, key: &str) -> String {
    format!(
        "trait Inherited {{\n    fun find(id: {key}): Result<{row}?>\n    fun get(id: {key}): Result<{row}>\n    fun all(): Result<List<{row}>>\n    fun insert(x: {row}): Result<{row}>\n    fun update(x: {row}): Result<Unit>\n    fun save(x: {row}): Result<{row}>\n    fun delete(id: {key}): Result<Bool>\n    fun count(): Result<Int>\n    fun exists(id: {key}): Result<Bool>\n    fun insertAll(xs: List<{row}>): Result<List<{row}>>\n    fun deleteAll(ids: List<{key}>): Result<Int>\n    fun load(x: {row}, path: String): Result<{row}>\n    fun query(): sql.Query<{row}>\n}}\n"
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
            match crate::docrepo::repository(&decl, &name, &row, &key, parse, files, errors) {
                Ok(text) => out.push_str(&text),
                Err(message) => errors.push((at, format!("the repository `{name}`: {message}"))),
            }
            continue;
        }
        match parent_of(&decl) {
            Some((true, row, key)) if row_type(files, &row).is_some() => {
                let mut sigs = crud_signatures(&row, &key);
                if is_paging(&decl) {
                    sigs = sigs.replacen("}\n", &format!("    fun page(page: sql.Page): Result<sql.PageOf<{row}>>\n    fun pageSorted(page: sql.Page, sort: sql.Sort): Result<sql.PageOf<{row}>>\n    fun allSorted(sort: sql.Sort): Result<List<{row}>>\n}}\n"), 1);
                }
                inherited.push((name.clone(), sigs))
            }
            Some((true, _, _)) => inherited.push((name.clone(), "trait Inherited {\n}\n".to_string())),
            Some((false, _, _)) => inherited.push((name.clone(), "trait Inherited {\n}\n".to_string())),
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
        let l = l.trim();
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
    }
    let mut loaders = Loaders::default();
    if crud {
        let k = id.ok_or_else(|| format!("`Crud` needs the key of `{row}`: mark one field `@Id`"))?;
        methods.push(crud_methods(&row, &key, &table, &rt.fields, k, !owned_of(&rt).is_empty()));
        let mut seen = Vec::new();
        owned_functions(&row, &rt, files, &mut methods, &mut seen)?;
        if is_paging(decl) {
            let idc = &rt.fields[k].name;
            methods.push(format!(
                r#"    pub fun page(page: sql.Page): Result<sql.PageOf<{row}>> {{
        return Ok(sql.pageOf<{row}>(db, "select {cols} from {table} order by {idc}", "select count(*) from {table}", [], page)?)
    }}

    pub fun pageSorted(page: sql.Page, sort: sql.Sort): Result<sql.PageOf<{row}>> {{
        let text = sql.sorted<{row}>("select {cols} from {table} order by {idc}", sort)?
        return Ok(sql.pageOf<{row}>(db, text, "select count(*) from {table}", [], page)?)
    }}

    pub fun allSorted(sort: sql.Sort): Result<List<{row}>> {{
        let text = sql.sorted<{row}>("select {cols} from {table} order by {idc}", sort)?
        return Ok(sql.list<{row}>(db, text, [])?)
    }}
"#
            ));
        }
        // `load(x, path)`: each relation, and each of theirs.
        let mut arms = String::new();
        let mut paths: Vec<String> = Vec::new();
        for r in &rt.rels {
            paths.push(r.field.clone());
            if let Some(t) = row_type(files, &r.target()) {
                paths.extend(t.rels.iter().map(|r2| format!("{}.{}", r.field, r2.field)));
            }
        }
        let mut all_arms = String::new();
        for path in paths {
            let f = loaders.node(&row, std::slice::from_ref(&path), files)?;
            arms.push_str(&format!(
                "        if path == \"{path}\" {{\n            let all = {f}([x])?\n            return Ok(all[0])\n        }}\n"
            ));
            all_arms
                .push_str(&format!("        if path == \"{path}\" {{\n            return Ok({f}(xs)?)\n        }}\n"));
        }
        methods.push(format!(
            "    pub fun load(x: {row}, path: String): Result<{row}> {{\n{arms}        return Err(sql.DbError(sql.DbErrorKind.Mapping, \"`{row}` has no relation `$path`\"))\n    }}\n"
        ));
        methods.push(format!(
            "    fun __loadAll(xs: List<{row}>, path: String): Result<List<{row}>> {{\n{all_arms}        return Err(sql.DbError(sql.DbErrorKind.Mapping, \"`{row}` has no relation `$path`\"))\n    }}\n\n    pub fun query(): sql.Query<{row}> = sql.Query(db, \"{table}\", \"{cols}\", {{ rows -> sql.decodeAll<{row}>(rows) }}, {{ xs, path -> __loadAll(xs, path) }})\n"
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
        let ps = params_of(&fun);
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
                    errors.push((at, format!("`{fname}`: {m}")));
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
            match derive(&fname, &row, &table, &rt.fields, &qps, &proj) {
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
        methods.push(format!("{sig} {{\n        {made}\n    }}\n"));
    }
    methods.extend(loaders.functions);
    Ok(format!(
        "\n// Generated for `@Repository` on `{name}` (chapter 24.6).\npub class {name}Impl(pub db: sql.Database) : {name} {{\n{}}}\n",
        methods.join("\n")
    ))
}

/// The bodies of inserting and updating one row `x` of `row` in `table`.
fn write_bodies(row: &str, table: &str, fields: &[Field], k: usize) -> (String, String) {
    let id = &fields[k].name;
    let cols: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    let all = cols.join(", ");
    let marks = |n: usize| vec!["?"; n].join(", ");
    let others: Vec<usize> = (0..fields.len()).filter(|i| *i != k).collect();
    let other_cols: Vec<&str> = others.iter().map(|i| cols[*i]).collect();
    let other_vals: Vec<String> = others.iter().map(|i| format!("v[{i}]")).collect();
    let all_vals: Vec<String> = (0..fields.len()).map(|i| format!("v[{i}]")).collect();
    let sets: Vec<String> = other_cols.iter().map(|c| format!("{c} = ?")).collect();
    let by_id = format!("select {all} from {table} where {id} = ?");
    let version = fields.iter().position(|f| f.version);
    let update = match version {
        // `@Version`: the update needs the version read, and bumps it.
        Some(vk) => {
            let vals: Vec<String> = others
                .iter()
                .map(|i| {
                    if *i == vk {
                        format!("sql.SqlValue.Integer(x.{} + 1)", fields[vk].path)
                    } else {
                        format!("v[{i}]")
                    }
                })
                .collect();
            format!(
                "let v = sql.values(x)\n        let n = sql.changed(db, \"update {table} set {} where {id} = ? and {ver} = ?\", [{}, v[{k}], v[{vk}]])?\n        if n == 0 {{\n            if sql.exists(db, \"select {id} from {table} where {id} = ?\", [v[{k}]])? {{\n                return Err(sql.DbError(sql.DbErrorKind.Conflict, \"the row of `{table}` with the key ${{v[{k}].show()}} was changed since it was read\"))\n            }}\n            return Err(sql.DbError(sql.DbErrorKind.NotFound, \"no row of `{table}` has the key ${{v[{k}].show()}}\"))\n        }}\n        return Ok(())",
                sets.join(", "),
                vals.join(", "),
                ver = fields[vk].name
            )
        }
        None => format!(
            "let v = sql.values(x)\n        let n = sql.changed(db, \"update {table} set {} where {id} = ?\", [{}v[{k}]])?\n        if n == 0 {{\n            return Err(sql.DbError(sql.DbErrorKind.NotFound, \"no row of `{table}` has the key ${{v[{k}].show()}}\"))\n        }}\n        return Ok(())",
            sets.join(", "),
            other_vals.iter().map(|v| format!("{v}, ")).collect::<String>()
        ),
    };
    let insert = if fields[k].generated {
        format!(
            "let v = sql.values(x)\n        let key = sql.inserted(db, \"insert into {table} ({}) values ({})\", [{}], \"{id}\")?\n        return Ok(sql.exactlyOne<{row}>(db, \"{by_id}\", [sql.SqlValue.Integer(key)])?)",
            other_cols.join(", "),
            marks(others.len()),
            other_vals.join(", ")
        )
    } else {
        format!(
            "let v = sql.values(x)\n        sql.changed(db, \"insert into {table} ({all}) values ({})\", [{}])?\n        return Ok(x)",
            marks(fields.len()),
            all_vals.join(", ")
        )
    };
    (insert, update)
}

fn crud_methods(row: &str, key: &str, table: &str, fields: &[Field], k: usize, owned: bool) -> String {
    let id = &fields[k].name;
    let cols: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    let all = cols.join(", ");
    let by_id = format!("select {all} from {table} where {id} = ?");
    let (insert, update) = write_bodies(row, table, fields, k);
    let ty = upper_first(row);
    // With owned relations, the rows of the aggregate are written after
    // the row itself, and deleted before it.
    let (insert, update, saved_update, drop_one, drop_all) = if owned {
        (
            format!("let saved = __insert{ty}(x)?\n        return Ok(__owned{ty}(x, saved)?)"),
            format!("__update{ty}(x)?\n        __owned{ty}(x, x)?\n        return Ok(())"),
            format!("__update{ty}(x)?\n            return Ok(__owned{ty}(x, x)?)"),
            format!("__dropOwned{ty}([sql.toValue(id)])?\n        "),
            format!(
                "var keys: List<sql.SqlValue> = []\n        for i in ids {{\n            keys.add(sql.toValue(i))\n        }}\n        if keys.count > 0 {{\n            __dropOwned{ty}(keys)?\n        }}\n        "
            ),
        )
    } else {
        (insert, update, "update(x)?\n            return Ok(x)".to_string(), String::new(), String::new())
    };
    let row_fns = if owned {
        let (i, u) = write_bodies(row, table, fields, k);
        format!(
            "\n    fun __insert{ty}(x: {row}): Result<{row}> {{\n        {i}\n    }}\n\n    fun __update{ty}(x: {row}): Result<Unit> {{\n        {u}\n    }}\n"
        )
    } else {
        String::new()
    };
    format!(
        r#"    pub fun find(id: {key}): Result<{row}?> {{
        return Ok(sql.one<{row}>(db, "{by_id}", [sql.toValue(id)])?)
    }}

    pub fun get(id: {key}): Result<{row}> {{
        return Ok(sql.exactlyOne<{row}>(db, "{by_id}", [sql.toValue(id)])?)
    }}

    pub fun all(): Result<List<{row}>> {{
        return Ok(sql.list<{row}>(db, "select {all} from {table} order by {id}", [])?)
    }}

    pub fun insert(x: {row}): Result<{row}> {{
        {insert}
    }}

    pub fun update(x: {row}): Result<Unit> {{
        {update}
    }}

    pub fun save(x: {row}): Result<{row}> {{
        let v = sql.values(x)
        if sql.exists(db, "select {id} from {table} where {id} = ?", [v[{k}]])? {{
            {saved_update}
        }}
        return insert(x)
    }}

    pub fun delete(id: {key}): Result<Bool> {{
        {drop_one}return Ok(sql.changed(db, "delete from {table} where {id} = ?", [sql.toValue(id)])? > 0)
    }}

    pub fun count(): Result<Int> {{
        return Ok(sql.number(db, "select count(*) from {table}", [])?)
    }}

    pub fun exists(id: {key}): Result<Bool> {{
        return Ok(sql.exists(db, "select {id} from {table} where {id} = ?", [sql.toValue(id)])?)
    }}

    pub fun insertAll(xs: List<{row}>): Result<List<{row}>> {{
        var out: List<{row}> = []
        for x in xs {{
            out.add(insert(x)?)
        }}
        return Ok(out)
    }}

    pub fun deleteAll(ids: List<{key}>): Result<Int> {{
        {drop_all}return Ok(sql.changed(db, "delete from {table} where {id} in (?)", [sql.toValue(ids)])?)
    }}
{row_fns}"#,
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
        let drop_gone = if deeper { format!("\n            __dropOwned{cty}(goneKeys)?") } else { String::new() };
        let sync = format!(
            "        var goneRows = sql.Rows([], [])\n        if keys.count == 0 {{\n            goneRows = db.query(\"select {cid} from {ctable} where {by} = ?\", [key])?\n        }} else {{\n            goneRows = db.query(\"select {cid} from {ctable} where {by} = ? and {cid} not in (?)\", [key, sql.SqlValue.Many(keys)])?\n        }}\n        var goneKeys: List<sql.SqlValue> = []\n        for g in goneRows.rows {{\n            goneKeys.add(g[0])\n        }}\n        if goneKeys.count > 0 {{{drop_gone}\n            sql.changed(db, \"delete from {ctable} where {cid} in (?)\", [sql.SqlValue.Many(goneKeys)])?\n        }}\n"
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
                "    let below{cty} = db.query(\"select {cid} from {ctable} where {by} in (?)\", [sql.SqlValue.Many(keys)])?\n    var keys{cty}: List<sql.SqlValue> = []\n    for g in below{cty}.rows {{\n        keys{cty}.add(g[0])\n    }}\n    if keys{cty}.count > 0 {{\n        __dropOwned{cty}(keys{cty})?\n    }}\n"
            )
        } else {
            String::new()
        };
        drop.push_str(&format!(
            "{drop_deeper}    sql.changed(db, \"delete from {ctable} where {by} in (?)\", [sql.SqlValue.Many(keys)])?\n"
        ));
        if !seen.iter().any(|s| *s == format!("save {target}")) {
            seen.push(format!("save {target}"));
            let (ins, upd) = write_bodies(&target, &ctable, &ct.fields, ck);
            let after = if deeper { format!("return Ok(__owned{cty}(x, saved)?)") } else { "return Ok(saved)".into() };
            out.push(format!(
                "    fun __insert{cty}(x: {target}): Result<{target}> {{\n        {ins}\n    }}\n\n    fun __update{cty}(x: {target}): Result<Unit> {{\n        {upd}\n    }}\n\n    fun __saveOwned{cty}(x: {target}): Result<{target}> {{\n        var saved = x\n        if sql.exists(db, \"select {cid} from {ctable} where {cid} = ?\", [sql.toValue(x.{cpath})])? {{\n            __update{cty}(x)?\n        }} else {{\n            saved = __insert{cty}(x)?\n        }}\n        {after}\n    }}\n"
            ));
        }
        owned_functions(&target, &ct, files, out, seen)?;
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
        if !side.fields.iter().any(|f| f.name == r.by) {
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
            let f = self.relation(row, &rt, r, subs, files)?;
            calls.push_str(&format!("        out = {f}(out)?\n"));
        }
        let name = format!("__load{}", self.functions.len());
        self.names.insert(key, name.clone());
        self.functions.push(format!(
            "    fun {name}(xs: List<{row}>): Result<List<{row}>> {{\n        var out = xs\n{calls}        return Ok(out)\n    }}\n"
        ));
        Ok(name)
    }

    fn relation(
        &mut self,
        row: &str,
        rt: &RowType,
        r: &Relation,
        subs: &[String],
        files: &[Parse],
    ) -> Result<String, String> {
        let target = r.target();
        let t =
            row_type(files, &target).ok_or_else(|| format!("`{target}` is not a value or class of this program"))?;
        let table = t.table.clone().unwrap_or_default();
        let cols = t.fields.iter().map(|f| f.name.clone()).collect::<Vec<_>>().join(", ");
        let deeper = if subs.is_empty() { None } else { Some(self.node(&target, subs, files)?) };
        if r.kind == "ManyToMany" {
            let id = rt.id().map(|f| f.path.clone()).unwrap_or_default();
            let tid = t.id().map(|f| f.name.clone()).unwrap_or_default();
            let tpath = t.id().map(|f| f.path.clone()).unwrap_or_default();
            let args: Vec<String> = rt
                .order
                .iter()
                .map(|f| if *f == r.field { format!("{f} = sql.loaded(mine)") } else { format!("{f} = x.{f}") })
                .collect();
            let deeper = deeper.map(|d| format!("        found = {d}(found)?\n")).unwrap_or_default();
            let name = format!("__load{}", self.functions.len());
            self.functions.push(format!(
                r#"    fun {name}(xs: List<{row}>): Result<List<{row}>> {{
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
            found = sql.list<{target}>(db, "select {cols} from {table} where {tid} in (?)", [sql.SqlValue.Many(others)])?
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
        let deeper = deeper.map(|d| format!("        found = {d}(found)?\n")).unwrap_or_default();
        let name = format!("__load{}", self.functions.len());
        self.functions.push(format!(
            r#"    fun {name}(xs: List<{row}>): Result<List<{row}>> {{
        if xs.count == 0 {{
            return Ok(xs)
        }}
        var keys: List<sql.SqlValue> = []
        for x in xs {{
            keys.add(sql.toValue(x.{key_of_row}))
        }}
        var found = sql.list<{target}>(db, "select {cols} from {table} where {column} in (?)", [sql.SqlValue.Many(keys)])?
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

/// `dovy db diff` (24.6): the statements that bring the schema built from
/// the migrations to the mapped types of `files`: a table for each
/// `@Table` type and `@ManyToMany` link that has none, and the columns
/// missing, renamed (`@Renamed("old")`) or no longer mapped, the last
/// as a comment, since dropping data is a decision to write by hand.
pub(crate) fn diff(files: &[Parse], schema: &crate::schema::Schema) -> Vec<String> {
    let mut out = Vec::new();
    let mut made: Vec<String> = Vec::new();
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
                let (kind, nullable) = sql_type(&f.ty);
                let mut c = format!("{} {kind}", f.name);
                if f.id {
                    c.push_str(" primary key");
                } else if !nullable {
                    c.push_str(" not null");
                }
                c
            };
            match schema.table(&table) {
                None => {
                    let cols: Vec<String> = rt.fields.iter().map(column).collect();
                    out.push(format!("create table {table} ({});", cols.join(", ")));
                }
                Some(t) => {
                    for (old, new) in &renamed {
                        if t.columns.iter().any(|c| c.eq_ignore_ascii_case(old))
                            && !t.columns.iter().any(|c| c.eq_ignore_ascii_case(new))
                        {
                            out.push(format!("alter table {table} rename column {old} to {new};"));
                        }
                    }
                    for f in &rt.fields {
                        let renamed_here = renamed
                            .iter()
                            .any(|(old, new)| *new == f.name && t.columns.iter().any(|c| c.eq_ignore_ascii_case(old)));
                        if !renamed_here && !t.columns.iter().any(|c| c.eq_ignore_ascii_case(&f.name)) {
                            let (kind, _) = sql_type(&f.ty);
                            out.push(format!("alter table {table} add column {} {kind};", f.name));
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
            for r in rt.rels.iter().filter(|r| r.kind == "ManyToMany") {
                if schema.table(&r.through).is_none() && !made.contains(&r.through) {
                    made.push(r.through.clone());
                    out.push(format!(
                        "create table {} ({} integer not null, {} integer not null);",
                        r.through, r.by, r.to
                    ));
                }
            }
        }
    }
    out
}

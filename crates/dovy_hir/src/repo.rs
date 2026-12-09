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
}

struct RowType {
    table: Option<String>,
    fields: Vec<Field>,
}

fn name_of(node: &SyntaxNode) -> Option<String> {
    node.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string())
}

/// The value or class named `name` in any of `files`, with its table and
/// fields.
fn row_type(files: &[Parse], name: &str) -> Option<RowType> {
    for parse in files {
        for decl in parse.tree().decls() {
            if !matches!(decl.kind(), VALUE_DECL | CLASS_DECL) || name_of(&decl).as_deref() != Some(name) {
                continue;
            }
            let table = annotation_named(&decl, "Table").and_then(|a| annotation_string(&a));
            let mut fields = Vec::new();
            let header = decl.children().find(|n| n.kind() == HEADER);
            for f in header.iter().flat_map(|h| h.children()).filter(|n| matches!(n.kind(), FIELD | PARAM)) {
                let Some(fname) = name_of(&f) else { continue };
                let ty = f.children().find(is_type).map(|t| t.text().to_string()).unwrap_or_default();
                let id = annotation_named(&f, "Id");
                let generated =
                    id.as_ref().is_some_and(|a| a.text().to_string().replace(' ', "").contains("generated=true"));
                fields.push(Field { name: fname, ty, id: id.is_some(), generated });
            }
            return Some(RowType { table, fields });
        }
    }
    None
}

fn is_type(n: &SyntaxNode) -> bool {
    format!("{:?}", n.kind()).ends_with("_TYPE")
}

/// The text of a string literal as it is read: escapes undone.
fn unescape(raw: &str) -> String {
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

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn distance(a: &str, b: &str) -> usize {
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
fn literal(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$")
}

/// The type `T` of `Result<T>` or `Result<T, E>`, as written.
fn result_ok(text: &str) -> Option<String> {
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
        Shape::Optional(e) => format!("return Ok(sql.one<{e}>(db, \"{sql}\", {params}, {first})?)"),
        Shape::One(e) => format!("return Ok(sql.exactlyOne<{e}>(db, \"{sql}\", {params})?)"),
        Shape::Int if select => format!("return Ok(sql.number(db, \"{sql}\", {params})?)"),
        Shape::Int => format!("return Ok(sql.changed(db, \"{sql}\", {params})?)"),
        Shape::Bool => format!("return Ok(sql.exists(db, \"{sql}\", {params})?)"),
        Shape::Unit => format!("sql.changed(db, \"{sql}\", {params})?\n        return Ok(())"),
    }
}

/// A parameter of a method: its name and type, as written.
struct Param {
    name: String,
    ty: String,
    text: String,
}

fn params_of(fun: &SyntaxNode) -> Vec<Param> {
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

const OPERATORS: [&str; 24] = [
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
    params: Vec<String>,
    first: bool,
    verb: &'static str,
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
    let verbs: [(&str, &'static str); 8] = [
        ("find", "find"),
        ("get", "get"),
        ("read", "find"),
        ("query", "find"),
        ("count", "count"),
        ("exists", "exists"),
        ("delete", "delete"),
        ("remove", "delete"),
    ];
    let Some((prefix, verb)) = verbs.iter().find(|(p, _)| name.starts_with(p)) else {
        return Err(format!(
            "`{name}` is not a query: a method without `@Query` is named for one, as in `findByTitle`; give it `@Query` or rename it"
        ));
    };
    let mut rest = &name[prefix.len()..];
    let mut distinct = false;
    let mut limit: Option<usize> = None;
    let mut first = false;
    if let Some(r) = rest.strip_prefix("Distinct") {
        distinct = true;
        rest = r;
    }
    for word in ["First", "Top"] {
        if let Some(r) = rest.strip_prefix(word) {
            let digits: String = r.chars().take_while(char::is_ascii_digit).collect();
            limit = Some(digits.parse().unwrap_or(1));
            first = true;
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
    let conds = if let Some(c) = conds.strip_prefix("By") {
        c
    } else if conds == "All" || conds.is_empty() {
        ""
    } else {
        return Err(format!("`{name}`: expected `By` and the fields to look for, after `{prefix}`"));
    };
    let (conds, all_ignore) = match conds.strip_suffix("AllIgnoreCase") {
        Some(c) => (c, true),
        None => (conds, false),
    };
    let mut by_len: Vec<&Field> = fields.iter().collect();
    by_len.sort_by_key(|f| std::cmp::Reverse(f.name.len()));
    let mut wheres = String::new();
    let mut bound: Vec<String> = Vec::new();
    let mut next = 0usize;
    let mut pos = 0usize;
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
    while pos < conds.len() {
        let here = &conds[pos..];
        let Some(field) = by_len.iter().find(|f| here.starts_with(&upper_first(&f.name))) else {
            return Err(unknown_field(name, here, row, fields));
        };
        pos += field.name.len();
        let after = &conds[pos..];
        let op = OPERATORS
            .iter()
            .find(|op| {
                after.strip_prefix(*op).is_some_and(|r| {
                    let r = r.strip_prefix("IgnoreCase").unwrap_or(r);
                    r.is_empty() || r.starts_with("And") || r.starts_with("Or")
                })
            })
            .ok_or_else(|| format!("`{name}`: cannot read what follows `{}`: `{after}`", field.name))?;
        pos += op.len();
        let mut ignore = all_ignore;
        if conds[pos..].starts_with("IgnoreCase") {
            pos += "IgnoreCase".len();
            ignore = true;
        }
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
        let r = &conds[pos..];
        if let Some(r2) = r.strip_prefix("And") {
            wheres.push_str(" and ");
            pos = conds.len() - r2.len();
        } else if let Some(r2) = r.strip_prefix("Or") {
            wheres.push_str(" or ");
            pos = conds.len() - r2.len();
        } else if !r.is_empty() {
            return Err(format!("`{name}`: expected `And` or `Or` before `{r}`"));
        }
    }
    if next != params.len() {
        return Err(format!("`{name}`: its name takes {next} parameter(s), and it has {}", params.len()));
    }
    let mut orders = Vec::new();
    let mut o = order;
    while !o.is_empty() {
        let Some(field) = by_len.iter().find(|f| o.starts_with(&upper_first(&f.name))) else {
            return Err(unknown_field(name, o, row, fields));
        };
        o = &o[field.name.len()..];
        if let Some(r) = o.strip_prefix("Desc") {
            orders.push(format!("{} desc", field.name));
            o = r;
        } else {
            orders.push(field.name.clone());
            o = o.strip_prefix("Asc").unwrap_or(o);
        }
    }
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
    Ok(Derived { sql, params: bound, first, verb })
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
        "trait Inherited {{\n    fun find(id: {key}): Result<{row}?>\n    fun get(id: {key}): Result<{row}>\n    fun all(): Result<List<{row}>>\n    fun insert(x: {row}): Result<{row}>\n    fun update(x: {row}): Result<Unit>\n    fun save(x: {row}): Result<{row}>\n    fun delete(id: {key}): Result<Bool>\n    fun count(): Result<Int>\n    fun exists(id: {key}): Result<Bool>\n    fun insertAll(xs: List<{row}>): Result<List<{row}>>\n    fun deleteAll(ids: List<{key}>): Result<Int>\n}}\n"
    )
}

/// The parent a repository trait names: whether it is `Crud`, its row type
/// and its key, as written.
fn parent_of(decl: &SyntaxNode) -> Option<(bool, String, String)> {
    let mut found = None;
    for parent in decl.children().filter(|n| n.kind() == PARENTS).flat_map(|p| p.children()) {
        let Some(path) = parent.descendants().find(|n| n.kind() == PATH) else { continue };
        let last = path.children().filter(|n| n.kind() == NAME_REF).last().map(|n| n.text().to_string());
        let kind = match last.as_deref() {
            Some("Crud") => true,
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
        match parent_of(&decl) {
            Some((true, row, key)) if row_type(files, &row).is_some() => {
                inherited.push((name.clone(), crud_signatures(&row, &key)))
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
    if crud {
        let k = id.ok_or_else(|| format!("`Crud` needs the key of `{row}`: mark one field `@Id`"))?;
        methods.push(crud_methods(&row, &key, &table, &rt.fields, k));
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
        let Some(ok) = result_ok(&ret) else {
            fail!((at, format!("`{fname}` returns a `Result`, since a query can fail")));
        };
        let sh = shape(&ok);
        let made = if let Some(q) = annotation_named(&fun, "Query") {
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
            let select = sql.trim_start().to_lowercase().starts_with("select");
            run(&sh, &unescape(&sql), &bound, false, select)
        } else {
            let proj = match &sh {
                Shape::List(e) | Shape::Optional(e) | Shape::One(e) if *e != row => {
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
            match derive(&fname, &row, &table, &rt.fields, &ps, &proj) {
                Ok(d) => {
                    let fits = matches!(
                        (d.verb, &sh),
                        ("count", Shape::Int)
                            | ("exists", Shape::Bool)
                            | ("delete", Shape::Int | Shape::Unit)
                            | ("find", Shape::List(_) | Shape::Optional(_))
                            | ("get", Shape::One(_) | Shape::List(_))
                    );
                    if !fits {
                        let want = match d.verb {
                            "count" => "`Result<Int>`",
                            "exists" => "`Result<Bool>`",
                            "delete" => "`Result<Int>` or `Result<Unit>`",
                            "get" => &format!("`Result<{row}>`"),
                            _ => &format!("`Result<{row}?>` or `Result<List<{row}>>`"),
                        };
                        fail!((at, format!("`{fname}`: a `{}` query returns {want}, not `{ret}`", d.verb)));
                    }
                    run(&sh, &d.sql, &d.params, d.first, !matches!(d.verb, "delete"))
                }
                Err(message) => {
                    fail!((at, message));
                }
            }
        };
        methods.push(format!("{sig} {{\n        {made}\n    }}\n"));
    }
    Ok(format!(
        "\n// Generated for `@Repository` on `{name}` (chapter 24.6).\npub class {name}Impl(pub db: sql.Database) : {name} {{\n{}}}\n",
        methods.join("\n")
    ))
}

fn crud_methods(row: &str, key: &str, table: &str, fields: &[Field], k: usize) -> String {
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
    let insert = if fields[k].generated {
        format!(
            "let v = sql.values(x)\n        let key = sql.inserted(db, \"insert into {table} ({}) values ({})\", [{}])?\n        return Ok(sql.exactlyOne<{row}>(db, \"{by_id}\", [sql.SqlValue.Integer(key)])?)",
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
        let v = sql.values(x)
        let n = sql.changed(db, "update {table} set {sets} where {id} = ?", [{others}v[{k}]])?
        if n == 0 {{
            return Err(sql.DbError(sql.DbErrorKind.NotFound, "no row of `{table}` has the key ${{v[{k}].show()}}"))
        }}
        return Ok(())
    }}

    pub fun save(x: {row}): Result<{row}> {{
        let v = sql.values(x)
        if sql.exists(db, "select {id} from {table} where {id} = ?", [v[{k}]])? {{
            update(x)?
            return Ok(x)
        }}
        return insert(x)
    }}

    pub fun delete(id: {key}): Result<Bool> {{
        return Ok(sql.changed(db, "delete from {table} where {id} = ?", [sql.toValue(id)])? > 0)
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
        return Ok(sql.changed(db, "delete from {table} where {id} in (?)", [sql.toValue(ids)])?)
    }}
"#,
        sets = sets.join(", "),
        others = other_vals.iter().map(|v| format!("{v}, ")).collect::<String>(),
    )
}

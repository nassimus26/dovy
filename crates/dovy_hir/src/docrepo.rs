// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Document repositories (chapter 24.6): a `@Repository` trait that
//! extends `docs.DocumentRepository<T, K>`, for a type with
//! `@Collection("name")`, gets a class `<Trait>Impl(db: mongo.MongoDatabase)`
//! written at the end of its file. A method whose name reads as a query
//! (`findByAuthorNameOrderByViewsDesc`) gets a MongoDB filter written from
//! its name and checked against the fields of the type, nested values and
//! lists included (`author.name`), at compile time. The class calls the
//! `docs` package.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode, TextRange};

use crate::repo::{OPERATORS, Param, closest_field_name, is_type, literal, name_of, params_of, result_ok, upper_first};
use crate::web::{annotation_named, annotation_string};

/// A field of a document, at any depth: the word that names it in a
/// method name (`authorName`), its path (`author.name`, `_id` for the
/// key) and its type, with the element type of a list.
struct DocField {
    word: String,
    path: String,
    ty: String,
    elem: Option<String>,
}

/// The row type and key of `DocumentRepository<T, K>` among a trait's
/// parents.
pub(crate) fn parent(decl: &SyntaxNode) -> Option<(String, String)> {
    for parent in decl.children().filter(|n| n.kind() == PARENTS).flat_map(|p| p.children()) {
        let Some(path) = parent.descendants().find(|n| n.kind() == PATH) else { continue };
        let last = path.children().filter(|n| n.kind() == NAME_REF).last().map(|n| n.text().to_string());
        if last.as_deref() != Some("DocumentRepository") {
            continue;
        }
        let args: Vec<String> = parent
            .descendants()
            .find(|n| n.kind() == TYPE_ARGS)
            .map(|a| a.children().filter(is_type).map(|t| t.text().to_string()).collect())
            .unwrap_or_default();
        if args.len() == 2 {
            return Some((args[0].clone(), args[1].clone()));
        }
    }
    None
}

/// The members `DocumentRepository<row, key>` gives the trait.
pub(crate) fn signatures(row: &str, key: &str) -> String {
    format!(
        "trait Inherited {{\n    fun find(id: {key}): Result<{row}?>\n    fun get(id: {key}): Result<{row}>\n    fun all(): Result<List<{row}>>\n    fun insert(x: {row}): Result<{row}>\n    fun update(x: {row}): Result<Unit>\n    fun save(x: {row}): Result<{row}>\n    fun delete(id: {key}): Result<Bool>\n    fun count(): Result<Int>\n    fun exists(id: {key}): Result<Bool>\n    fun insertAll(xs: List<{row}>): Result<List<{row}>>\n    fun deleteAll(ids: List<{key}>): Result<Int>\n    fun patch(id: {key}, changes: docs.Changes): Result<Bool>\n    fun findByExample(example: mongo.Document): Result<List<{row}>>\n}}\n"
    )
}

fn decl_named(files: &[Parse], name: &str) -> Option<SyntaxNode> {
    files.iter().find_map(|p| {
        p.tree().decls().find(|d| matches!(d.kind(), VALUE_DECL | CLASS_DECL) && name_of(d).as_deref() == Some(name))
    })
}

/// The fields of the type `name`, and of the values and lists of values it
/// holds, each under `word` and `path`.
fn fields_of(files: &[Parse], name: &str, word: &str, path: &str, depth: usize, out: &mut Vec<DocField>) {
    let Some(decl) = decl_named(files, name) else { return };
    let header = decl.children().find(|n| n.kind() == HEADER);
    for f in header.iter().flat_map(|h| h.children()).filter(|n| matches!(n.kind(), FIELD | PARAM)) {
        let Some(fname) = name_of(&f) else { continue };
        let ty = f.children().find(is_type).map(|t| t.text().to_string()).unwrap_or_default();
        let base = ty.trim().trim_end_matches('?').trim().to_string();
        let elem = base.strip_prefix("List<").and_then(|e| e.strip_suffix('>')).map(|e| e.trim().to_string());
        let w = if word.is_empty() { fname.clone() } else { format!("{word}{}", upper_first(&fname)) };
        let p = if depth == 0 && annotation_named(&f, "Id").is_some() {
            "_id".to_string()
        } else if path.is_empty() {
            fname.clone()
        } else {
            format!("{path}.{fname}")
        };
        out.push(DocField { word: w.clone(), path: p.clone(), ty: base.clone(), elem: elem.clone() });
        let inner = elem.clone().unwrap_or(base.clone());
        if depth < 4 && decl_named(files, &inner).is_some() {
            fields_of(files, &inner, &w, &p, depth + 1, out);
        }
    }
}

/// What a query derived from a name gives: its filter, sort and limit, as
/// Dovy expressions, and its verb.
struct DocQuery {
    filter: String,
    sort: String,
    limit: usize,
    first: bool,
    verb: &'static str,
}

fn derive(name: &str, row: &str, fields: &[DocField], params: &[Param]) -> Result<DocQuery, String> {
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
            "`{name}` is not a query: a method of a document repository is named for one, as in `findByTitle`"
        ));
    };
    let mut rest = &name[prefix.len()..];
    let mut limit = 0usize;
    let mut first = false;
    if rest.starts_with("Distinct") {
        return Err(format!("`{name}`: a document repository has no `Distinct`"));
    }
    for word in ["First", "Top"] {
        if let Some(r) = rest.strip_prefix(word) {
            let digits: String = r.chars().take_while(char::is_ascii_digit).collect();
            limit = digits.parse().unwrap_or(1);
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
    let mut by_len: Vec<&DocField> = fields.iter().collect();
    by_len.sort_by_key(|f| std::cmp::Reverse(f.word.len()));
    let unknown = |here: &str| {
        let mut end = here.len();
        for cut in ["And", "Or", "OrderBy"].iter().chain(OPERATORS.iter().filter(|o| !o.is_empty())) {
            if let Some(i) = here[1.min(here.len())..].find(cut) {
                end = end.min(i + 1);
            }
        }
        let word = &here[..end];
        let mut lower = word.to_string();
        if let Some(f) = lower.get_mut(0..1) {
            f.make_ascii_lowercase();
        }
        let words: Vec<String> = fields.iter().map(|f| f.word.clone()).collect();
        match closest_field_name(word, &words) {
            Some(s) => format!("`{name}`: `{row}` has no field `{lower}`; did you mean `{s}`?"),
            None => format!("`{name}`: `{row}` has no field `{lower}`"),
        }
    };
    let mut groups: Vec<Vec<String>> = vec![Vec::new()];
    let mut next = 0usize;
    let mut pos = 0usize;
    while pos < conds.len() {
        let here = &conds[pos..];
        let Some(field) = by_len.iter().find(|f| here.starts_with(&upper_first(&f.word))) else {
            return Err(unknown(here));
        };
        pos += field.word.len();
        let after = &conds[pos..];
        let Some(op) = OPERATORS.iter().find(|op| {
            after.strip_prefix(*op).is_some_and(|r| {
                let r = r.strip_prefix("IgnoreCase").unwrap_or(r);
                r.is_empty() || r.starts_with("And") || r.starts_with("Or")
            })
        }) else {
            // A nested value's word, followed by a field it has not.
            if fields.iter().any(|f| f.path.starts_with(&format!("{}.", field.path))) {
                return Err(unknown(here));
            }
            return Err(format!("`{name}`: cannot read what follows `{}`: `{after}`", field.word));
        };
        pos += op.len();
        let mut ignore = all_ignore;
        if conds[pos..].starts_with("IgnoreCase") {
            pos += "IgnoreCase".len();
            ignore = true;
        }
        let path = literal(&field.path);
        let mut take = |want: &str| -> Result<String, String> {
            let Some(p) = params.get(next) else {
                return Err(format!(
                    "`{name}`: `{op}` on `{}` needs a parameter, and there are {} only",
                    field.word,
                    params.len(),
                    op = if op.is_empty() { "=" } else { op }
                ));
            };
            next += 1;
            if p.ty.trim().trim_end_matches('?').trim() != want {
                return Err(format!(
                    "`{name}`: the parameter `{}` has the type `{}`, and `{op}` on `{}` takes a `{want}`",
                    p.name,
                    p.ty,
                    field.word,
                    op = if op.is_empty() { "=" } else { op }
                ));
            }
            Ok(p.name.clone())
        };
        let value = |p: &str| {
            if field.path == "_id" { format!("docs.key({p})") } else { format!("docs.value({p})") }
        };
        if ignore && field.ty != "String" {
            return Err(format!(
                "`{name}`: `IgnoreCase` is for a `String` field, and `{}` is a `{}`",
                field.word, field.ty
            ));
        }
        let group = groups.last_mut().unwrap();
        match *op {
            "" | "Is" | "Equals" | "Not" => {
                let p = take(&field.ty)?;
                let negate = *op == "Not";
                group.push(if ignore {
                    format!("docs.matching(\"{path}\", {p}, true, true, true, {negate})")
                } else if negate {
                    format!("docs.compare(\"{path}\", \"ne\", {})", value(&p))
                } else {
                    format!("docs.equal(\"{path}\", {})", value(&p))
                });
            }
            "LessThan" | "LessThanEqual" | "GreaterThan" | "GreaterThanEqual" | "Before" | "After" => {
                let p = take(&field.ty)?;
                let m = match *op {
                    "LessThan" | "Before" => "lt",
                    "LessThanEqual" => "lte",
                    "GreaterThan" | "After" => "gt",
                    _ => "gte",
                };
                group.push(format!("docs.compare(\"{path}\", \"{m}\", {})", value(&p)));
            }
            "Between" => {
                let a = take(&field.ty)?;
                let b = take(&field.ty)?;
                group.push(format!("docs.compare(\"{path}\", \"gte\", {})", value(&a)));
                group.push(format!("docs.compare(\"{path}\", \"lte\", {})", value(&b)));
            }
            "In" | "NotIn" => {
                let p = take(&format!("List<{}>", field.ty))?;
                let m = if *op == "In" { "in" } else { "nin" };
                let v = if field.path == "_id" { format!("docs.keys({p})") } else { format!("docs.value({p})") };
                group.push(format!("docs.compare(\"{path}\", \"{m}\", {v})"));
            }
            "Containing" | "NotContaining" if field.elem.is_some() => {
                let p = take(field.elem.as_deref().unwrap())?;
                group.push(if *op == "Containing" {
                    format!("docs.equal(\"{path}\", docs.value({p}))")
                } else {
                    format!("docs.compare(\"{path}\", \"ne\", docs.value({p}))")
                });
            }
            "Containing" | "NotContaining" | "StartingWith" | "EndingWith" => {
                if field.ty != "String" {
                    return Err(format!(
                        "`{name}`: `{op}` is for a `String` or list field, and `{}` is a `{}`",
                        field.word, field.ty
                    ));
                }
                let p = take("String")?;
                let (start, end) = match *op {
                    "StartingWith" => (true, false),
                    "EndingWith" => (false, true),
                    _ => (false, false),
                };
                let negate = *op == "NotContaining";
                group.push(format!("docs.matching(\"{path}\", {p}, {start}, {end}, {ignore}, {negate})"));
            }
            "Like" | "NotLike" => {
                return Err(format!(
                    "`{name}`: a document store has no `{op}`; use `Containing`, `StartingWith` or `EndingWith`"
                ));
            }
            "IsNull" => group.push(format!("docs.isNull(\"{path}\", false)")),
            "IsNotNull" | "NotNull" => group.push(format!("docs.isNull(\"{path}\", true)")),
            "True" | "False" => {
                if field.ty != "Bool" {
                    return Err(format!(
                        "`{name}`: `{op}` is for a `Bool` field, and `{}` is a `{}`",
                        field.word, field.ty
                    ));
                }
                group.push(format!("docs.equal(\"{path}\", docs.value({}))", op.to_lowercase()));
            }
            _ => unreachable!(),
        }
        let r = &conds[pos..];
        if let Some(r2) = r.strip_prefix("And") {
            pos = conds.len() - r2.len();
        } else if let Some(r2) = r.strip_prefix("Or") {
            groups.push(Vec::new());
            pos = conds.len() - r2.len();
        } else if !r.is_empty() {
            return Err(format!("`{name}`: expected `And` or `Or` before `{r}`"));
        }
    }
    if next != params.len() {
        return Err(format!("`{name}`: its name takes {next} parameter(s), and it has {}", params.len()));
    }
    let mut keys = Vec::new();
    let mut o = order;
    while !o.is_empty() {
        let Some(field) = by_len.iter().find(|f| o.starts_with(&upper_first(&f.word))) else {
            return Err(unknown(o));
        };
        o = &o[field.word.len()..];
        let dir = if let Some(r) = o.strip_prefix("Desc") {
            o = r;
            -1
        } else {
            o = o.strip_prefix("Asc").unwrap_or(o);
            1
        };
        keys.push(format!("(\"{}\", {dir})", literal(&field.path)));
    }
    let and = |g: &Vec<String>| format!("docs.allOf([{}])", g.join(", "));
    let filter = if groups.len() == 1 {
        and(&groups[0])
    } else {
        format!("docs.anyOf([{}])", groups.iter().map(and).collect::<Vec<_>>().join(", "))
    };
    let sort = if keys.is_empty() { "null".to_string() } else { format!("docs.sortBy([{}])", keys.join(", ")) };
    Ok(DocQuery { filter, sort, limit, first, verb })
}

pub(crate) fn repository(
    decl: &SyntaxNode,
    name: &str,
    row: &str,
    key: &str,
    parse: &Parse,
    files: &[Parse],
    errors: &mut Vec<(TextRange, String)>,
) -> Result<String, String> {
    let text = parse.syntax().text().to_string();
    for pkg in ["docs", "mongo"] {
        if !text.lines().any(|l| {
            let l = l.trim();
            l == format!("import {pkg}")
                || l.starts_with(&format!("import {pkg}."))
                || l.starts_with(&format!("import {pkg} "))
        }) {
            return Err("import `docs` and `mongo`, whose functions its generated code calls".to_string());
        }
    }
    let rd = decl_named(files, row)
        .ok_or_else(|| format!("its document type `{row}` is not a value or class of this program"))?;
    if annotation_named(&rd, "Table").is_some() {
        return Err(format!("`{row}` is a `@Table` type, and a `DocumentRepository` is for a `@Collection` type"));
    }
    let collection = annotation_named(&rd, "Collection")
        .and_then(|a| annotation_string(&a))
        .ok_or_else(|| format!("its document type `{row}` has no `@Collection(\"name\")`"))?;
    let mut fields = Vec::new();
    fields_of(files, row, "", "", 0, &mut fields);
    if !fields.iter().any(|f| f.path == "_id") {
        return Err(format!("a `DocumentRepository` needs the key of `{row}`: mark one field `@Id`"));
    }
    let c = "docsCollection()";
    let t = literal(row);
    let mut methods = vec![format!(
        r#"    internal fun docsCollection(): mongo.Collection = db.collection("{coll}")

    pub fun find(id: {key}): Result<{row}?> = docs.findKey<{row}, {key}>({c}, id)

    pub fun get(id: {key}): Result<{row}> = docs.getKey<{row}, {key}>({c}, id, "{t}")

    pub fun all(): Result<List<{row}>> = docs.list<{row}>({c}, docs.allOf([]), null, 0)

    pub fun insert(x: {row}): Result<{row}> = docs.insert<{row}>({c}, x)

    pub fun update(x: {row}): Result<Unit> = docs.update<{row}>({c}, x, "{t}")

    pub fun save(x: {row}): Result<{row}> = docs.save<{row}>({c}, x)

    pub fun delete(id: {key}): Result<Bool> = docs.delete<{key}>({c}, id)

    pub fun count(): Result<Int> = Ok({c}.count()?)

    pub fun exists(id: {key}): Result<Bool> = docs.exists({c}, docs.byKey<{key}>(id))

    pub fun insertAll(xs: List<{row}>): Result<List<{row}>> = docs.insertAll<{row}>({c}, xs)

    pub fun deleteAll(ids: List<{key}>): Result<Int> = docs.deleteAll<{key}>({c}, ids)

    pub fun patch(id: {key}, changes: docs.Changes): Result<Bool> = docs.patch<{key}>({c}, id, changes)

    pub fun findByExample(example: mongo.Document): Result<List<{row}>> = docs.list<{row}>({c}, example, null, 0)
"#,
        coll = literal(&collection)
    )];
    let body = decl.children().find(|n| n.kind() == BODY);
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
        if annotation_named(&fun, "Query").is_some() {
            fail!((
                at,
                format!(
                    "`{fname}`: `@Query` on a document repository is not supported yet; name the method for its query"
                )
            ));
        }
        let Some(ok) = result_ok(&ret) else {
            fail!((at, format!("`{fname}` returns a `Result`, since a query can fail")));
        };
        let ok = ok.trim().to_string();
        let q = match derive(&fname, row, &fields, &ps) {
            Ok(q) => q,
            Err(m) => fail!((at, m)),
        };
        let list = ok == format!("List<{row}>");
        let optional = ok == format!("{row}?");
        let one = ok == row;
        let (f, s, l, first) = (&q.filter, &q.sort, q.limit, q.first);
        let made = match q.verb {
            "find" if list => format!("return docs.list<{row}>({c}, {f}, {s}, {l})"),
            "find" if optional => format!("return docs.one<{row}>({c}, {f}, {s}, {first}, \"{t}\")"),
            "get" if one => format!("return docs.exactlyOne<{row}>({c}, {f}, {s}, {first}, \"{t}\")"),
            "get" if list => format!("return docs.list<{row}>({c}, {f}, {s}, {l})"),
            "count" if ok == "Int" => format!("return Ok({c}.count({f})?)"),
            "exists" if ok == "Bool" => format!("return docs.exists({c}, {f})"),
            "delete" if ok == "Int" => format!("return Ok({c}.deleteMany({f})?)"),
            "delete" if ok == "Unit" || ok == "()" => format!("{c}.deleteMany({f})?\n        return Ok(())"),
            verb => {
                let want = match verb {
                    "count" => "`Result<Int>`".to_string(),
                    "exists" => "`Result<Bool>`".to_string(),
                    "delete" => "`Result<Int>` or `Result<Unit>`".to_string(),
                    "get" => format!("`Result<{row}>`"),
                    _ => format!("`Result<{row}?>` or `Result<List<{row}>>`"),
                };
                fail!((at, format!("`{fname}`: a `{verb}` query returns {want}, not `{ret}`")));
            }
        };
        methods.push(format!("{sig} {{\n        {made}\n    }}\n"));
    }
    Ok(format!(
        "\n// Generated for `@Repository` on `{name}` (chapter 24.6).\npub class {name}Impl(pub db: mongo.MongoDatabase) : {name} {{\n{}}}\n",
        methods.join("\n")
    ))
}

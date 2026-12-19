// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Replications declared on types (chapter 24.6): a `@Published` type
//! describes a publication of this database, a `@Replicated` row type a
//! copy of one kept by a subscription. The `@Replicated` type is checked
//! here against the `@Published` type of its publication (from the source's
//! contracts package), its repositories may only read, and each type gets a
//! function writing its SQL: `<type>Subscription(url, options)` and
//! `<type>Publication()`. The compiler written in Dovy writes the same
//! (compiler/src/hir/replicated.dovy).

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode, TextRange};

use crate::repo::{literal, lower_first, name_of, parent_of, unescape};
use crate::schema::{Tok, tokens};
use crate::web::{annotation_named, annotation_string};

/// The string given to an annotation's argument `name`, only when it is
/// written with that name: a string literal (a `"""` one dedented as
/// anywhere else), a constant of the file or of `files` holding one, or
/// `+` of those (chapter 24.6, so a long `query` can be laid out).
fn named_string(a: &SyntaxNode, name: &str, files: &[Parse]) -> Option<String> {
    let arg = named_arg(a, name)?;
    if let Some(e) = arg.children().filter(|n| n.kind() != NAME).last() {
        if let Some(v) = string_expr(&e, files, 0) {
            return Some(v);
        }
    }
    arg.descendants().find(|n| n.kind() == STRING_LIT).map(|l| unescape(l.text().to_string().trim_matches('"')))
}

/// A `"""` string's text without its first and last line breaks and its
/// common indentation, as the language reads it (chapter 4).
fn dedent(raw: &str) -> String {
    let raw = raw.replace("\r\n", "\n");
    let mut lines: Vec<&str> = raw.split('\n').collect();
    let blank = |l: &str| l.chars().all(|c| c == ' ');
    if lines.len() > 1 && blank(lines[0]) {
        lines.remove(0);
    }
    if lines.len() > 1 && blank(lines[lines.len() - 1]) {
        lines.pop();
    }
    let indent =
        lines.iter().filter(|l| !blank(l)).map(|l| l.len() - l.trim_start_matches(' ').len()).min().unwrap_or(0);
    lines.iter().map(|l| if blank(l) { "" } else { &l[indent..] }).collect::<Vec<_>>().join("\n")
}

/// The text an annotation's argument stands for, when it is known while
/// compiling: string literals, constants and `+` of them.
fn string_expr(e: &SyntaxNode, files: &[Parse], depth: u32) -> Option<String> {
    if depth > 32 {
        return None;
    }
    match e.kind() {
        STRING_LIT => {
            let triple = e.children_with_tokens().any(|t| t.kind() == STR_OPEN && t.to_string() == "\"\"\"");
            if !triple {
                return Some(unescape(e.text().to_string().trim_matches('"')));
            }
            if e.children().any(|n| n.kind() == INTERP) {
                return None;
            }
            let raw: String =
                e.children_with_tokens().filter(|t| t.kind() == STR_TEXT).map(|t| t.to_string()).collect();
            Some(unescape(&dedent(&raw)))
        }
        PAREN_EXPR => string_expr(&e.children().next()?, files, depth + 1),
        BIN_EXPR => {
            if !e.children_with_tokens().any(|t| t.kind() == PLUS) {
                return None;
            }
            let mut sides = e.children();
            let left = string_expr(&sides.next()?, files, depth + 1)?;
            let right = string_expr(&sides.next()?, files, depth + 1)?;
            Some(left + &right)
        }
        PATH_EXPR => {
            let refs: Vec<SyntaxNode> = e.descendants().filter(|n| n.kind() == NAME_REF).collect();
            let [r] = refs.as_slice() else { return None };
            let name = r.text().to_string();
            let own = e.ancestors().last();
            let roots = own.into_iter().chain(files.iter().map(|p| p.syntax()));
            for root in roots {
                for decl in root.children().filter(|n| n.kind() == CONST_DECL) {
                    if name_of(&decl).as_deref() == Some(name.as_str()) {
                        let value = decl.children().filter(|n| n.kind() != NAME).last()?;
                        return string_expr(&value, files, depth + 1);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn named_arg(a: &SyntaxNode, name: &str) -> Option<SyntaxNode> {
    let list = a.children().find(|n| n.kind() == ARG_LIST)?;
    list.children()
        .filter(|n| n.kind() == ARG)
        .find(|arg| arg.children().find(|n| n.kind() == NAME).is_some_and(|n| n.text() == name))
}

/// The strings of the list given to `name` (`to = ["billing", "shipping"]`),
/// or null when it is not written.
fn named_strings(a: &SyntaxNode, name: &str) -> Option<Vec<String>> {
    named_arg(a, name).map(|arg| {
        arg.descendants()
            .filter(|n| n.kind() == STRING_LIT)
            .map(|l| unescape(l.text().to_string().trim_matches('"')))
            .collect()
    })
}

/// The databases a `@Published` type is published to (`to`), checked:
/// each a plain name (the role its subscriber authenticates as), given
/// once, and never `public`.
fn subscribers_of(ty: &str, a: &SyntaxNode) -> Result<Vec<String>, String> {
    let Some(to) = named_strings(a, "to") else { return Ok(Vec::new()) };
    if to.is_empty() {
        return Err(format!(
            "`@Published` of `{ty}` has an empty `to`: name the databases that may copy it, or leave `to` out and grant it in SQL"
        ));
    }
    let mut seen: Vec<String> = Vec::new();
    for n in &to {
        let plain = n.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
            && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !plain {
            return Err(format!(
                "`to` of `{ty}` names `{n}`: a database is named in lower case, letters, digits and `_` (the name its configuration entry and its subscriber's role have)"
            ));
        }
        if n == "public" {
            return Err(format!(
                "`to` of `{ty}` names `public`, which would let anyone who reaches the server copy it: name the databases, or grant `public` in SQL if that is meant"
            ));
        }
        if seen.contains(n) {
            return Err(format!("`to` of `{ty}` names `{n}` twice"));
        }
        seen.push(n.clone());
    }
    Ok(seen)
}

/// The databases each `@Published` type of `files` is published to, as
/// (type, publication, version, databases): what `dovy check` compares
/// with the owner's configuration and what the data model's documentation
/// shows.
pub fn published_to(files: &[Parse]) -> Vec<(String, String, i64, Vec<String>, TextRange)> {
    let mut out = Vec::new();
    for parse in files {
        for decl in parse.tree().decls() {
            if !matches!(decl.kind(), VALUE_DECL | CLASS_DECL) {
                continue;
            }
            let Some(a) = annotation_named(&decl, "Published") else { continue };
            let Some(to) = named_strings(&a, "to") else { continue };
            let ty = name_of(&decl).unwrap_or_default();
            let name = named_string(&a, "name", &[]).or_else(|| annotation_string(&a)).unwrap_or_default();
            let range = named_arg(&a, "to").map(|n| n.text_range()).unwrap_or(a.text_range());
            out.push((ty, name, named_int(&a, "version", 1), to, range));
        }
    }
    out
}

/// The whole number given to `name`, or `otherwise`.
fn named_int(a: &SyntaxNode, name: &str, otherwise: i64) -> i64 {
    let Some(arg) = named_arg(a, name) else { return otherwise };
    let text = arg.text().to_string();
    let value = text.split_once('=').map(|(_, v)| v.trim().to_string()).unwrap_or_default();
    value.parse().unwrap_or(otherwise)
}

/// A field of a type, as the replication reads it.
struct Col {
    name: String,
    ty: String,
    id: bool,
    computed: Option<String>,
}

fn columns_of(decl: &SyntaxNode) -> Vec<Col> {
    let mut out = Vec::new();
    let header = decl.children().find(|n| n.kind() == HEADER);
    for f in header.iter().flat_map(|h| h.children()).filter(|n| matches!(n.kind(), FIELD | PARAM)) {
        let Some(name) = name_of(&f) else { continue };
        let ty = f.children().find(crate::repo::is_type).map(|t| t.text().to_string()).unwrap_or_default();
        out.push(Col {
            name,
            ty: ty.replace(' ', ""),
            id: annotation_named(&f, "Id").is_some(),
            computed: annotation_named(&f, "Computed").and_then(|a| annotation_string(&a)).map(|s| unescape(&s)),
        });
    }
    out
}

/// Words of SQL that are not columns.
const SQL_WORDS: &[&str] = &[
    "and",
    "or",
    "not",
    "null",
    "true",
    "false",
    "is",
    "in",
    "like",
    "ilike",
    "between",
    "case",
    "when",
    "then",
    "else",
    "end",
    "as",
    "cast",
    "distinct",
    "interval",
    "int",
    "integer",
    "bigint",
    "text",
    "boolean",
    "float",
    "double",
    "precision",
    "real",
    "numeric",
    "varchar",
    "date",
    "timestamp",
    "escape",
    "similar",
    "to",
    "asc",
    "desc",
];

/// The columns an SQL expression reads: its words that are not SQL's own
/// and not called.
fn columns_read(sql: &str) -> Vec<String> {
    let toks = tokens(sql);
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let Tok::Word(w) = t else { continue };
        if SQL_WORDS.contains(&w.as_str()) {
            continue;
        }
        if matches!(toks.get(i + 1), Some(Tok::Punct('('))) {
            continue;
        }
        if i > 0 && matches!(toks.get(i - 1), Some(Tok::Punct('.')) | Some(Tok::Punct(':'))) {
            continue;
        }
        if !out.contains(w) {
            out.push(w.clone());
        }
    }
    out
}

/// A column's name as compared: `order_id`, `orderId` and `ORDERID` are
/// the same column.
fn column_word(name: &str) -> String {
    name.to_lowercase().replace('_', "")
}

fn same_column(a: &str, b: &str) -> bool {
    column_word(a) == column_word(b)
}

fn name_range(decl: &SyntaxNode) -> TextRange {
    decl.children().find(|n| n.kind() == NAME).map(|n| n.text_range()).unwrap_or(decl.text_range())
}

/// The `@Published` type of `publication` at `version` among `files`.
fn published(files: &[Parse], publication: &str, version: i64) -> Option<(SyntaxNode, String)> {
    for parse in files {
        for decl in parse.tree().decls() {
            if !matches!(decl.kind(), VALUE_DECL | CLASS_DECL) {
                continue;
            }
            let Some(a) = annotation_named(&decl, "Published") else { continue };
            let name = named_string(&a, "name", files).or_else(|| annotation_string(&a)).unwrap_or_default();
            if name == publication && named_int(&a, "version", 1) == version {
                let ty = name_of(&decl).unwrap_or_default();
                return Some((decl, ty));
            }
        }
    }
    None
}

/// Whether the row type `row` is `@Replicated`.
pub(crate) fn is_replicated(files: &[Parse], row: &str) -> bool {
    files.iter().any(|p| {
        p.tree().decls().any(|d| {
            matches!(d.kind(), VALUE_DECL | CLASS_DECL)
                && name_of(&d).as_deref() == Some(row)
                && annotation_named(&d, "Replicated").is_some()
        })
    })
}

/// The functions of the `@Replicated` and `@Published` types of `parse`,
/// and the errors found in them and in repositories that would write
/// replicated rows.
pub(crate) fn replication_functions(parse: &Parse, files: &[Parse], errors: &mut Vec<(TextRange, String)>) -> String {
    let mut out = String::new();
    for decl in parse.tree().decls() {
        if decl.kind() == TRAIT_DECL && annotation_named(&decl, "Repository").is_some() {
            check_repository(&decl, files, errors);
            continue;
        }
        if !matches!(decl.kind(), VALUE_DECL | CLASS_DECL) {
            continue;
        }
        if let Some(a) = annotation_named(&decl, "Replicated") {
            match subscription(&decl, &a, files) {
                Ok(text) => out.push_str(&text),
                Err(m) => errors.push((name_range(&decl), m)),
            }
        }
        if let Some(a) = annotation_named(&decl, "Published") {
            match publication(&decl, &a, files) {
                Ok(text) => out.push_str(&text),
                Err(m) => errors.push((name_range(&decl), m)),
            }
        }
    }
    out
}

/// A repository of replicated rows reads only.
fn check_repository(decl: &SyntaxNode, files: &[Parse], errors: &mut Vec<(TextRange, String)>) {
    let Some((crud, row, key)) = parent_of(decl) else { return };
    if !is_replicated(files, &row) {
        return;
    }
    let name = name_of(decl).unwrap_or_default();
    if crud {
        errors.push((
            name_range(decl),
            format!(
                "the rows of `{row}` are written by its subscription (`@Replicated`) only: the repository `{name}` extends `sql.Repository<{row}, {key}>`, which reads, not `Crud`"
            ),
        ));
    }
    for fun in decl.descendants().filter(|n| n.kind() == FUN_DECL) {
        let Some(q) = annotation_named(&fun, "Query") else { continue };
        let sql = annotation_string(&q).unwrap_or_default();
        let first = match tokens(&sql).first() {
            Some(Tok::Word(w)) => w.clone(),
            _ => String::new(),
        };
        if ["insert", "update", "delete", "merge", "truncate"].contains(&first.as_str()) {
            let fname = name_of(&fun).unwrap_or_default();
            errors.push((
                name_range(&fun),
                format!("`{fname}` writes rows of `{row}`, which its subscription (`@Replicated`) writes alone"),
            ));
        }
    }
}

fn subscription(decl: &SyntaxNode, a: &SyntaxNode, files: &[Parse]) -> Result<String, String> {
    let ty = name_of(decl).unwrap_or_default();
    let from = named_string(a, "from", files)
        .ok_or_else(|| format!("`@Replicated` of `{ty}` needs `from`, the database it copies"))?;
    let publication = named_string(a, "publication", files)
        .ok_or_else(|| format!("`@Replicated` of `{ty}` needs `publication`, the publication it copies"))?;
    let version = named_int(a, "version", 1);
    let filter = named_string(a, "filter", files).unwrap_or_default();
    let table = annotation_named(decl, "Table")
        .and_then(|t| annotation_string(&t))
        .ok_or_else(|| format!("`{ty}` has no `@Table(\"name\")`, the table its subscription keeps"))?;
    let Some((pdecl, pty)) = published(files, &publication, version) else {
        return Err(format!(
            "`{ty}` copies the publication `{publication}` version {version} of `{from}`, which no `@Published(\"{publication}\", version = {version})` type of this program declares: depend on the package of `{from}`'s contracts"
        ));
    };
    let offered = columns_of(&pdecl);
    let names: Vec<String> = offered.iter().map(|c| c.name.clone()).collect();
    let listed = names.join(", ");
    let find = |n: &str| offered.iter().find(|c| same_column(&c.name, n));
    let unknown = |what: &str, word: &str| {
        let hint = match crate::check::closest(word, names.iter().map(|s| s.as_str())) {
            Some(c) => format!("; did you mean `{c}`?"),
            None => String::new(),
        };
        format!(
            "{what} reads `{word}`, which is not a column of the publication `{publication}` (`{pty}`: {listed}){hint}"
        )
    };
    let fields = columns_of(decl);
    let mut items = Vec::new();
    for f in &fields {
        if let Some(sql) = &f.computed {
            for w in columns_read(sql) {
                if find(&w).is_none() {
                    return Err(unknown(&format!("`@Computed` of `{ty}.{}`", f.name), &w));
                }
            }
            items.push(format!("{sql} as {}", f.name));
            continue;
        }
        let Some(c) = find(&f.name) else {
            return Err(unknown(&format!("`{ty}.{}`", f.name), &f.name));
        };
        let mine = f.ty.trim_end_matches('?');
        let theirs = c.ty.trim_end_matches('?');
        if mine != theirs {
            return Err(format!(
                "`{ty}.{}` has the type `{}`, but the column `{}` of the publication `{publication}` has the type `{}`",
                f.name, f.ty, c.name, c.ty
            ));
        }
        if c.ty.ends_with('?') && !f.ty.ends_with('?') {
            return Err(format!(
                "the column `{}` of the publication `{publication}` may be null: make `{ty}.{}` a `{}`",
                c.name, f.name, c.ty
            ));
        }
        items.push(if c.name == f.name { f.name.clone() } else { format!("{} as {}", c.name, f.name) });
    }
    for w in columns_read(&filter) {
        if find(&w).is_none() {
            return Err(unknown(&format!("the `filter` of `{ty}`"), &w));
        }
    }
    let key: Vec<String> = fields.iter().filter(|f| f.id).map(|f| f.name.clone()).collect();
    let their_key: Vec<String> = offered.iter().filter(|c| c.id).map(|c| column_word(&c.name)).collect();
    if key.is_empty() {
        return Err(format!("`{ty}` needs a key: mark the publication's key `@Id`"));
    }
    if !their_key.is_empty() {
        let mut mine: Vec<String> = key.iter().map(|k| column_word(k)).collect();
        let mut theirs = their_key.clone();
        mine.sort();
        theirs.sort();
        if mine != theirs {
            return Err(format!(
                "the key of `{ty}` ({}) is not the key of the publication `{publication}` ({}): each row of the copy is one row of the publication",
                key.join(", "),
                offered.iter().filter(|c| c.id).map(|c| c.name.clone()).collect::<Vec<_>>().join(", ")
            ));
        }
    }
    let head = format!("create or replace subscription {table}_from_{from} from '");
    let mut tail = format!(
        "' publication {publication} version {version} into {table} (key {}) as select {} from {publication}",
        key.join(", "),
        items.join(", ")
    );
    if !filter.is_empty() {
        tail.push_str(&format!(" where {filter}"));
    }
    let f = lower_first(&ty);
    let lag = named_arg(a, "maxLag")
        .and_then(|arg| arg.text().to_string().split_once('=').map(|(_, v)| v.trim().to_string()))
        .unwrap_or_else(|| "0s".to_string());
    Ok(format!(
        "\n/// The subscription of `{ty}` (`@Replicated`): its name, its table and its `maxLag`.\npub fun {f}Replication(): ReplicatedTable = ReplicatedTable(\"{table}_from_{from}\", \"{table}\", {lag})\n\n/// The SQL that creates the subscription keeping the table of `{ty}`\n/// (`@Replicated`), from the database at `url`, with `options`.\npub fun {f}Subscription(url: String, options: String = \"\"): String = \"{}\" + url.replace(\"'\", \"''\") + \"{}\" + (if options == \"\" then \"\" else \" with (\" + options + \")\")\n",
        literal(&head),
        literal(&tail)
    ))
}

fn publication(decl: &SyntaxNode, a: &SyntaxNode, files: &[Parse]) -> Result<String, String> {
    let ty = name_of(decl).unwrap_or_default();
    let name = named_string(a, "name", files)
        .or_else(|| annotation_string(a))
        .ok_or_else(|| format!("`@Published` of `{ty}` needs the publication's name"))?;
    let version = named_int(a, "version", 1);
    let query = named_string(a, "query", files).unwrap_or_default();
    let to = subscribers_of(&ty, a)?;
    let fields = columns_of(decl);
    if fields.is_empty() {
        return Err(format!("`{ty}` has no fields: they are the columns of the publication `{name}`"));
    }
    let cols: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
    let select = if query.is_empty() {
        // Neither: a contract of another database's publication, which
        // this program reads but does not create.
        let Some(table) = annotation_named(decl, "Table").and_then(|t| annotation_string(&t)) else {
            if !to.is_empty() {
                return Err(format!(
                    "`{ty}` is published `to` {}, but has neither `query` nor `@Table`: say which rows it publishes",
                    to.join(", ")
                ));
            }
            return Ok(String::new());
        };
        if let Some(Ok(s)) = crate::schema::current() {
            let Some(t) = s.table(&table) else {
                return Err(format!("`{ty}` publishes the table `{table}`, which no migration creates"));
            };
            for c in &cols {
                if !t.columns.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                    return Err(format!(
                        "`{ty}` has a field `{c}`, which the table `{table}` has not (its columns, from {}: {})",
                        t.from,
                        t.columns.join(", ")
                    ));
                }
            }
        }
        format!("select {} from {table}", cols.join(", "))
    } else {
        query
    };
    let key: Vec<String> = fields.iter().filter(|f| f.id).map(|f| f.name.clone()).collect();
    if key.is_empty() {
        return Err(format!("`{ty}` needs the publication's key: mark it `@Id`"));
    }
    // `create or replace`: run at every start of the owner, it creates
    // the version, changes its query, and sets exactly the databases of
    // `to` (one left out is revoked); a changed contract is refused.
    let to_sql = if to.is_empty() { String::new() } else { format!(" to {}", to.join(", ")) };
    let sql =
        format!("create or replace publication {name} version {version} (key {}){to_sql} as {select}", key.join(", "));
    let f = lower_first(&ty);
    let list = to.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ");
    Ok(format!(
        "\n/// The SQL that creates or updates the publication `{name}` version {version} (`@Published` on `{ty}`), with the databases it is published to.\npub fun {f}Publication(): String = \"{}\"\n\n/// The databases `{ty}` is published to (`to` of its `@Published`).\npub fun {f}Subscribers(): List<String> = [{list}]\n",
        literal(&sql)
    ))
}

/// `s` as a JSON string.
pub fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '<' => out.push_str("\\u003c"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|s| json(s)).collect::<Vec<_>>().join(","))
}

fn json_columns(cols: &[Col]) -> String {
    let items: Vec<String> = cols
        .iter()
        .map(|c| {
            let computed = c.computed.as_deref().map(json).unwrap_or_else(|| "null".into());
            format!("{{\"name\":{},\"type\":{},\"key\":{},\"computed\":{computed}}}", json(&c.name), json(&c.ty), c.id)
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// The data model of one service, as `dovy doc --data` draws it: its
/// tables (`@Table` types), the publications it offers and to whom
/// (`@Published`, with `to`), and the copies it keeps and from where
/// (`@Replicated`), as one JSON object. Each list is sorted, so both
/// compilers write the same text (compiler/src/hir/replicated.dovy).
///
/// `deps` are the files of its dependencies: of those, only the
/// `@Published` types it creates count (`<type>Publication()` called in
/// `own_text`), such as those of its own contracts package.
pub fn data_model(service: &str, files: &[Parse], deps: &[Parse], own_text: &str) -> String {
    let mut tables: Vec<(String, String)> = Vec::new();
    let mut publications: Vec<(String, String)> = Vec::new();
    let mut replicas: Vec<(String, String)> = Vec::new();
    let all = files.iter().map(|p| (p, true)).chain(deps.iter().map(|p| (p, false)));
    for (parse, own) in all {
        let scope = if own { files } else { deps };
        for decl in parse.tree().decls() {
            if !matches!(decl.kind(), VALUE_DECL | CLASS_DECL) {
                continue;
            }
            let ty = name_of(&decl).unwrap_or_default();
            if !own
                && (annotation_named(&decl, "Published").is_none()
                    || !own_text.contains(&format!("{}Publication(", lower_first(&ty))))
            {
                continue;
            }
            let table = annotation_named(&decl, "Table").and_then(|t| annotation_string(&t));
            let cols = columns_of(&decl);
            if let Some(a) = annotation_named(&decl, "Published") {
                let name = named_string(&a, "name", scope).or_else(|| annotation_string(&a)).unwrap_or_default();
                let version = named_int(&a, "version", 1);
                let query = named_string(&a, "query", scope).unwrap_or_default();
                // A contract of another service's publication, read and
                // not published here.
                if query.is_empty() && table.is_none() {
                    continue;
                }
                let to = named_strings(&a, "to").unwrap_or_default();
                let key = format!("{name}\u{0}{version:020}");
                publications.push((
                    key,
                    format!(
                        "{{\"name\":{},\"version\":{version},\"type\":{},\"table\":{},\"query\":{},\"to\":{},\"columns\":{}}}",
                        json(&name),
                        json(&ty),
                        table.as_deref().map(json).unwrap_or_else(|| "null".into()),
                        json(&query),
                        json_list(&to),
                        json_columns(&cols)
                    ),
                ));
                continue;
            }
            let Some(table) = table else { continue };
            if let Some(a) = annotation_named(&decl, "Replicated") {
                let lag = named_arg(&a, "maxLag")
                    .and_then(|arg| arg.text().to_string().split_once('=').map(|(_, v)| v.trim().to_string()))
                    .unwrap_or_default();
                replicas.push((
                    table.clone(),
                    format!(
                        "{{\"table\":{},\"type\":{},\"from\":{},\"publication\":{},\"version\":{},\"filter\":{},\"maxLag\":{},\"columns\":{}}}",
                        json(&table),
                        json(&ty),
                        json(&named_string(&a, "from", scope).unwrap_or_default()),
                        json(&named_string(&a, "publication", scope).unwrap_or_default()),
                        named_int(&a, "version", 1),
                        json(&named_string(&a, "filter", scope).unwrap_or_default()),
                        json(&lag),
                        json_columns(&cols)
                    ),
                ));
                continue;
            }
            tables.push((
                table.clone(),
                format!("{{\"name\":{},\"type\":{},\"columns\":{}}}", json(&table), json(&ty), json_columns(&cols)),
            ));
        }
    }
    let joined = |mut v: Vec<(String, String)>| {
        v.sort();
        v.into_iter().map(|(_, t)| t).collect::<Vec<_>>().join(",")
    };
    format!(
        "{{\"name\":{},\"tables\":[{}],\"publications\":[{}],\"replicas\":[{}]}}",
        json(service),
        joined(tables),
        joined(publications),
        joined(replicas)
    )
}

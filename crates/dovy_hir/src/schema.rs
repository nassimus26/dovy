// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The schema built from a project's `migrations/` (chapter 24.6): the
//! tables and their columns after every migration, in order. Repositories
//! check their `@Query` SQL and their row types against it at compile
//! time. The command line reads the files and sets them here before a
//! check; a program with no migrations is not checked against a schema.

use std::sync::Mutex;

static MIGRATIONS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// The migrations of the program about to be checked: each file's name
/// and text, in the order they apply.
pub fn set_migrations(migrations: Vec<(String, String)>) {
    *MIGRATIONS.lock().unwrap_or_else(|e| e.into_inner()) = migrations;
}

/// A table: its columns, and the migration that made it.
#[derive(Clone, Debug)]
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
    pub from: String,
}

#[derive(Clone, Debug, Default)]
pub struct Schema {
    pub tables: Vec<Table>,
    /// The indexes the migrations make (`create index`), each as its table
    /// and first column, lowercase: `dovy db diff` adds those relations
    /// need and these lack.
    pub indexes: Vec<(String, String)>,
}

impl Schema {
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.tables.iter().find(|t| t.name.eq_ignore_ascii_case(name))
    }
}

/// The schema of the migrations set, if there are any.
pub(crate) fn current() -> Option<Result<Schema, String>> {
    let m = MIGRATIONS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if m.is_empty() {
        return None;
    }
    Some(build(&m))
}

/// A token of SQL: words lowercased, strings and numbers as one token.
#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Word(String),
    Text,
    Number,
    Param,
    Punct(char),
}

pub fn tokens(sql: &str) -> Vec<Tok> {
    let cs: Vec<char> = sql.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '-' && cs.get(i + 1) == Some(&'-') {
            while i < cs.len() && cs[i] != '\n' {
                i += 1;
            }
        } else if c == '\'' {
            i += 1;
            while i < cs.len() {
                if cs[i] == '\'' {
                    if cs.get(i + 1) == Some(&'\'') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            out.push(Tok::Text);
        } else if c == '"' || c == '`' {
            let start = i + 1;
            i += 1;
            while i < cs.len() && cs[i] != c {
                i += 1;
            }
            out.push(Tok::Word(cs[start..i.min(cs.len())].iter().collect::<String>().to_lowercase()));
            i += 1;
        } else if c.is_ascii_digit() {
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '.') {
                i += 1;
            }
            out.push(Tok::Number);
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            out.push(Tok::Word(cs[start..i].iter().collect::<String>().to_lowercase()));
        } else if c == '?' {
            i += 1;
            out.push(Tok::Param);
        } else if c == ':' && cs.get(i + 1).is_some_and(|n| n.is_alphabetic()) {
            i += 1;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            out.push(Tok::Param);
        } else {
            i += 1;
            out.push(Tok::Punct(c));
        }
    }
    out
}

fn statements(toks: Vec<Tok>) -> Vec<Vec<Tok>> {
    let mut out = vec![Vec::new()];
    for t in toks {
        if t == Tok::Punct(';') {
            out.push(Vec::new());
        } else {
            out.last_mut().unwrap().push(t);
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

fn word(t: Option<&Tok>) -> Option<&str> {
    match t {
        Some(Tok::Word(w)) => Some(w.as_str()),
        _ => None,
    }
}

/// The schema after `migrations`, in order.
/// The part of a migration that applies it: the text before a line
/// `-- down`, which starts the part that undoes it (24.6).
pub fn up_section(text: &str) -> &str {
    let mut at = 0;
    for line in text.split('\n') {
        if line.trim().eq_ignore_ascii_case("-- down") {
            return text[..at].strip_suffix('\n').unwrap_or(&text[..at]);
        }
        at += line.len() + 1;
    }
    text
}

pub fn build(migrations: &[(String, String)]) -> Result<Schema, String> {
    let mut s = Schema::default();
    for (file, text) in migrations {
        for st in statements(tokens(up_section(text))) {
            let w = |i: usize| word(st.get(i));
            let mut at = 2;
            match (w(0), w(1)) {
                (Some("create"), Some("table")) => {
                    if w(2) == Some("if") {
                        at = 5;
                    }
                    let name = w(at).ok_or_else(|| format!("{file}: `create table` without a name"))?.to_string();
                    let mut columns = Vec::new();
                    let mut depth = 0;
                    let mut start = true;
                    for t in &st[at + 1..] {
                        match t {
                            Tok::Punct('(') => {
                                depth += 1;
                                if depth == 1 {
                                    start = true;
                                    continue;
                                }
                            }
                            Tok::Punct(')') => depth -= 1,
                            Tok::Punct(',') if depth == 1 => {
                                start = true;
                                continue;
                            }
                            _ => {}
                        }
                        if start
                            && depth == 1
                            && let Tok::Word(c) = t
                            && !matches!(c.as_str(), "primary" | "unique" | "foreign" | "constraint" | "check")
                        {
                            columns.push(c.clone());
                        }
                        start = false;
                    }
                    s.tables.retain(|t| t.name != name);
                    s.tables.push(Table { name, columns, from: file.clone() });
                }
                (Some("create"), Some("index" | "unique")) => {
                    // `create [unique] index [if not exists] NAME on T (c, ...)`
                    if let Some(on) = st.iter().position(|t| matches!(t, Tok::Word(x) if x == "on"))
                        && let Some(table) = word(st.get(on + 1))
                        && let Some(column) = word(st.get(on + 3))
                    {
                        s.indexes.push((table.to_ascii_lowercase(), column.to_ascii_lowercase()));
                    }
                }
                (Some("drop"), Some("table")) => {
                    if w(2) == Some("if") {
                        at = 4;
                    }
                    if let Some(name) = w(at) {
                        s.tables.retain(|t| t.name != name);
                    }
                }
                (Some("alter"), Some("table")) => {
                    let name = w(2).unwrap_or_default().to_string();
                    let Some(t) = s.tables.iter_mut().find(|t| t.name == name) else {
                        return Err(format!("{file}: `alter table {name}`, a table no migration before it creates"));
                    };
                    match (w(3), w(4)) {
                        (Some("add"), Some("column")) => t.columns.extend(w(5).map(str::to_string)),
                        (Some("add"), Some(c)) => t.columns.push(c.to_string()),
                        (Some("drop"), Some("column")) => {
                            let c = w(5).unwrap_or_default().to_string();
                            t.columns.retain(|x| *x != c)
                        }
                        (Some("rename"), Some("to")) => t.name = w(5).unwrap_or_default().to_string(),
                        (Some("rename"), Some("column")) => {
                            let (a, b) = (w(5).unwrap_or_default().to_string(), w(7).unwrap_or_default().to_string());
                            for c in t.columns.iter_mut().filter(|c| **c == a) {
                                *c = b.clone();
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
    Ok(s)
}

const KEYWORDS: &[&str] = &[
    "select",
    "from",
    "where",
    "and",
    "or",
    "not",
    "in",
    "is",
    "null",
    "like",
    "between",
    "order",
    "by",
    "asc",
    "desc",
    "limit",
    "offset",
    "group",
    "having",
    "as",
    "on",
    "join",
    "left",
    "right",
    "inner",
    "outer",
    "cross",
    "full",
    "insert",
    "into",
    "values",
    "update",
    "set",
    "delete",
    "distinct",
    "true",
    "false",
    "exists",
    "case",
    "when",
    "then",
    "else",
    "end",
    "union",
    "all",
    "returning",
    "default",
    "escape",
    "collate",
    "nocase",
    "using",
    "natural",
    "ilike",
    "glob",
    "nulls",
    "first",
    "last",
    "any",
    "some",
    "with",
    "recursive",
    "conflict",
    "do",
    "nothing",
    "replace",
    "ignore",
    "abort",
    "fail",
    "rollback",
    "except",
    "intersect",
    "cast",
    "integer",
    "text",
    "real",
];

/// The tables and columns `sql` names that `schema` has not, each as a
/// message.
#[allow(clippy::while_let_loop, clippy::needless_range_loop)]
pub fn check_query(sql: &str, schema: &Schema) -> Vec<String> {
    let mut problems = Vec::new();
    for st in statements(tokens(sql)) {
        // Tables, with their aliases.
        let mut tables: Vec<(String, &Table)> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut skip = vec![false; st.len()];
        for i in 0..st.len() {
            let Some(w) = word(st.get(i)) else { continue };
            let names_table = matches!(w, "from" | "join" | "into" | "update")
                && !(w == "from" && word(st.get(i.wrapping_sub(1))) == Some("distinct"));
            if !names_table {
                if w == "as"
                    && let Some(a) = word(st.get(i + 1))
                {
                    names.push(a.to_string());
                    skip[i + 1] = true;
                }
                continue;
            }
            // `from a, b`: each table of a list.
            let mut j = i + 1;
            loop {
                let Some(t) = word(st.get(j)) else { break };
                if KEYWORDS.contains(&t) {
                    break;
                }
                skip[j] = true;
                match schema.table(t) {
                    Some(table) => {
                        tables.push((t.to_string(), table));
                        let mut k = j + 1;
                        if word(st.get(k)) == Some("as") {
                            k += 1;
                        }
                        if let Some(a) = word(st.get(k)).filter(|a| !KEYWORDS.contains(a))
                            && st.get(k + 1) != Some(&Tok::Punct('('))
                        {
                            tables.push((a.to_string(), table));
                            skip[k] = true;
                            j = k;
                        }
                    }
                    None => {
                        let known: Vec<&str> = schema.tables.iter().map(|t| t.name.as_str()).collect();
                        problems.push(match crate::check::closest(t, known.iter().copied()) {
                            Some(c) => format!("no migration creates the table `{t}`; did you mean `{c}`?"),
                            None => format!("no migration creates the table `{t}`"),
                        });
                    }
                }
                if st.get(j + 1) == Some(&Tok::Punct(',')) && word(st.get(j + 2)).is_some() && w == "from" {
                    j += 2;
                } else {
                    break;
                }
            }
        }
        if tables.is_empty() {
            continue;
        }
        for i in 0..st.len() {
            let Some(w) = word(st.get(i)) else { continue };
            if skip[i] || KEYWORDS.contains(&w) || names.iter().any(|n| n == w) {
                continue;
            }
            // A function: `count(`, `lower(`.
            if st.get(i + 1) == Some(&Tok::Punct('(')) {
                continue;
            }
            // `t.column`.
            if st.get(i + 1) == Some(&Tok::Punct('.')) {
                if let Some(c) = word(st.get(i + 2))
                    && let Some((_, t)) = tables.iter().find(|(n, _)| n == w)
                    && !t.columns.iter().any(|x| x == c)
                {
                    problems.push(missing(c, t));
                }
                continue;
            }
            if st.get(i.wrapping_sub(1)) == Some(&Tok::Punct('.')) {
                continue;
            }
            if !tables.iter().any(|(_, t)| t.columns.iter().any(|x| x == w)) {
                problems.push(missing(w, tables[0].1));
            }
        }
    }
    problems.dedup();
    problems
}

fn missing(c: &str, t: &Table) -> String {
    match crate::check::closest(c, t.columns.iter().map(String::as_str)) {
        Some(n) => format!("the table `{}` has no column `{c}`; did you mean `{n}`?", t.name),
        None => format!(
            "the table `{}` has no column `{c}` (its columns, from {}: {})",
            t.name,
            t.from,
            t.columns.join(", ")
        ),
    }
}

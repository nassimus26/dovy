// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Query` on a document repository (chapter 24.6): a MongoDB filter
//! written as JSON, with `:name` standing for the method's parameter
//! `name`. It is read at compile time: every field path must be a field
//! of the document type (nested values and lists included), every
//! operator one MongoDB has, every `:name` a parameter whose type fits
//! the field it is compared with. The filter becomes the Dovy expression
//! that builds it, the parameters' values going in as BSON, never as text.

/// A JSON value with `:name` placeholders.
#[derive(Debug, Clone)]
enum J {
    Obj(Vec<(String, J)>),
    Arr(Vec<J>),
    Str(String),
    Num(String),
    Bool(bool),
    Null,
    Param(String),
}

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn ws(&mut self) {
        while self.at < self.s.len() && self.s[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }

    fn fail<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("its filter is not JSON at byte {}: {what}", self.at))
    }

    fn value(&mut self) -> Result<J, String> {
        self.ws();
        let Some(&c) = self.s.get(self.at) else { return self.fail("it ends early") };
        match c {
            b'{' => {
                self.at += 1;
                let mut fields = Vec::new();
                self.ws();
                if self.s.get(self.at) == Some(&b'}') {
                    self.at += 1;
                    return Ok(J::Obj(fields));
                }
                loop {
                    self.ws();
                    let J::Str(k) = self.value()? else { return self.fail("a key is a string") };
                    self.ws();
                    if self.s.get(self.at) != Some(&b':') {
                        return self.fail("`:` follows a key");
                    }
                    self.at += 1;
                    let v = self.value()?;
                    fields.push((k, v));
                    self.ws();
                    match self.s.get(self.at) {
                        Some(b',') => self.at += 1,
                        Some(b'}') => {
                            self.at += 1;
                            return Ok(J::Obj(fields));
                        }
                        _ => return self.fail("`,` or `}` expected"),
                    }
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.ws();
                if self.s.get(self.at) == Some(&b']') {
                    self.at += 1;
                    return Ok(J::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    self.ws();
                    match self.s.get(self.at) {
                        Some(b',') => self.at += 1,
                        Some(b']') => {
                            self.at += 1;
                            return Ok(J::Arr(items));
                        }
                        _ => return self.fail("`,` or `]` expected"),
                    }
                }
            }
            b'"' => {
                self.at += 1;
                let mut out = String::new();
                loop {
                    let Some(&c) = self.s.get(self.at) else { return self.fail("a string is not closed") };
                    self.at += 1;
                    match c {
                        b'"' => return Ok(J::Str(out)),
                        b'\\' => {
                            let e = self.s.get(self.at).copied().unwrap_or(b'"');
                            self.at += 1;
                            out.push(match e {
                                b'n' => '\n',
                                b't' => '\t',
                                other => other as char,
                            });
                        }
                        _ => {
                            // Keep multi-byte characters whole.
                            let start = self.at - 1;
                            let mut end = self.at;
                            while end < self.s.len() && (self.s[end] & 0xC0) == 0x80 {
                                end += 1;
                            }
                            out.push_str(std::str::from_utf8(&self.s[start..end]).unwrap_or("?"));
                            self.at = end;
                        }
                    }
                }
            }
            b':' => {
                self.at += 1;
                let start = self.at;
                while self.at < self.s.len() && (self.s[self.at].is_ascii_alphanumeric() || self.s[self.at] == b'_') {
                    self.at += 1;
                }
                if start == self.at {
                    return self.fail("`:` names a parameter, as in `:title`");
                }
                Ok(J::Param(String::from_utf8_lossy(&self.s[start..self.at]).into_owned()))
            }
            b't' if self.s[self.at..].starts_with(b"true") => {
                self.at += 4;
                Ok(J::Bool(true))
            }
            b'f' if self.s[self.at..].starts_with(b"false") => {
                self.at += 5;
                Ok(J::Bool(false))
            }
            b'n' if self.s[self.at..].starts_with(b"null") => {
                self.at += 4;
                Ok(J::Null)
            }
            b'-' | b'0'..=b'9' => {
                let start = self.at;
                self.at += 1;
                while self.at < self.s.len()
                    && matches!(self.s[self.at], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    self.at += 1;
                }
                Ok(J::Num(String::from_utf8_lossy(&self.s[start..self.at]).into_owned()))
            }
            _ => self.fail("a value expected"),
        }
    }
}

/// The comparison operators, whose operand has the field's type.
const COMPARE: [&str; 6] = ["$eq", "$ne", "$gt", "$gte", "$lt", "$lte"];
/// The operators whose operand is a list of the field's type.
const LISTS: [&str; 3] = ["$in", "$nin", "$all"];
/// The other operators on a field.
const OTHER: [&str; 8] = ["$exists", "$type", "$regex", "$options", "$size", "$not", "$elemMatch", "$mod"];
/// The operators that combine filters.
const LOGIC: [&str; 3] = ["$and", "$or", "$nor"];

/// A field the filter may name: its path and its type as written, with
/// the element type of a list.
pub(crate) struct Field<'a> {
    pub(crate) path: &'a str,
    pub(crate) ty: &'a str,
    pub(crate) elem: Option<&'a str>,
}

struct Ck<'a> {
    fields: &'a [Field<'a>],
    params: &'a [(String, String)],
    used: Vec<String>,
}

fn plain(t: &str) -> String {
    t.replace(' ', "").trim_end_matches('?').to_string()
}

impl Ck<'_> {
    fn param(&mut self, name: &str, want: Option<&str>, list: bool, path: &str) -> Result<String, String> {
        let Some((_, ty)) = self.params.iter().find(|(n, _)| n == name) else {
            let known: Vec<String> = self.params.iter().map(|(n, _)| format!("`{n}`")).collect();
            return Err(format!(
                "its filter uses `:{name}`, which is not a parameter (its parameters: {})",
                if known.is_empty() { "none".into() } else { known.join(", ") }
            ));
        };
        if let Some(w) = want {
            let got = plain(ty);
            let w = plain(w);
            let fits = if list { got == format!("List<{w}>") || got == format!("Set<{w}>") } else { got == w };
            if !fits {
                let wanted = if list { format!("List<{w}>") } else { w };
                return Err(format!("its filter compares `{path}` (`{wanted}`) with `:{name}` (`{ty}`)"));
            }
        }
        self.used.push(name.to_string());
        Ok(name.to_string())
    }

    fn field(&self, path: &str) -> Result<&Field<'_>, String> {
        self.fields.iter().find(|f| f.path == path).ok_or_else(|| {
            let names: Vec<String> = self.fields.iter().map(|f| f.path.to_string()).collect();
            match crate::repo::closest_field_name(path, &names) {
                Some(c) => format!("its filter names `{path}`, which the document has not; did you mean `{c}`?"),
                None => {
                    format!("its filter names `{path}`, which the document has not (its fields: {})", names.join(", "))
                }
            }
        })
    }

    /// A whole filter: `{ "path": ..., "$or": [...] }`.
    fn filter(&mut self, j: &J) -> Result<String, String> {
        let J::Obj(fields) = j else { return Err("its filter is a JSON object".into()) };
        let mut out = "mongo.Document()".to_string();
        for (k, v) in fields {
            let value = if LOGIC.contains(&k.as_str()) {
                let J::Arr(items) = v else { return Err(format!("`{k}` takes a list of filters")) };
                let parts: Result<Vec<String>, String> =
                    items.iter().map(|i| self.filter(i).map(|f| format!("mongo.Bson.Doc({f})"))).collect();
                format!("mongo.Bson.Array([{}])", parts?.join(", "))
            } else if k.starts_with('$') {
                return Err(format!("its filter uses `{k}` where a field or `$and`, `$or` or `$nor` goes"));
            } else {
                let (ty, elem) = {
                    let f = self.field(k)?;
                    (f.ty.to_string(), f.elem.map(str::to_string))
                };
                self.condition(k, &ty, elem.as_deref(), v)?
            };
            out.push_str(&format!(".with(\"{}\", {value})", crate::repo::literal(k)));
        }
        Ok(out)
    }

    /// What a field is compared with: a value, or `{ "$gt": ... }`.
    fn condition(&mut self, path: &str, ty: &str, elem: Option<&str>, v: &J) -> Result<String, String> {
        match v {
            J::Obj(ops) if ops.iter().any(|(k, _)| k.starts_with('$')) => {
                let mut out = "mongo.Document()".to_string();
                for (op, x) in ops {
                    let value = if COMPARE.contains(&op.as_str()) {
                        self.value(x, Some(elem.unwrap_or(ty)), false, path)?
                    } else if LISTS.contains(&op.as_str()) {
                        match x {
                            J::Param(_) => self.value(x, Some(elem.unwrap_or(ty)), true, path)?,
                            J::Arr(_) => self.value(x, None, false, path)?,
                            _ => return Err(format!("`{op}` on `{path}` takes a list")),
                        }
                    } else if op == "$elemMatch" || op == "$not" {
                        // Read as given: the element's own fields.
                        self.value(x, None, false, path)?
                    } else if OTHER.contains(&op.as_str()) {
                        self.value(x, None, false, path)?
                    } else {
                        return Err(format!(
                            "its filter uses `{op}` on `{path}`, which is not a MongoDB query operator"
                        ));
                    };
                    out.push_str(&format!(".with(\"{}\", {value})", crate::repo::literal(op)));
                }
                Ok(out)
            }
            _ => self.value(v, Some(elem.unwrap_or(ty)), false, path),
        }
    }

    /// A value: a literal, or a parameter of the type `want`.
    fn value(&mut self, v: &J, want: Option<&str>, list: bool, path: &str) -> Result<String, String> {
        Ok(match v {
            J::Param(n) => format!("mongo.toBson({})", self.param(n, want, list, path)?),
            J::Str(s) => format!("mongo.Bson.Str(\"{}\")", crate::repo::literal(s)),
            J::Num(n) if n.contains(['.', 'e', 'E']) => format!("mongo.Bson.Double({n})"),
            J::Num(n) => format!("mongo.Bson.Int64({n})"),
            J::Bool(b) => format!("mongo.Bson.Bool({b})"),
            J::Null => "mongo.Bson.Null".into(),
            J::Arr(items) => {
                let parts: Result<Vec<String>, String> =
                    items.iter().map(|i| self.value(i, None, false, path)).collect();
                format!("mongo.Bson.Array([{}])", parts?.join(", "))
            }
            J::Obj(fields) => {
                let mut out = "mongo.Document()".to_string();
                for (k, x) in fields {
                    let inner = self.value(x, None, false, path)?;
                    out.push_str(&format!(".with(\"{}\", {inner})", crate::repo::literal(k)));
                }
                format!("mongo.Bson.Doc({out})")
            }
        })
    }
}

/// The Dovy expression that builds the filter `text`, checked against
/// the document's `fields` and the method's `params` (name, type).
pub(crate) fn filter(text: &str, fields: &[Field<'_>], params: &[(String, String)]) -> Result<String, String> {
    let mut r = Reader { s: text.as_bytes(), at: 0 };
    let j = r.value()?;
    r.ws();
    if r.at < r.s.len() {
        return r.fail("text follows the filter");
    }
    let mut ck = Ck { fields, params, used: Vec::new() };
    let out = ck.filter(&j)?;
    if let Some((n, _)) = params.iter().find(|(n, _)| !ck.used.contains(n)) {
        return Err(format!("its filter does not use the parameter `{n}`; write `:{n}` where it goes"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_are_checked_and_written() {
        let fields = [
            Field { path: "title", ty: "String", elem: None },
            Field { path: "views", ty: "Int", elem: None },
            Field { path: "tags", ty: "List<String>", elem: Some("String") },
        ];
        let params = [("min".to_string(), "Int".to_string()), ("tags".to_string(), "List<String>".to_string())];
        let f = filter(r#"{ "views": { "$gte": :min }, "tags": { "$in": :tags } }"#, &fields, &params).unwrap();
        assert_eq!(
            f,
            r#"mongo.Document().with("views", mongo.Document().with("\$gte", mongo.toBson(min))).with("tags", mongo.Document().with("\$in", mongo.toBson(tags)))"#
        );
        assert!(filter(r#"{ "view": :min }"#, &fields, &params[..1]).unwrap_err().contains("did you mean `views`"));
        assert!(
            filter(r#"{ "title": :min }"#, &fields, &params[..1])
                .unwrap_err()
                .contains("`title` (`String`) with `:min` (`Int`)")
        );
        assert!(
            filter(r#"{ "views": { "$near": 1 } }"#, &fields, &[])
                .unwrap_err()
                .contains("not a MongoDB query operator")
        );
    }
}

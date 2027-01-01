// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy bind svd chip.svd` (chapter 23.8): the registers of a chip, from
//! the CMSIS-SVD file its vendor publishes, as a Dovy package over `board`.
//! The compiler written in Dovy writes the same text (`driver/svd.dovy`).

use std::collections::HashSet;
use std::fmt::Write;
use std::path::Path;

/// An XML element: what SVD files use of the language.
#[derive(Debug, Default, Clone)]
struct Node {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Node>,
    text: String,
}

impl Node {
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |c| c.name == name)
    }

    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    /// The text of the child `name`, its spaces made one, or "".
    fn said(&self, name: &str) -> String {
        self.child(name).map(|c| c.text.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default()
    }

    fn number(&self, name: &str) -> Option<i64> {
        number(&self.said(name))
    }

    fn origin(&self) -> Option<&str> {
        self.attributes.iter().find(|a| a.0 == "derivedFrom").map(|a| a.1.as_str())
    }
}

fn unescape(s: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').ok_or("an `&` with no `;` after it")?;
        let name = &rest[1..end];
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = match name.strip_prefix("#x") {
                    Some(h) => u32::from_str_radix(h, 16).ok(),
                    None => name.strip_prefix('#').and_then(|d| d.parse().ok()),
                };
                code.and_then(char::from_u32).ok_or_else(|| format!("the unknown entity `&{name};`"))?
            }
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The root element of `text`.
fn xml(text: &str) -> Result<Node, String> {
    let mut open: Vec<Node> = vec![Node::default()];
    let mut rest = text;
    let until = |rest: &str, end: &str| rest.find(end).ok_or_else(|| format!("a part that `{end}` does not end"));
    while let Some(i) = rest.find('<') {
        let top = open.last_mut().ok_or("an end tag too many")?;
        top.text.push_str(&unescape(&rest[..i])?);
        rest = &rest[i..];
        if rest.starts_with("<!--") {
            rest = &rest[until(rest, "-->")? + 3..];
        } else if rest.starts_with("<![CDATA[") {
            let end = until(rest, "]]>")?;
            top.text.push_str(&rest[9..end]);
            rest = &rest[end + 3..];
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            rest = &rest[until(rest, ">")? + 1..];
        } else if rest.starts_with("</") {
            let end = until(rest, ">")?;
            let done = open.pop().ok_or("an end tag too many")?;
            let name = rest[2..end].trim();
            let Some(parent) = open.last_mut().filter(|_| done.name == name) else {
                return Err(format!("`</{name}>` where `</{}>` was expected", done.name));
            };
            parent.children.push(done);
            rest = &rest[end + 1..];
        } else {
            let end = until(rest, ">")?;
            let tag = &rest[1..end];
            let (tag, empty) = tag.strip_suffix('/').map_or((tag, false), |t| (t, true));
            let split = tag.find(char::is_whitespace).unwrap_or(tag.len());
            let mut node = Node { name: tag[..split].to_string(), ..Default::default() };
            let mut more = tag[split..].trim_start();
            while let Some((key, after)) = more.split_once('=') {
                let after = after.trim_start();
                let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'');
                let quote = quote.ok_or_else(|| format!("the attribute `{}` without quotes", key.trim()))?;
                let (value, next) = after[1..]
                    .split_once(quote)
                    .ok_or_else(|| format!("the attribute `{}` with no end", key.trim()))?;
                node.attributes.push((key.trim().to_string(), unescape(value)?));
                more = next.trim_start();
            }
            if empty {
                top.children.push(node);
            } else {
                open.push(node);
            }
            rest = &rest[end + 1..];
        }
    }
    match open.len() {
        1 => open.remove(0).children.into_iter().next().ok_or("no element".to_string()),
        _ => Err(format!("no `</{}>`", open.pop().map(|n| n.name).unwrap_or_default())),
    }
}

/// A number of an SVD file: `16`, `0x10`, `#1010` or `0b1010`, with an
/// optional `k`, `m` or `g`; `None` for one with bits that do not matter.
fn number(s: &str) -> Option<i64> {
    let s = s.trim().trim_start_matches('+').to_ascii_lowercase();
    if let Some(h) = s.strip_prefix("0x") {
        return i64::from_str_radix(h, 16).ok();
    }
    if let Some(b) = s.strip_prefix('#').or_else(|| s.strip_prefix("0b")) {
        return i64::from_str_radix(b, 2).ok();
    }
    let (digits, scale) = match s.as_bytes().last()? {
        b'k' => (&s[..s.len() - 1], 1 << 10),
        b'm' => (&s[..s.len() - 1], 1 << 20),
        b'g' => (&s[..s.len() - 1], 1 << 30),
        _ => (&s[..], 1),
    };
    digits.parse::<i64>().ok()?.checked_mul(scale)
}

/// The words of a name: `CCMR1_Output` is `ccmr1` and `output`.
fn words(name: &str) -> Vec<String> {
    let parts = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty());
    let out: Vec<String> = parts
        .flat_map(|w| {
            // `OutputMode` is two words, and `GPIOx` is one.
            let mut cut = vec![0];
            let b = w.as_bytes();
            for i in 1..b.len().saturating_sub(1) {
                if b[i].is_ascii_uppercase() && b[i - 1].is_ascii_lowercase() && b[i + 1].is_ascii_lowercase() {
                    cut.push(i);
                }
            }
            cut.push(w.len());
            cut.windows(2).map(|p| w[p[0]..p[1]].to_ascii_lowercase()).collect::<Vec<_>>()
        })
        .collect();
    if out.is_empty() { vec!["unnamed".into()] } else { out }
}

fn capital(w: &str) -> String {
    w[..1].to_ascii_uppercase() + &w[1..]
}

fn type_name(name: &str) -> String {
    let s: String = words(name).iter().map(|w| capital(w)).collect();
    if s.as_bytes()[0].is_ascii_digit() { format!("N{s}") } else { s }
}

fn member_name(name: &str) -> String {
    let w = words(name);
    let s: String = w[0].clone() + &w[1..].iter().map(|w| capital(w)).collect::<String>();
    if s.as_bytes()[0].is_ascii_digit() { format!("n{s}") } else { s }
}

fn const_name(name: &str) -> String {
    let s = words(name).join("_").to_ascii_uppercase();
    if s.as_bytes()[0].is_ascii_digit() { format!("N{s}") } else { s }
}

/// Words that cannot name a member, and the members every register has.
const TAKEN: &str = "address word and as async await break class comptime const continue else enum export extend \
     extern fail false for fun get if import in init internal is lazy let match new not null open or override package \
     private pub return select self set shared spawn static super then trait true try type unsafe use var where \
     while with yield annotation catch do on of Self";

struct Out {
    /// The declarations, one after the other.
    text: String,
    types: HashSet<String>,
    consts: HashSet<String>,
    left: usize,
}

/// `name`, or the first of `name2`, `name3`… that `used` does not have.
fn fresh(used: &mut HashSet<String>, name: String) -> String {
    let mut out = name.clone();
    let mut n = 2;
    while !used.insert(out.clone()) {
        out = format!("{name}{}{n}", if name.ends_with(|c: char| c.is_ascii_digit()) { "_" } else { "" });
        n += 1;
    }
    out
}

fn members() -> HashSet<String> {
    TAKEN.split_whitespace().map(str::to_string).collect()
}

fn doc(out: &mut String, indent: &str, text: &str) {
    if !text.is_empty() {
        let _ = writeln!(out, "{indent}/// {text}");
    }
}

/// `0x4002_0c00`.
fn hex(n: i64) -> String {
    let s = format!("{n:x}");
    if s.len() > 4 { format!("0x{}_{}", &s[..s.len() - 4], &s[s.len() - 4..]) } else { format!("0x{s}") }
}

/// The address `at` bytes after the one of the value.
fn from_here(at: i64) -> String {
    if at == 0 { "address".into() } else { format!("address + {}", hex(at)) }
}

/// What a register takes from what holds it when it does not say.
#[derive(Clone)]
struct Given {
    size: i64,
    access: String,
}

impl Given {
    fn of(&self, n: &Node) -> Given {
        let access = n.said("access");
        Given {
            size: n.number("size").unwrap_or(self.size),
            access: if access.is_empty() { self.access.clone() } else { access },
        }
    }
}

/// The names and offsets of an element, one or `dim` of them: `CCR%s` is
/// `CCR1`, `CCR2`…; for `CCR[%s]`, one name and the step between them.
enum Many {
    Each(Vec<(String, i64)>),
    Array(String, i64, i64),
}

fn many(n: &Node) -> Many {
    let name = n.said("name");
    let Some(count) = n.number("dim").filter(|c| (1..=1024).contains(c)) else {
        return Many::Each(vec![(name.replace("[%s]", "").replace("%s", ""), 0)]);
    };
    let step = n.number("dimIncrement").unwrap_or(0);
    if name.contains("[%s]") {
        return Many::Array(name.replace("[%s]", ""), count, step);
    }
    let index = n.said("dimIndex");
    let names: Vec<String> = match index.split_once('-') {
        Some((a, b)) if number(a).is_some() && number(b).is_some() => {
            (number(a).unwrap_or(0)..=number(b).unwrap_or(0)).take(1024).map(|i| i.to_string()).collect()
        }
        _ => index.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
    };
    let names = if names.len() as i64 == count { names } else { (0..count).map(|i| i.to_string()).collect() };
    Many::Each(names.iter().enumerate().map(|(i, x)| (name.replace("%s", x), i as i64 * step)).collect())
}

/// `n` with what it does not say taken from the sibling it derives from.
fn derived(n: &Node, siblings: &[&Node]) -> Node {
    let Some(from) = n.origin() else { return n.clone() };
    let from = from.rsplit('.').next().unwrap_or(from);
    let Some(base) = siblings.iter().find(|s| s.said("name") == from && s.origin().is_none()) else { return n.clone() };
    let mut out = n.clone();
    for c in &base.children {
        if n.child(&c.name).is_none() {
            out.children.push(c.clone());
        }
    }
    out
}

/// The lowest bit of a field and how many it has.
fn bits(f: &Node) -> Option<(i64, i64)> {
    if let Some(low) = f.number("bitOffset") {
        return Some((low, f.number("bitWidth").unwrap_or(1)));
    }
    if let (Some(low), Some(high)) = (f.number("lsb"), f.number("msb")) {
        return Some((low, high - low + 1));
    }
    let range = f.said("bitRange");
    let (high, low) = range.trim_start_matches('[').trim_end_matches(']').split_once(':')?;
    let (high, low) = (number(high)?, number(low)?);
    Some((low, high - low + 1))
}

/// Declare the register `r` as a type named after `owner`, whose constants
/// start with `path`: its name, or
/// `None` for a size the processor does not read in one step.
fn register(out: &mut Out, r: &Node, owner: &str, path: &str, given: &Given) -> Option<String> {
    let given = given.of(r);
    if ![8, 16, 32].contains(&given.size) {
        out.left += 1;
        return None;
    }
    let short = r.said("name").replace("[%s]", "").replace("%s", "");
    let name = fresh(&mut out.types, format!("{owner}{}", type_name(&short)));
    let kind = match given.access.as_str() {
        "read-only" => ("ReadOnly", "ReadField"),
        "write-only" | "writeOnce" => ("WriteOnly", "WriteField"),
        _ => ("Volatile", "Field"),
    };
    let mut body = String::new();
    let mut used = members();
    let all: Vec<&Node> = r.child("fields").map(|f| f.all("field").collect()).unwrap_or_default();
    let mut consts = String::new();
    for f in &all {
        let f = derived(f, &all);
        let Some((low, width)) = bits(&f) else { continue };
        let each = match many(&f) {
            Many::Each(each) => each,
            Many::Array(n, count, step) => (0..count).map(|i| (format!("{n}{i}"), i * step)).collect(),
        };
        // A field of a register that is read and written may be one only.
        let field = match f.said("access").as_str() {
            "read-only" if kind.1 == "Field" => "ReadField",
            _ => kind.1,
        };
        for (n, shift) in &each {
            let low = low + shift;
            if low < 0 || width < 1 || low + width > given.size {
                continue;
            }
            body.push('\n');
            doc(&mut body, "    ", &f.said("description"));
            let member = fresh(&mut used, member_name(n));
            let _ = writeln!(body, "    pub get {member}: {field} = {field}(address, {}, {low}, {width})", given.size);
        }
        for v in f.all("enumeratedValues").flat_map(|e| e.all("enumeratedValue")) {
            let Some(value) = v.number("value").filter(|v| (0..1 << 32).contains(v)) else { continue };
            let field = f.said("name").replace("[%s]", "").replace("%s", "");
            let full = format!("{path}_{}_{}_{}", const_name(&short), const_name(&field), const_name(&v.said("name")));
            let full = fresh(&mut out.consts, full);
            doc(&mut consts, "", &v.said("description"));
            let _ = writeln!(consts, "pub const {full}: u32 = {value}");
        }
    }
    let text = &mut out.text;
    text.push('\n');
    doc(text, "", &r.said("description"));
    let _ = writeln!(text, "pub value {name}(pub address: Int) {{");
    doc(text, "    ", "The whole register.");
    let _ = writeln!(text, "    pub get word: {0}<u{1}> = {0}<u{1}>(address)", kind.0, given.size);
    text.push_str(&body);
    text.push_str("}\n");
    if !consts.is_empty() {
        text.push('\n');
        text.push_str(&consts);
    }
    Some(name)
}

/// Declare what `holder` (`<registers>` or a cluster) has as the type
/// `name`, whose constants start with `path`, after the types of its registers.
fn block(out: &mut Out, holder: &Node, name: &str, path: &str, about: &str, given: &Given) {
    let mut body = String::new();
    let mut used = members();
    for kind in ["register", "cluster"] {
        let all: Vec<&Node> = holder.all(kind).collect();
        for r in &all {
            let r = derived(r, &all);
            let Some(at) = r.number("addressOffset") else { continue };
            let made = if kind == "register" {
                register(out, &r, name, path, given)
            } else {
                let short = r.said("name").replace("[%s]", "").replace("%s", "");
                let inner = fresh(&mut out.types, format!("{name}{}", type_name(&short)));
                let path = format!("{path}_{}", const_name(&short));
                block(out, &r, &inner, &path, &r.said("description"), &given.of(&r));
                Some(inner)
            };
            let Some(made) = made else { continue };
            let about = r.said("description");
            match many(&r) {
                Many::Each(each) => {
                    for (n, shift) in each {
                        let member = fresh(&mut used, member_name(&n));
                        body.push('\n');
                        doc(&mut body, "    ", &about);
                        let _ = writeln!(body, "    pub get {member}: {made} = {made}({})", from_here(at + shift));
                    }
                }
                Many::Array(n, count, step) => {
                    let member = fresh(&mut used, member_name(&n));
                    body.push('\n');
                    doc(&mut body, "    ", &about);
                    let _ = writeln!(body, "    pub fun {member}(index: Int): {made} {{");
                    let _ = writeln!(
                        body,
                        "        require(index >= 0 and index < {count}, \"the index is from 0 to {}\")",
                        count - 1
                    );
                    let _ = writeln!(body, "        return {made}({} + index * {})\n    }}", from_here(at), hex(step));
                }
            }
        }
    }
    let text = &mut out.text;
    text.push('\n');
    doc(text, "", about);
    if body.is_empty() {
        let _ = writeln!(text, "pub value {name}(pub address: Int)");
    } else {
        let _ = writeln!(text, "pub value {name}(pub address: Int) {{{body}}}");
    }
}

/// The package for the SVD file `text`: its source, how many peripherals it
/// has, and how many registers were left out.
pub fn package(text: &str, file: &str) -> Result<(String, usize, usize), String> {
    let root = xml(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{file} is not XML: it has {e}"))?;
    let list = root.child("peripherals").filter(|_| root.name == "device");
    let list = list.ok_or_else(|| format!("{file} is not an SVD file: it has no `<device>` with `<peripherals>`"))?;
    let given = Given { size: 32, access: "read-write".into() }.of(&root);
    let all: Vec<&Node> = list.all("peripheral").collect();
    let names = ["Field", "Interrupt", "ReadField", "ReadOnly", "Volatile", "WriteField", "WriteOnly"];
    let mut out = Out {
        text: String::new(),
        types: names.iter().map(|n| n.to_string()).collect(),
        consts: HashSet::new(),
        left: 0,
    };
    let mut top = String::new();
    // The type of each peripheral, by its name: those derived share it.
    let mut made: Vec<(String, String)> = Vec::new();
    let mut lines: Vec<(i64, String, String)> = Vec::new();
    for pass in [false, true] {
        for p in all.iter().filter(|p| (p.origin().is_some() && p.child("registers").is_none()) == pass) {
            let whole = derived(p, &all);
            let name = p.said("name");
            let Some(at) = p.number("baseAddress") else { continue };
            let shared = p.origin().filter(|_| pass).and_then(|o| made.iter().find(|m| m.0 == o)).map(|m| m.1.clone());
            let ty = match shared {
                Some(t) => t,
                None => {
                    let t = fresh(&mut out.types, type_name(&name));
                    let empty = Node::default();
                    let registers = whole.child("registers").unwrap_or(&empty);
                    block(&mut out, registers, &t, &const_name(&name), &whole.said("description"), &given.of(&whole));
                    t
                }
            };
            let shown = fresh(&mut out.consts, const_name(&name));
            top.push('\n');
            doc(&mut top, "", &whole.said("description"));
            let _ = writeln!(top, "pub const {shown}: {ty} = {ty}({})", hex(at));
            made.push((name, ty));
            for i in p.all("interrupt") {
                let Some(n) = i.number("value").filter(|n| (0..240).contains(n)) else { continue };
                if !lines.iter().any(|l| l.0 == n) {
                    lines.push((n, i.said("name"), i.said("description")));
                }
            }
        }
    }
    lines.sort_by_key(|l| l.0);
    for (n, name, about) in &lines {
        let shown = fresh(&mut out.consts, const_name(&format!("{name}_line")));
        top.push('\n');
        doc(&mut top, "", about);
        let _ = writeln!(top, "pub const {shown}: Interrupt = Interrupt({n})");
    }
    let body = top + &out.text;
    let used: Vec<&str> =
        names.into_iter().filter(|n| body.contains(&format!(" {n}(")) || body.contains(&format!(" {n}<"))).collect();
    let device = root.said("name");
    let mut head = format!("// The registers of {device}, written by `dovy bind svd` from {file}.\n");
    if !used.is_empty() {
        let _ = write!(head, "\nimport board.{{{}}}\n", used.join(", "));
    }
    Ok((head + &body, made.len(), out.left))
}

/// Write the package of the SVD file `svd` to `bindings/<name>`, or to
/// `out`: what was done, in a line.
pub fn bind(svd: &Path, name: Option<&str>, out: Option<&Path>) -> Result<String, String> {
    let bytes = std::fs::read(svd).map_err(|e| format!("cannot read {}: {e}", svd.display()))?;
    let file = svd.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let stem = file.rsplit_once('.').map_or(file.as_str(), |f| f.0);
    let name = name.map_or_else(|| words(stem).join("_"), str::to_string);
    let plain = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !plain || name.is_empty() || name.as_bytes()[0].is_ascii_digit() {
        return Err(format!("`{name}` cannot name a package: use letters, digits and `_`, and `--as` to choose it"));
    }
    let (text, count, left) = package(&String::from_utf8_lossy(&bytes), &file)?;
    let dir = out.map_or_else(|| Path::new("bindings").join(&name), Path::to_path_buf);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = dir.join(format!("{name}.dovy"));
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let left = match left {
        0 => String::new(),
        1 => ", without one register of a size other than 8, 16 or 32 bits".into(),
        n => format!(", without {n} registers of a size other than 8, 16 or 32 bits"),
    };
    Ok(format!("Wrote {} with {count} peripherals{left}", path.display()))
}

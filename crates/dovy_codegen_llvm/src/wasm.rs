// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The module's IR for WebAssembly with 32-bit addresses.
//!
//! The program keeps the memory layout of the 64-bit targets: a stored
//! reference, the first word of a string (which holds a short string's
//! bytes) and a list's fields are 8 bytes wide, so MIR is lowered once for
//! every target. An address of `wasm32` is 4 bytes, so LLVM's `ptr` cannot
//! hold such a word. This pass rewrites the finished module: a value of
//! type `ptr` becomes an `i64`, and turns into an address only where memory
//! is read or written, a function is called through it, or it is passed to
//! a C function. The optimizer folds the conversions back into plain
//! addresses.
//!
//! Between Dovy functions, and to the runtime, a pointer travels as an
//! `i64`. A C function, a host function and an `@Export`ed one keep the
//! platform's convention, where it is an `i32`.

use std::collections::HashSet;
use std::fmt::Write as _;

/// The end of the value that starts `s`: up to a comma or a closing
/// bracket outside its own brackets and quotes.
fn value_end(s: &str) -> usize {
    let (mut depth, mut quoted) = (0usize, false);
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b')' | b']' | b'}' | b'>' if depth == 0 => return i,
            b')' | b']' | b'}' | b'>' => depth -= 1,
            b',' if depth == 0 => return i,
            _ => {}
        }
    }
    s.len()
}

/// `s` cut at the commas outside brackets and quotes.
fn split(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s.trim();
    while !rest.is_empty() {
        let n = value_end(rest);
        out.push(rest[..n].trim());
        rest = rest[n..].strip_prefix(',').unwrap_or("").trim_start();
    }
    out
}

/// The type at the start of `s`, and what follows it.
fn take_type(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    let close = match s.as_bytes().first() {
        Some(b'{') => b'}',
        Some(b'<') => b'>',
        Some(b'[') => b']',
        _ => {
            let n = s.find([' ', ',', ')', '(']).unwrap_or(s.len());
            return (&s[..n], s[n..].trim_start());
        }
    };
    let open = s.as_bytes()[0];
    let mut depth = 0;
    for (i, b) in s.bytes().enumerate() {
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return (&s[..=i], s[i + 1..].trim_start());
            }
        }
    }
    (s, "")
}

/// A type with its pointers as the words they are kept in.
fn wide(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for (i, word) in t.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        match word.strip_prefix("ptr") {
            Some(rest) if rest.is_empty() || rest == "," => {
                out.push_str("i64");
                out.push_str(rest);
            }
            _ => out.push_str(word),
        }
    }
    out
}

/// A pointer operand as an `i64`.
fn word(v: &str) -> String {
    let v = v.trim();
    if v.starts_with('%') || v == "poison" || v == "undef" {
        return v.into();
    }
    if v == "null" {
        return "0".into();
    }
    if let Some(n) = v.strip_prefix("inttoptr (i64 ").and_then(|r| r.strip_suffix(" to ptr)")) {
        return n.into();
    }
    format!("ptrtoint (ptr {v} to i64)")
}

/// The symbol called or defined in `s`, from its `@` to the bracket of its
/// parameters.
fn symbol(s: &str) -> Option<(usize, usize)> {
    let at = s.find('@')?;
    let end = match s[at + 1..].strip_prefix('"') {
        Some(rest) => at + 2 + rest.find('"')? + 1,
        None => at + s[at..].find('(')?,
    };
    Some((at, end))
}

/// The closing bracket of the one that starts `s`.
fn closing(s: &str) -> usize {
    1 + value_end(&s[1..].replace(',', ";"))
}

/// What marks a call through a pointer as one of a C function.
pub(crate) const C_CALL: &str = " \"dovy-c\"";

/// The functions of C's library that take or give a `size_t`, 4 bytes here:
/// the places of those parameters, and whether the result is one. A
/// declaration that says `c.Size` has 4 bytes there already; one that says
/// `u64` is given what it means on the other targets.
const SIZED: [(&str, &[usize], bool); 9] = [
    ("memcpy", &[2], false),
    ("memmove", &[2], false),
    ("memset", &[2], false),
    ("memcmp", &[2], false),
    ("memchr", &[2], false),
    ("strlen", &[], true),
    ("malloc", &[0], false),
    ("calloc", &[0, 1], false),
    ("realloc", &[1], false),
];

fn sized(symbol: &str) -> Option<(&'static [usize], bool)> {
    let name = symbol.trim_start_matches('@').trim_matches('"');
    SIZED.iter().find(|s| s.0 == name).map(|s| (s.1, s.2))
}

struct Pass {
    out: String,
    /// The functions that release what a block holds, which the runtime
    /// calls with the block, a list and a depth. Those with no use for the
    /// depth leave it out, which a call may not do here.
    drops: HashSet<String>,
    /// The C functions the module declares and the ones it defines for the
    /// host: their pointers are addresses.
    c: HashSet<String>,
    /// The values of the function at hand that have their address at hand
    /// too, under the same name with `.p`.
    known: HashSet<String>,
    next: usize,
    /// Whether the function at hand is one the host calls, which gives a
    /// pointer.
    gives_address: bool,
    /// The parameters the host gave as addresses, until the first block.
    pending: Vec<String>,
}

/// Whether the pointers of the function `symbol` are plain addresses.
fn is_c(symbol: &str) -> bool {
    let name = symbol.trim_start_matches('@').trim_matches('"');
    !name.starts_with("dovy_rt_")
        && !name.starts_with("dovy.")
        && !name.starts_with("dovy_entry")
        // A Dovy function that C calls back is one of C's.
        && (!name.starts_with("_D") || name.contains("cb$$"))
}

/// The word that says how a load or a store is made, and the rest.
fn how(rest: &str) -> (&str, &str) {
    let end = ["atomic ", "volatile "].iter().find(|w| rest.starts_with(**w)).map_or(0, |w| w.len());
    rest.split_at(end)
}

impl Pass {
    fn line(&mut self, text: &str) {
        self.out.push_str("  ");
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// The operand `v` as an address.
    fn address(&mut self, v: &str) -> String {
        let v = v.trim();
        if !v.starts_with('%') {
            return v.into();
        }
        if self.known.contains(v) {
            return format!("{v}.p");
        }
        self.next += 1;
        let t = format!("%.w{}", self.next);
        self.line(&format!("{t} = inttoptr i64 {v} to ptr"));
        t
    }

    /// One `TYPE [ATTRIBUTES] VALUE` of a call, with pointers as words, or
    /// as addresses for a C function.
    fn argument(&mut self, a: &str, address: bool) -> String {
        let (t, rest) = take_type(a);
        if t != "ptr" {
            return a.into();
        }
        // What stands between the type and the value says something about
        // a pointer, which a word is not.
        let mut value = rest;
        let mut attributes = String::new();
        loop {
            let word = value.split([' ', '(']).next().unwrap_or("");
            if !matches!(
                word,
                "sret" | "byval" | "align" | "nonnull" | "noundef" | "noalias" | "nocapture" | "readonly"
            ) {
                break;
            }
            let mut end = word.len();
            if value[end..].starts_with('(') {
                end += closing(&value[end..]) + 1;
            } else if word == "align" {
                end += 1 + value[end + 1..].find(' ').unwrap_or(0);
            }
            attributes.push_str(&value[..end]);
            attributes.push(' ');
            value = value[end..].trim_start();
        }
        if address {
            let v = self.address(value);
            return format!("ptr {attributes}{v}");
        }
        format!("i64 {}", word(value))
    }

    fn call(&mut self, dest: Option<&str>, head: &str, rest: &str, tail: &str) {
        // `rest` is `[ATTRIBUTES] TYPE CALLEE(ARGUMENTS) [ATTRIBUTES]`.
        let mut rest = rest;
        while let Some(r) = ["nonnull ", "noundef ", "zeroext ", "signext "].iter().find_map(|a| rest.strip_prefix(a)) {
            rest = r;
        }
        let (ret, after) = take_type(rest);
        // A variadic function's own type.
        let (signature, after) = match after.starts_with('(') {
            true => after.split_at(closing(after) + 1),
            false => ("", after),
        };
        let after = after.trim_start();
        let (callee, args_at) = match after.starts_with('@') {
            true => {
                let (_, end) = symbol(after).expect("a call names its function");
                (&after[..end], end)
            }
            false => {
                let end = after.find('(').expect("a call has arguments");
                (&after[..end], end)
            }
        };
        let close = args_at + closing(&after[args_at..]);
        let args = &after[args_at + 1..close];
        let attributes = after[close + 1..].trim_end();
        let through = attributes.contains(C_CALL.trim_start());
        let attributes = &attributes.replace(C_CALL, "");
        if callee.starts_with("@llvm.frameaddress") {
            // No code reads a frame here: there is no stack trace.
            let d = dest.expect("a frame's address is used");
            self.line(&format!("{d} = add i64 0, 0{tail}"));
            return;
        }
        let address = through || callee.starts_with("@llvm.") || self.c.contains(callee);
        let mut args: Vec<String> = split(args).into_iter().map(|a| self.argument(a, address)).collect();
        if args.len() == 2 && self.drops.contains(callee) {
            args.push("i64 0".into());
        }
        if let Some((places, result)) = sized(callee).filter(|_| address) {
            for &i in places {
                if let Some(v) = args[i].strip_prefix("i64 ") {
                    self.next += 1;
                    let t = format!("%.w{}", self.next);
                    self.line(&format!("{t} = trunc i64 {v} to i32"));
                    args[i] = format!("i32 {t}");
                }
            }
            if let Some(d) = dest.filter(|_| result && ret == "i64") {
                let args = args.join(", ");
                self.line(&format!("{d}.s = {head}call i32 {callee}({args}){attributes}{tail}"));
                self.line(&format!("{d} = zext i32 {d}.s to i64"));
                return;
            }
        }
        let signature = if signature.is_empty() { String::new() } else { format!("{signature} ") };
        let args = args.join(", ");
        let target = if callee.starts_with('%') { self.address(callee) } else { callee.to_string() };
        if address && ret == "ptr" {
            let Some(d) = dest else {
                self.line(&format!("{head}call ptr {signature}{target}({args}){attributes}{tail}"));
                return;
            };
            self.line(&format!("{d}.p = {head}call ptr {signature}{target}({args}){attributes}{tail}"));
            self.line(&format!("{d} = ptrtoint ptr {d}.p to i64"));
            self.known.insert(d.into());
            return;
        }
        let d = dest.map(|d| format!("{d} = ")).unwrap_or_default();
        self.line(&format!("{d}{head}call {} {signature}{target}({args}){attributes}{tail}", wide(ret)));
    }

    fn instruction(&mut self, line: &str) {
        let line = line.trim();
        // The metadata at the end holds no value.
        let cut = line.find(", !").unwrap_or(line.len());
        let (body, tail) = line.split_at(cut);
        let (dest, op) = match body.strip_prefix('%').and_then(|b| b.find(" = ")) {
            Some(at) => (Some(&body[..at + 1]), &body[at + 4..]),
            None => (None, body),
        };
        let (name, rest) = op.split_once(' ').unwrap_or((op, ""));
        let d = dest.unwrap_or("");
        match name {
            "alloca" => {
                let (t, more) = take_type(rest);
                self.line(&format!("{d}.p = alloca {}{more}", wide(t)));
                self.line(&format!("{d} = ptrtoint ptr {d}.p to i64"));
                self.known.insert(d.into());
            }
            "getelementptr" => {
                let (inbounds, rest) = match rest.strip_prefix("inbounds ") {
                    Some(r) => ("inbounds ", r),
                    None => ("", rest),
                };
                let parts = split(rest);
                let base = self.address(parts[1].strip_prefix("ptr ").expect("an address"));
                self.line(&format!(
                    "{d}.p = getelementptr {inbounds}{}, ptr {base}, {}",
                    parts[0],
                    parts[2..].join(", ")
                ));
                self.line(&format!("{d} = ptrtoint ptr {d}.p to i64"));
                self.known.insert(d.into());
            }
            "load" => {
                let (atomic, rest) = how(rest);
                let (t, rest) = take_type(rest);
                let rest = rest.trim_start_matches(", ").strip_prefix("ptr ").expect("an address");
                let (at, more) = operand(rest);
                let at = self.address(at);
                self.line(&format!("{d} = load {atomic}{}, ptr {at}{more}{tail}", wide(t)));
            }
            "store" => {
                let (atomic, rest) = how(rest);
                let (t, rest) = take_type(rest);
                let n = value_end(rest);
                let v = if t == "ptr" { word(&rest[..n]) } else { rest[..n].to_string() };
                let at = rest[n..].trim_start_matches(", ").strip_prefix("ptr ").expect("an address");
                let (at, more) = operand(at);
                let at = self.address(at);
                self.line(&format!("store {atomic}{} {v}, ptr {at}{more}{tail}", wide(t)));
            }
            "atomicrmw" | "cmpxchg" => {
                let at = rest.find("ptr ").expect("an address") + 4;
                let n = value_end(&rest[at..]);
                let a = self.address(&rest[at..at + n]);
                self.line(&format!("{d} = {name} {}{a}{}{tail}", &rest[..at], &rest[at + n..]));
            }
            "ptrtoint" | "inttoptr" => {
                let (from, rest) = take_type(rest);
                let (v, _) = rest.rsplit_once(" to ").expect("a conversion names its type");
                let v = if from == "ptr" { word(v) } else { v.into() };
                self.line(&format!("{d} = add i64 {v}, 0{tail}"));
            }
            "icmp" if rest.contains(" ptr ") => {
                let (pred, vals) = rest.split_once(" ptr ").unwrap();
                let v: Vec<String> = split(vals).into_iter().map(word).collect();
                self.line(&format!("{d} = icmp {pred} i64 {}{tail}", v.join(", ")));
            }
            "phi" if rest.starts_with("ptr ") => {
                let mut edges = Vec::new();
                for e in split(&rest[4..]) {
                    let inner = e.trim_start_matches('[').trim_end_matches(']').trim();
                    let n = value_end(inner);
                    edges.push(format!("[ {}{} ]", word(&inner[..n]), &inner[n..]));
                }
                self.line(&format!("{d} = phi i64 {}{tail}", edges.join(", ")));
            }
            "select" | "freeze" => {
                let v: Vec<String> = split(rest).into_iter().map(|a| self.argument(a, false)).collect();
                self.line(&format!("{d} = {name} {}{tail}", v.join(", ")));
            }
            "extractvalue" | "insertvalue" => {
                let (t, rest) = take_type(rest);
                let v: Vec<String> = split(rest)
                    .into_iter()
                    .map(|a| if a.starts_with("ptr ") { self.argument(a, false) } else { a.into() })
                    .collect();
                self.line(&format!("{d} = {name} {} {}{tail}", wide(t), v.join(", ")));
            }
            "ret" => {
                let (t, v) = take_type(rest);
                if t == "ptr" && self.gives_address {
                    let v = self.address(v);
                    self.line(&format!("ret ptr {v}{tail}"));
                } else if t == "ptr" {
                    self.line(&format!("ret i64 {}{tail}", word(v)));
                } else {
                    self.line(&format!("ret {} {v}{tail}", wide(t)));
                }
            }
            "call" => self.call(dest, "", rest, tail),
            // Never a tail call: the caller's frame may hold what it is
            // given.
            "tail" | "musttail" => self.call(dest, "", rest.trim_start_matches("call "), tail),
            _ => self.line(line),
        }
    }

    /// The words of the addresses the host gave, at the start of the first
    /// block.
    fn parameters(&mut self) {
        for v in std::mem::take(&mut self.pending) {
            self.line(&format!("{v} = ptrtoint ptr {v}.p to i64"));
            self.known.insert(v);
        }
    }

    /// A function's first line, and the lines that turn the addresses the
    /// host gives into words.
    fn define(&mut self, line: &str) {
        self.known.clear();
        self.gives_address = false;
        let (at, end) = symbol(line).expect("a function has a name");
        let close = end + closing(&line[end..]);
        let (head, name, params, rest) = (&line[..at], &line[at..end], &line[end + 1..close], &line[close..]);
        let host = self.c.contains(name);
        self.gives_address = host && head.contains(" ptr ");
        let mut entry = Vec::new();
        let mut list = Vec::new();
        for p in split(params) {
            let (t, v) = take_type(p);
            if t != "ptr" {
                list.push(p.to_string());
                continue;
            }
            let v = v.rsplit(' ').next().unwrap();
            if host {
                list.push(format!("ptr {}{v}.p", p[3..p.len() - v.len()].trim_start()));
                entry.push(v.to_string());
            } else {
                list.push(format!("i64 {v}"));
            }
        }
        if list.len() == 2 && self.drops.contains(name) {
            list.push("i64 %.depth".into());
        }
        let head = if host { head.to_string() } else { wide(head).replace(" nonnull ", " ") };
        let _ = writeln!(self.out, "{head}{name}({}{rest}", list.join(", "));
        self.pending = entry;
    }
}

/// Rewrite the module `ir` for `wasm32`.
pub fn rewrite(ir: &str) -> String {
    let mut p = Pass {
        out: String::with_capacity(ir.len() + ir.len() / 4),
        drops: HashSet::new(),
        c: HashSet::new(),
        known: HashSet::new(),
        next: 0,
        gives_address: false,
        pending: Vec::new(),
    };
    for line in ir.lines() {
        if line.starts_with("@.ti")
            && let Some((_, values)) = line.split_once("}> <{ ptr ")
        {
            p.drops.insert(values[..value_end(values)].into());
        }
        let host = line.starts_with("declare ") || line.starts_with("define ") && !line.starts_with("define internal");
        if (host || line.starts_with("define ") && line.contains("cb$$"))
            && let Some((at, end)) = symbol(line)
            && is_c(&line[at..end])
        {
            p.c.insert(line[at..end].into());
        }
    }
    let mut inside = false;
    for line in ir.lines() {
        if inside && line == "}" {
            inside = false;
            p.out.push_str("}\n");
        } else if inside && (line.ends_with(':') || line.is_empty()) {
            p.out.push_str(line);
            p.out.push('\n');
            p.parameters();
        } else if inside {
            // The first block may have no label.
            p.parameters();
            p.instruction(line);
        } else if line.starts_with("define ") {
            inside = true;
            p.define(line);
        } else if line.starts_with("declare ") {
            let (at, end) = symbol(line).expect("a function has a name");
            if let Some((places, result)) = sized(&line[at..end]) {
                let close = end + closing(&line[end..]);
                let mut params = split(&line[end + 1..close]);
                places.iter().for_each(|&i| params[i] = "i32");
                let head = if result { line[..at].replace("i64", "i32") } else { line[..at].into() };
                let _ = write!(p.out, "{head}{}({}{}", &line[at..end], params.join(", "), &line[close..]);
            } else if line[at..].starts_with("@llvm.") || p.c.contains(&line[at..end]) {
                p.out.push_str(line);
            } else {
                let close = end + closing(&line[end..]);
                let params: Vec<String> = split(&line[end + 1..close]).into_iter().map(wide).collect();
                let _ =
                    write!(p.out, "{}{}({}{}", wide(&line[..at]), &line[at..end], params.join(", "), &line[close..]);
            }
            p.out.push('\n');
        } else if line.starts_with("attributes ") {
            // There is no stack to walk.
            p.out.push_str(&line.replace(" uwtable", "").replace(" \"frame-pointer\"=\"all\"", ""));
            p.out.push('\n');
        } else if line.contains("constant <{") {
            p.out.push_str(&table(line));
            p.out.push('\n');
        } else {
            p.out.push_str(line);
            p.out.push('\n');
        }
    }
    p.out
}

/// A method table or a type's information: an address in constant data is
/// 4 bytes the linker fills in, then 4 zeros, which read together are the
/// address as a word.
fn table(line: &str) -> String {
    let (head, body) = line.split_once("<{").expect("a packed structure");
    let (types, values) = body.split_once("}> <{").expect("a structure's values");
    let (values, tail) = values.rsplit_once("}>").expect("a structure's end");
    let types: Vec<String> =
        split(types).into_iter().map(|t| if t == "ptr" { "ptr, i32".into() } else { t.into() }).collect();
    let values: Vec<String> = split(values)
        .into_iter()
        .map(|v| if v.starts_with("ptr ") { format!("{v}, i32 0") } else { v.into() })
        .collect();
    format!("{head}<{{ {} }}> <{{ {} }}>{tail}", types.join(", "), values.join(", "))
}

/// The operand that starts `s`, an address, and what follows it: a comma,
/// or the ordering of an atomic access.
fn operand(s: &str) -> (&str, &str) {
    let n = value_end(s);
    match s[..n].find(' ') {
        Some(at) if s.starts_with(['%', '@']) => s.split_at(at),
        _ => s.split_at(n),
    }
}

#[cfg(test)]
mod tests {
    use super::rewrite;

    fn body(ir: &str) -> Vec<String> {
        rewrite(ir).lines().map(|l| l.trim().to_string()).collect()
    }

    #[test]
    fn a_pointer_is_a_word_until_memory_is_touched() {
        let out = body(
            "define internal { ptr, i64 } @\"_Df\"(ptr %p1, i64 %p2) #0 !dbg !1 {\nb0:\n  %l0 = alloca ptr, align 8\n  store ptr null, ptr %l0\n  %t1 = getelementptr i8, ptr %p1, i64 16, !dbg !2\n  %t2 = load ptr, ptr %t1, align 1, !dbg !2\n  store ptr %t2, ptr %l0, !dbg !2\n  %t3 = insertvalue { ptr, i64 } poison, ptr %t2, 0, !dbg !2\n  ret { ptr, i64 } %t3\n}",
        );
        assert_eq!(
            out,
            [
                "define internal { i64, i64 } @\"_Df\"(i64 %p1, i64 %p2) #0 !dbg !1 {",
                "b0:",
                "%l0.p = alloca i64, align 8",
                "%l0 = ptrtoint ptr %l0.p to i64",
                "store i64 0, ptr %l0.p",
                "%.w1 = inttoptr i64 %p1 to ptr",
                "%t1.p = getelementptr i8, ptr %.w1, i64 16",
                "%t1 = ptrtoint ptr %t1.p to i64",
                "%t2 = load i64, ptr %t1.p, align 1, !dbg !2",
                "store i64 %t2, ptr %l0.p, !dbg !2",
                "%t3 = insertvalue { i64, i64 } poison, i64 %t2, 0, !dbg !2",
                "ret { i64, i64 } %t3",
                "}",
            ]
        );
    }

    #[test]
    fn the_host_and_c_keep_addresses() {
        let out = body(
            "declare ptr @\"strchr\"(ptr, i32)\ndeclare void @\"dovy_rt_retain\"(ptr)\ndefine ptr @\"seek\"(ptr %p1) #0 {\nb0:\n  %t1 = call ptr @\"strchr\"(ptr %p1, i32 7), !dbg !1\n  call void @\"dovy_rt_retain\"(ptr %t1), !dbg !1\n  ret ptr %t1\n}",
        );
        assert_eq!(
            out,
            [
                "declare ptr @\"strchr\"(ptr, i32)",
                "declare void @\"dovy_rt_retain\"(i64)",
                "define ptr @\"seek\"(ptr %p1.p) #0 {",
                "b0:",
                "%p1 = ptrtoint ptr %p1.p to i64",
                "%t1.p = call ptr @\"strchr\"(ptr %p1.p, i32 7), !dbg !1",
                "%t1 = ptrtoint ptr %t1.p to i64",
                "call void @\"dovy_rt_retain\"(i64 %t1), !dbg !1",
                "ret ptr %t1.p",
                "}",
            ]
        );
    }

    #[test]
    fn a_size_of_c_is_four_bytes() {
        let out = body(
            "declare ptr @\"memcpy\"(ptr, ptr, i64)\ndeclare i64 @\"strlen\"(ptr)\ndefine internal void @\"_Df\"(ptr %p1) #0 {\nb0:\n  %t1 = call i64 @\"strlen\"(ptr %p1), !dbg !1\n  %t2 = call ptr @\"memcpy\"(ptr %p1, ptr %p1, i64 %t1)\n  ret void\n}",
        );
        assert_eq!(out[0], "declare ptr @\"memcpy\"(ptr, ptr, i32)");
        assert_eq!(out[1], "declare i32 @\"strlen\"(ptr)");
        assert!(out.contains(&"%t1.s = call i32 @\"strlen\"(ptr %.w1), !dbg !1".to_string()), "{out:#?}");
        assert!(out.contains(&"%t1 = zext i32 %t1.s to i64".to_string()), "{out:#?}");
        assert!(out.contains(&"%.w4 = trunc i64 %t1 to i32".to_string()), "{out:#?}");
    }

    #[test]
    fn a_call_through_a_c_pointer_and_a_variadic_one() {
        let out = body(
            "declare i32 @\"printf\"(ptr, ...)\ndefine internal void @\"_D1a4cb$$f\"(ptr %p1) #0 {\nb0:\n  %t1 = call i32 %f(ptr %p1) \"dovy-c\", !dbg !1\n  %t2 = call i32 (ptr, ...) @\"printf\"(ptr %p1, i64 1)\n  ret void\n}",
        );
        assert_eq!(out[1], "define internal void @\"_D1a4cb$$f\"(ptr %p1.p) #0 {");
        assert!(out.contains(&"%t1 = call i32 %.w1(ptr %p1.p), !dbg !1".to_string()), "{out:#?}");
        assert!(out.contains(&"%t2 = call i32 (ptr, ...) @\"printf\"(ptr %p1.p, i64 1)".to_string()), "{out:#?}");
    }

    #[test]
    fn a_drop_function_takes_its_depth() {
        let out = body(
            "@.ti0 = private constant <{ ptr, ptr, i64, ptr, ptr }> <{ ptr @\"_Dd\", ptr null, i64 1, ptr null, ptr null }>, align 8\ndefine internal void @\"_Dd\"(ptr %p1, ptr %p2) #0 {\nb0:\n  ret void\n}",
        );
        assert_eq!(out[1], "define internal void @\"_Dd\"(i64 %p1, i64 %p2, i64 %.depth) #0 {");
    }

    #[test]
    fn tables_and_calls_through_them() {
        let out = body(
            "@.vt0 = private constant <{ i64, ptr }> <{ i64 1, ptr @\"_Df\" }>, align 8\ndefine internal ptr @\"_Dg\"(ptr %f) #0 {\nb0:\n  %t1 = call ptr %f(ptr @.vt0, ptr null), !dbg !1\n  %t2 = icmp ne ptr %t1, null\n  %t3 = phi ptr [ null, %b0 ], [ @.vt0, %b1 ]\n  ret ptr null\n}",
        );
        assert_eq!(
            out,
            [
                "@.vt0 = private constant <{ i64, ptr, i32 }> <{ i64 1, ptr @\"_Df\", i32 0 }>, align 8",
                "define internal i64 @\"_Dg\"(i64 %f) #0 {",
                "b0:",
                "%.w1 = inttoptr i64 %f to ptr",
                "%t1 = call i64 %.w1(i64 ptrtoint (ptr @.vt0 to i64), i64 0), !dbg !1",
                "%t2 = icmp ne i64 %t1, 0",
                "%t3 = phi i64 [ 0, %b0 ], [ ptrtoint (ptr @.vt0 to i64), %b1 ]",
                "ret i64 0",
                "}",
            ]
        );
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The conditions of chapter 32 in an editor: which are proved, which are
//! checked when the program runs, and why. Inline, only those someone wrote
//! (a clause, the `where` of a type) and that stay checked are shown: every
//! index and every `+` would be noise, so these are told on hover. The
//! compiler written in Dovy does the same (`src/compiler/src/lsp_proofs.dovy`).

use dovy_hir::FuncKind;
use dovy_hir::facts_report::{self, Condition};
use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange, TextSize};

use super::actions::node_at;
use super::analysis::{Analysis, Target};

/// How many places that still check a clause its hover names.
const MOST_NAMED: usize = 5;

/// The name and the text of each file.
fn files(a: &Analysis) -> Vec<(&str, &str)> {
    a.files.iter().map(|f| (f.display.as_str(), f.text.as_str())).collect()
}

/// The conditions of what is written at `offset`: of the innermost value,
/// call, index or operation there that has some. An arithmetic operation
/// tells its own only on its operator.
pub fn at(a: &Analysis, file: usize, offset: usize) -> Vec<Condition> {
    let root = a.files[file].parse.syntax();
    let Some(token) = root.token_at_offset(TextSize::from(offset as u32)).right_biased() else { return Vec::new() };
    let all = facts_report::conditions_of(&a.hir, &files(a), file, token.text_range());
    if all.is_empty() {
        return all;
    }
    let operator = token.parent().filter(|n| n.kind() == BIN_EXPR).map(|n| n.text_range());
    for n in token.parent_ancestors() {
        let here = n.text_range();
        let found: Vec<Condition> = all
            .iter()
            .filter(|c| c.range == here && (c.kind != "overflow" || operator == Some(here)))
            .cloned()
            .collect();
        let apart = matches!(n.kind(), BLOCK | LAMBDA | MATCH_ARM | CALL_EXPR | INDEX_EXPR | FUN_DECL);
        if !found.is_empty() || apart {
            return found;
        }
    }
    Vec::new()
}

/// Whether `text` is code, and not what the compiler says in words.
fn is_code(text: &str) -> bool {
    !["a ", "an ", "the call", "given by "].iter().any(|w| text.starts_with(w))
}

fn quoted(text: &str) -> String {
    if is_code(text) { format!("`{text}`") } else { text.to_string() }
}

/// What `c` needs, as its hover says it.
fn needed(c: &Condition) -> String {
    match c.kind {
        "overflow" => "a result that fits its type".into(),
        "type" => format!("a `{}`, which meets `{}`", c.name, c.needs),
        "requires" | "ensures" => format!("`{} {}`", c.kind, c.needs),
        // The one quotient that does not fit has a part of its own.
        "division" => match c.needs.split_once(" != 0") {
            Some((divisor, _)) if !divisor.contains(" or ") => quoted(&format!("{divisor} != 0")),
            None if !is_code(&c.needs) => c.needs.clone(),
            _ => "a quotient that fits its type".into(),
        },
        _ => quoted(&c.needs),
    }
}

/// Whether `c` is proved, and the facts that decide it with their lines,
/// unless all of them are `shown` already.
pub fn said(a: &Analysis, c: &Condition, shown: &[String]) -> String {
    let needs = needed(c);
    let facts: Vec<String> =
        c.facts.iter().map(|(text, at)| format!("{} (line {})", quoted(text), line(a, c.file, *at))).collect();
    let again = !facts.is_empty() && facts.iter().all(|f| shown.contains(f));
    let facts = facts.join(", ");
    if c.proved {
        if again {
            return format!("Proved by it, so not checked when the program runs: {needs}.");
        }
        let why = match (&c.given, facts.is_empty()) {
            (_, false) if c.given.is_some() => facts,
            (_, false) => format!("from {facts}"),
            (Some(package), true) if !package.is_empty() => format!("given by package {package}"),
            (Some(_), true) => "given by the root package".into(),
            (None, true) => "known while compiling".into(),
        };
        return format!("Proved, so not checked when the program runs: {needs}, {why}.");
    }
    let known = match facts.is_empty() {
        _ if again => String::new(),
        true => " Nothing is known of it here.".into(),
        false => format!(" Known here: {facts}."),
    };
    let limit = if c.limit.is_empty() {
        String::new()
    } else {
        format!(" The proof stopped at its limit of {} (`dovy check --facts`).", c.limit)
    };
    format!("Checked when the program runs: {needs}.{known}{limit}")
}

fn line(a: &Analysis, file: usize, at: usize) -> usize {
    let text = &a.files[file].text;
    text[..at.min(text.len())].matches('\n').count() + 1
}

/// The conditions of `range` that someone wrote and that are checked when
/// the program runs: where, the text shown there, and why.
pub fn hints(a: &Analysis, file: usize, range: TextRange) -> Vec<(TextSize, String, String)> {
    let all = facts_report::conditions_of(&a.hir, &files(a), file, range);
    let mut out: Vec<(TextSize, String, String)> = Vec::new();
    for c in all.iter().filter(|c| !c.proved && range.contains_range(c.range)) {
        let what = match c.kind {
            "requires" => &c.needs,
            "ensures" => &format!("ensures {}", c.needs),
            "type" => &c.name,
            _ => continue,
        };
        let why = said(a, c, &[]);
        match out.iter_mut().find(|h| h.0 == c.range.end()) {
            Some(h) => {
                h.1 += &format!(", {what}");
                h.2 += &format!("\n\n{why}");
            }
            None => out.push((c.range.end(), format!("checked: {what}"), why)),
        }
    }
    out
}

/// How `target` is shown on hover: a function with what it asks of its
/// callers and promises them.
pub fn described(a: &Analysis, target: Target) -> String {
    let mut out = a.describe(target);
    let of = match target {
        Target::Func(f) => Some(f),
        Target::Adt(d) => Some(a.hir.adt(d).ctor)
            .filter(|c| a.hir.funcs.get(c.0 as usize).is_some_and(|f| f.kind == FuncKind::Ctor { adt: d })),
        _ => None,
    };
    for l in of.map(|f| facts_report::contract_of(&a.hir, f)).unwrap_or_default() {
        let indent = if l.starts_with("type ") { "" } else { "    " };
        out += &format!("\n{indent}{l}");
    }
    out
}

/// The clause of a function or the `where` of a type that is written at
/// `offset`, its text, and where the program proves it and checks it.
pub fn clause_at(a: &Analysis, file: usize, offset: usize) -> Option<(TextRange, String, String)> {
    let (_, node) = a.condition_around(file, (offset + 1).min(a.files[file].text.len()))?;
    let text = node.text().to_string().split_whitespace().collect::<Vec<_>>().join(" ");
    let (word, needs) = text.split_once(' ')?;
    let decl = node.parent()?;
    let name = decl.children().find(|n| n.kind() == NAME)?;
    let (all, what) = if word == "where" {
        let all = facts_report::conditions_of_type(&a.hir, &files(a), &name.text().to_string(), needs);
        (all, "value")
    } else {
        let func = a.func_named_at(file, name.text_range())?;
        let ensures = word == "ensures";
        let all = facts_report::conditions_of_clause(&a.hir, &files(a), func, ensures, needs);
        (all, if ensures { "end" } else { "call" })
    };
    let count = |n: usize| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let checked: Vec<&Condition> = all.iter().filter(|c| !c.proved).collect();
    let met = if all.is_empty() {
        format!("No {what} of the program is held to it.")
    } else if checked.is_empty() {
        format!("Proved for {}: never checked when the program runs.", count(all.len()))
    } else {
        let mut places: Vec<String> = checked
            .iter()
            .take(MOST_NAMED)
            .map(|c| {
                let at = line(a, c.file, c.range.start().into());
                if c.file == file { format!("line {at}") } else { format!("{}:{at}", a.files[c.file].display) }
            })
            .collect();
        if checked.len() > MOST_NAMED {
            places.push("...".into());
        }
        let proved = match all.len() - checked.len() {
            0 => String::new(),
            n => format!("Proved for {}. ", count(n)),
        };
        format!("{proved}Checked when the program runs for {}: {}.", count(checked.len()), places.join(", "))
    };
    Some((node.text_range(), text, met))
}

/// The test to write before `c` for it to be proved, when what it needs is
/// said of names and numbers.
pub fn test_of(a: &Analysis, c: &Condition) -> Option<String> {
    match c.kind {
        "requires" => asked_by_call(a, c),
        // Each part says it of names, but those that are so of any.
        "index" if is_code(&c.needs) => {
            let parts = c.needs.split(" and ").filter(|p| p.chars().any(char::is_alphabetic));
            let all: Vec<&str> = parts.collect();
            (!all.is_empty() && !c.needs.contains(" or ")).then(|| all.join(" and "))
        }
        "division" => c.needs.split(" and ").next().filter(|p| p.ends_with(" != 0")).map(str::to_string),
        _ => None,
    }
}

/// The clause `c` with the arguments of its call in place of the
/// parameters.
fn asked_by_call(a: &Analysis, c: &Condition) -> Option<String> {
    let func = a.callee(c.file, c.range, None)?;
    let params = &a.hir.func(func).params;
    let call = node_at(a, c.file, c.range)?;
    let list = call.children().find(|n| n.kind() == ARG_LIST)?;
    let text_of = |n: SyntaxNode| a.text(c.file, n.text_range()).trim();
    let receiver = call.first_child().filter(|n| n.kind() == FIELD_EXPR).and_then(|n| n.first_child()).map(text_of);
    let mut args: Vec<(&str, &str)> = Vec::new();
    for (i, arg) in list.children().filter(|n| n.kind() == ARG).enumerate() {
        let named = arg.children().find(|n| n.kind() == NAME).map(text_of);
        let param = params.iter().filter(|p| p.name != "self").nth(i).filter(|p| !p.variadic);
        args.push((named.or(param.map(|p| p.name.as_str()))?, arg.last_child().map(text_of)?));
    }
    let text = c.needs.as_str();
    let is_word = |x: char| x.is_alphanumeric() || x == '_';
    let (mut out, mut at, mut before) = (String::new(), 0, "");
    while let Some(x) = text[at..].chars().next() {
        if x == '"' {
            return None;
        }
        if !is_word(x) {
            out.push(x);
            at += x.len_utf8();
            if !x.is_whitespace() {
                before = &text[at - x.len_utf8()..at];
            }
            continue;
        }
        let end = text[at..].find(|x| !is_word(x)).map_or(text.len(), |n| at + n);
        let word = &text[at..end];
        let kept = x.is_numeric()
            || before == "."
            || before == "is"
            || matches!(word, "and" | "or" | "not" | "in" | "is" | "true" | "false" | "null")
            || (text[end..].starts_with('(') && word != "old");
        let given = match word {
            "self" => Some(receiver?),
            _ if before != "." && params.iter().any(|p| p.name == word) => Some(args.iter().find(|x| x.0 == word)?.1),
            _ => None,
        };
        match given {
            Some(g) if is_plain(g) => out += g,
            None if kept => out += word,
            _ => return None,
        }
        before = word;
        at = end;
    }
    Some(out)
}

/// Whether `text` is a name, `a.b`, or a number: what a test of it says is
/// known after it.
fn is_plain(text: &str) -> bool {
    let named = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_');
    text.strip_prefix('-').unwrap_or(text).split('.').all(named)
}

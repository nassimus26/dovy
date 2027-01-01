// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Code without the tests whose answer is known (the lint
//! `known-condition`, chapter 18.5): the code a test always reaches stays,
//! the code nothing reaches goes. A test that calls something else than a
//! count is left alone, and so is one whose code has no simple form
//! without it, such as `while` with a test that is always true. The
//! compiler written in Dovy does the same (`src/compiler/src/lsp_known.dovy`).

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, SyntaxKind, SyntaxNode, TextRange, TextSize};

use super::actions::{Edit, Problem, node_at};
use super::analysis::Analysis;

/// A condition without its known tests.
enum Cond {
    Yes,
    No,
    Is(String),
}

/// What is left of a statement, or of an expression.
enum Left {
    Text(String),
    Gone,
    /// It has no simple form without its test.
    Stuck,
}

struct Cleaner<'a> {
    a: &'a Analysis,
    file: usize,
    text: &'a str,
    /// The tests, with their answers, and the arms that are never taken.
    tests: Vec<(TextRange, bool)>,
    arms: Vec<TextRange>,
    changed: bool,
    /// Someone has to look at the result: names moved to the code around
    /// them, or a value has lost one of its two types.
    look: bool,
    /// A test stays, since what is beside it has to run.
    stays: bool,
}

/// A file without some of its tests.
pub struct Cleaned {
    pub edits: Vec<Edit>,
    /// The program surely does the same.
    pub same: bool,
    /// None of the tests is left.
    pub whole: bool,
}

/// The edits that remove the tests of `problems` from `file`.
pub fn without<'p>(a: &Analysis, file: usize, problems: impl Iterator<Item = &'p Problem>) -> Option<Cleaned> {
    let mut c = Cleaner {
        a,
        file,
        text: &a.files[file].text,
        tests: Vec::new(),
        arms: Vec::new(),
        changed: false,
        look: false,
        stays: false,
    };
    let mut roots: Vec<SyntaxNode> = Vec::new();
    for p in problems {
        let node = node_at(a, file, p.range);
        if p.message.contains("this arm is never taken") {
            c.arms.push(p.range);
        } else {
            let never = p.message.contains(" is always false") || p.message.contains(" always fails");
            // Of a `require`, the message says what the whole of it does.
            let turned = p.message.contains("this `require` ") && node.as_ref().is_some_and(negated);
            c.tests.push((p.range, never == turned));
        }
        let root = node.and_then(|n| n.ancestors().filter(|x| matches!(x.kind(), FUN_BODY | BLOCK | LAMBDA)).last());
        if let Some(r) = root.filter(|r| !roots.contains(r)) {
            roots.push(r);
        }
    }
    let mut edits = Vec::new();
    for r in roots {
        c.changed = false;
        let new = c.whole(&r);
        let old = c.raw(r.text_range());
        if c.changed && new != old {
            edits.push(narrowed(file, r.text_range().start(), old, &new));
        }
    }
    (!edits.is_empty()).then_some(Cleaned { edits, same: !c.look, whole: !c.stays })
}

/// Whether the condition around the test `n` says the contrary of it.
fn negated(n: &SyntaxNode) -> bool {
    let has = |x: &SyntaxNode, k| x.children_with_tokens().any(|c| c.kind() == k);
    n.ancestors()
        .skip(1)
        .take_while(|x| matches!(x.kind(), PAREN_EXPR | PREFIX_EXPR | BIN_EXPR))
        .filter(|x| x.kind() == PREFIX_EXPR && has(x, NOT_KW))
        .count()
        % 2
        == 1
}

/// The edit that makes `new` of `old`, without the lines they share.
fn narrowed(file: usize, at: TextSize, old: &str, new: &str) -> Edit {
    let same = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    let start = old[..old.floor_char_boundary(same)].rfind('\n').map_or(0, |i| i + 1);
    let most = old.len().min(new.len()) - start;
    let same = old.bytes().rev().zip(new.bytes().rev()).take(most).take_while(|(a, b)| a == b).count();
    let tail = &old[old.ceil_char_boundary(old.len() - same)..];
    let kept = tail.find('\n').map_or(0, |i| tail.len() - i);
    let range = TextRange::new(at + size(start), at + size(old.len() - kept));
    (file, range, new[start..new.len() - kept].to_string())
}

fn size(n: usize) -> TextSize {
    TextSize::from(n as u32)
}

impl<'a> Cleaner<'a> {
    fn raw(&self, r: TextRange) -> &'a str {
        &self.text[std::ops::Range::<usize>::from(r)]
    }

    fn between(&self, a: TextSize, b: TextSize) -> &'a str {
        self.raw(TextRange::new(a, b))
    }

    fn touches(&self, n: &SyntaxNode) -> bool {
        let r = n.text_range();
        self.tests.iter().map(|t| t.0).chain(self.arms.iter().copied()).any(|t| r.contains_range(t))
    }

    /// The text of `n`, where nothing around it can go.
    fn whole(&mut self, n: &SyntaxNode) -> String {
        match self.left(n) {
            Left::Text(t) => t,
            Left::Gone | Left::Stuck => self.raw(n.text_range()).to_string(),
        }
    }

    fn left(&mut self, n: &SyntaxNode) -> Left {
        if !self.touches(n) {
            return Left::Text(self.raw(n.text_range()).to_string());
        }
        let had = (self.changed, self.look);
        let found = match n.kind() {
            IF_EXPR => self.without_if(n, n.parent().filter(|p| p.kind() == EXPR_STMT)),
            WHILE_STMT => self.without_while(n),
            EXPR_STMT => match n.first_child() {
                Some(x) if x.kind() == IF_EXPR => self.left(&x),
                Some(x) if self.holds(&x) => {
                    self.changed = true;
                    Left::Gone
                }
                _ => Left::Text(self.parts(n)),
            },
            _ => Left::Text(self.parts(n)),
        };
        if let Left::Stuck = found {
            (self.changed, self.look) = had;
            return Left::Text(self.parts(n));
        }
        found
    }

    /// Whether `n` is a `require` that always holds.
    fn holds(&mut self, n: &SyntaxNode) -> bool {
        let mut parts = n.children();
        n.kind() == CALL_EXPR
            && parts.next().is_some_and(|f| self.raw(f.text_range()) == "require")
            && parts
                .next()
                .and_then(|args| args.first_child())
                .and_then(|arg| arg.first_child())
                .is_some_and(|c| matches!(self.cond(&c), Cond::Yes))
    }

    /// The parts of `n` one after the other, without the statements and
    /// the arms that go.
    fn parts(&mut self, n: &SyntaxNode) -> String {
        let lists = matches!(n.kind(), BLOCK | LAMBDA | MATCH_ARM_LIST);
        let last = n.last_child();
        let mut out = String::new();
        // After something that goes, its line goes too.
        let mut skip = false;
        for part in n.children_with_tokens() {
            let part = match part {
                NodeOrToken::Token(t) => {
                    if skip && matches!(t.kind(), WHITESPACE | COMMA) {
                        continue;
                    }
                    if !(std::mem::take(&mut skip) && t.kind() == NEWLINE) {
                        out.push_str(t.text());
                    }
                    continue;
                }
                NodeOrToken::Node(x) => x,
            };
            skip = false;
            let gone = if n.kind() == MATCH_ARM_LIST {
                let pat = part.first_child().map(|p| p.text_range());
                let gone = pat.is_some_and(|p| self.arms.contains(&p));
                self.changed |= gone;
                gone
            } else {
                let had = (self.changed, self.look);
                match self.left(&part) {
                    Left::Text(t) => {
                        out.push_str(&t);
                        continue;
                    }
                    // The last statement of a block can be its value: the
                    // one before it must not become that.
                    _ if !lists || (last.as_ref() == Some(&part) && !ends_free(n)) => {
                        (self.changed, self.look) = had;
                        false
                    }
                    _ => true,
                }
            };
            if !gone {
                out.push_str(&if n.kind() == MATCH_ARM_LIST { self.whole(&part) } else { self.parts(&part) });
                continue;
            }
            out.truncate(out.trim_end_matches([' ', '\t']).len());
            skip = out.ends_with('\n');
        }
        out
    }

    fn without_while(&mut self, n: &SyntaxNode) -> Left {
        let Some(c) = n.children().find(|c| c.kind() != LABEL) else { return Left::Stuck };
        match self.cond(&c) {
            Cond::Yes => Left::Stuck,
            Cond::No => {
                self.changed = true;
                Left::Gone
            }
            Cond::Is(t) => Left::Text(self.replaced(n, &c, t)),
        }
    }

    /// `n` with the condition `c` written as `t`.
    fn replaced(&mut self, n: &SyntaxNode, c: &SyntaxNode, t: String) -> String {
        let mut out = String::new();
        for part in n.children_with_tokens() {
            match part {
                NodeOrToken::Token(x) => out.push_str(x.text()),
                NodeOrToken::Node(x) if x == *c => out.push_str(&t),
                // An `else` whose `if` goes, goes with it.
                NodeOrToken::Node(x) if x.kind() == ELSE_BRANCH => {
                    let had = (self.changed, self.look);
                    let inner = x.first_child().filter(|i| i.kind() == IF_EXPR && self.touches(i));
                    if let Some(Left::Gone) = inner.map(|i| self.without_if(&i, None)) {
                        out.truncate(out.trim_end().len());
                    } else {
                        (self.changed, self.look) = had;
                        out.push_str(&self.parts(&x));
                    }
                }
                NodeOrToken::Node(x) => out.push_str(&self.whole(&x)),
            }
        }
        out
    }

    /// `at` is the statement the `if` is, when it is one.
    fn without_if(&mut self, n: &SyntaxNode, at: Option<SyntaxNode>) -> Left {
        let parts: Vec<SyntaxNode> = n.children().collect();
        let [c, then, rest @ ..] = parts.as_slice() else { return Left::Stuck };
        let other = rest.first().and_then(|e| e.first_child());
        let (kept, dropped) = match self.cond(c) {
            Cond::Is(t) => return Left::Text(self.replaced(n, c, t)),
            Cond::Yes => (Some(then.clone()), other),
            Cond::No => (other, Some(then.clone())),
        };
        let Some(parent) = n.parent() else { return Left::Stuck };
        self.changed = true;
        // The code after what always leaves is reached no more.
        let end = kept
            .as_ref()
            .map(|k| if k.kind() == BLOCK { k.last_child().and_then(|s| s.first_child()) } else { Some(k.clone()) });
        self.look |= end.flatten().is_some_and(|e| matches!(e.kind(), RETURN_EXPR | BREAK_EXPR | CONTINUE_EXPR));
        match (parent.kind(), kept) {
            (_, None) if at.is_some() || parent.kind() == ELSE_BRANCH => Left::Gone,
            (_, None) => Left::Stuck,
            (_, Some(k)) if at.is_some() => match k.kind() {
                BLOCK => self.opened(&at.unwrap_or(k.clone()), &k),
                IF_EXPR => self.without_if(&k, at),
                _ => self.left(&k),
            },
            (ELSE_BRANCH, Some(k)) => Left::Text(self.whole(&k)),
            (kind, Some(k)) => {
                self.look = true;
                // `let a = if known then 1 else null` is an `Int?`.
                let null = |x: &SyntaxNode| self.raw(x.text_range()).trim() == "null";
                if kind == LOCAL_DECL && (null(&k) || dropped.as_ref().is_some_and(null)) {
                    return Left::Stuck;
                }
                let k = match k.kind() {
                    BLOCK if kind == MATCH_ARM => k,
                    BLOCK => match (k.first_child().filter(|s| s.kind() == EXPR_STMT), k.children().count()) {
                        (Some(s), 1) if !self.raw(k.text_range()).contains("//") => s.first_child().unwrap_or(s),
                        _ => return Left::Stuck,
                    },
                    _ => k,
                };
                let text = self.whole(&k);
                let bare = matches!(kind, LOCAL_DECL | RETURN_EXPR | ARG | PAREN_EXPR | MATCH_ARM | FUN_BODY)
                    || matches!(k.kind(), LITERAL | PATH_EXPR | PAREN_EXPR | STRING_LIT | CALL_EXPR | FIELD_EXPR);
                Left::Text(if bare { text } else { format!("({text})") })
            }
        }
    }

    /// The statements of `block`, in the place of the statement `at`.
    fn opened(&mut self, at: &SyntaxNode, block: &SyntaxNode) -> Left {
        let mut names = Vec::new();
        for s in block.children() {
            match s.kind() {
                // It ends with its block.
                USE_STMT => return Left::Stuck,
                LOCAL_DECL => {
                    names.extend(s.children().take(1).flat_map(|p| p.descendants()).filter(|x| x.kind() == NAME));
                }
                _ => {}
            }
        }
        // A name of the block must mean nothing else around it.
        let around = block.ancestors().filter(|x| matches!(x.kind(), FUN_DECL | FUN_BODY)).last();
        for name in &names {
            let text = self.raw(name.text_range());
            let clashes = around.as_ref().is_none_or(|f| {
                f.descendants_with_tokens().filter_map(|e| e.into_token()).any(|t| {
                    t.kind() == IDENT && t.text() == text && !block.text_range().contains_range(t.text_range())
                })
            });
            if clashes {
                return Left::Stuck;
            }
        }
        self.look |= !names.is_empty();
        let whole = self.whole(block);
        let inner = whole.strip_prefix('{').and_then(|t| t.strip_suffix('}')).unwrap_or(&whole);
        if inner.trim().is_empty() {
            return Left::Gone;
        }
        let inner = inner.trim_end();
        let lines = inner.trim_start_matches([' ', '\t']).strip_prefix('\n');
        let Some(lines) = lines else { return Left::Text(inner.trim_start().to_string()) };
        // As far left as the test was, unless a text has lines of its own.
        let own = |t: &str| t.len() - t.trim_start_matches([' ', '\t']).len();
        let start: usize = at.text_range().start().into();
        let line = self.text[..start].rfind('\n').map_or(0, |i| i + 1);
        let first = lines.lines().find(|l| !l.trim().is_empty()).map_or(0, own);
        let by = first.saturating_sub(own(&self.text[line..]));
        let fixed = block
            .descendants_with_tokens()
            .filter_map(|e| e.into_token())
            .any(|t| t.kind() != NEWLINE && t.kind() != WHITESPACE && t.text().contains('\n'));
        let moved: Vec<&str> = lines.split('\n').map(|l| if fixed { l } else { &l[by.min(own(l))..] }).collect();
        Left::Text(moved.join("\n").trim_start().to_string())
    }

    // ---------------------------------------------------------- conditions

    fn cond(&mut self, n: &SyntaxNode) -> Cond {
        let r = n.text_range();
        if let Some(&(_, yes)) = self.tests.iter().find(|t| t.0 == r)
            && self.is_quiet(n)
        {
            return if yes { Cond::Yes } else { Cond::No };
        }
        if !self.touches(n) {
            return Cond::Is(self.raw(r).to_string());
        }
        let has = |k: SyntaxKind| n.children_with_tokens().any(|t| t.kind() == k);
        let parts: Vec<SyntaxNode> = n.children().collect();
        match (n.kind(), parts.as_slice()) {
            (PAREN_EXPR, [x]) => match self.cond(x) {
                Cond::Is(t) => Cond::Is(format!("({t})")),
                known => known,
            },
            (PREFIX_EXPR, [x]) if has(NOT_KW) => match self.cond(x) {
                Cond::Yes => Cond::No,
                Cond::No => Cond::Yes,
                Cond::Is(t) => Cond::Is(format!("{}{t}", self.between(r.start(), x.text_range().start()))),
            },
            (BIN_EXPR, [x, y]) if has(AND_KW) || has(OR_KW) => {
                let and = has(AND_KW);
                let (a, b) = (self.cond(x), self.cond(y));
                // The answer that leaves the other side to decide.
                let open = |c: &Cond| matches!((c, and), (Cond::Yes, true) | (Cond::No, false));
                let known = |c: &Cond| !matches!(c, Cond::Is(_));
                if open(&a) {
                    self.changed = true;
                    return b;
                }
                if known(&a) {
                    return a;
                }
                if open(&b) {
                    self.changed = true;
                    return a;
                }
                if known(&b) && self.is_quiet(x) {
                    return b;
                }
                let Cond::Is(a) = a else { return a };
                let b = match b {
                    Cond::Is(t) => t,
                    _ => {
                        self.stays = true;
                        self.raw(y.text_range()).to_string()
                    }
                };
                Cond::Is(format!("{a}{}{b}", self.between(x.text_range().end(), y.text_range().start())))
            }
            _ => Cond::Is(self.parts(n)),
        }
    }

    /// Whether nothing is lost when `n` is not computed: it reads names
    /// and counts, and cannot fail.
    fn is_quiet(&self, n: &SyntaxNode) -> bool {
        let all = |n: &SyntaxNode| n.children().all(|c| self.is_quiet(&c));
        match n.kind() {
            LITERAL | PATH_EXPR | SELF_EXPR => true,
            PAREN_EXPR | RANGE_EXPR => all(n),
            IS_EXPR => n.first_child().is_some_and(|x| self.is_quiet(&x)),
            PREFIX_EXPR => {
                let x = n.first_child();
                let minus = n.children_with_tokens().any(|t| t.kind() == MINUS);
                x.is_some_and(|x| if minus { x.kind() == LITERAL } else { self.is_quiet(&x) })
            }
            BIN_EXPR => {
                let op = n.children_with_tokens().find(|t| {
                    matches!(t.kind(), AND_KW | OR_KW | IN_KW | LT | GT | LTEQ | GTEQ | EQ2 | NEQ | EQ3 | NEQ2 | NOT_KW)
                });
                op.is_some() && all(n)
            }
            FIELD_EXPR => {
                let Some(x) = n.first_child() else { return false };
                let name = self.raw(n.text_range()).rsplit('.').next().unwrap_or_default();
                let hir = &self.a.hir;
                let counted = self
                    .a
                    .expr_with_range(self.file, x.text_range())
                    .and_then(|t| hir.adt_of(t))
                    .is_some_and(|(a, _)| [hir.list, hir.map, hir.set].contains(&Some(a)));
                matches!(name, "count" | "isEmpty") && counted && self.is_quiet(&x)
            }
            CALL_EXPR => {
                let parts: Vec<SyntaxNode> = n.children().collect();
                let [f, args] = parts.as_slice() else { return false };
                let own = self.a.occ_at(self.file, f.text_range().start().into()).and_then(|o| self.a.def_of(o.target));
                matches!(self.raw(f.text_range()), "min" | "max" | "clamp")
                    && !own.is_some_and(|(file, _)| self.a.files[file].user)
                    && args.children().all(|a| all(&a))
            }
            _ => false,
        }
    }
}

/// Whether the block `n` gives no value: another statement may be its last.
fn ends_free(n: &SyntaxNode) -> bool {
    let Some(p) = n.parent().filter(|_| n.kind() == BLOCK) else { return n.kind() == MATCH_ARM_LIST };
    match p.kind() {
        FUN_BODY | WHILE_STMT | FOR_STMT => true,
        IF_EXPR | ELSE_BRANCH => {
            let mut whole = p.ancestors().skip_while(|x| matches!(x.kind(), IF_EXPR | ELSE_BRANCH));
            whole.next().is_some_and(|x| {
                x.kind() == EXPR_STMT && x.parent().is_some_and(|b| b.last_child() != Some(x.clone()) || ends_free(&b))
            })
        }
        _ => false,
    }
}

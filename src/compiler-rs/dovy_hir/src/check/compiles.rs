// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `assertCompiles(source)`, `assertCompileError(source, contains, at)`
//! and `assertCompileWarning(source, contains, at)` (13.9): the snippet is
//! compiled while the test is checked, with the declarations of the
//! test's package in scope, so an annotation's checks and generated code
//! are tested like any code. `assertExpands(source, snapshot)` compares
//! what the snippet's annotations generate with a snapshot (19.10). The call becomes `__compileAssertion(ok,
//! message)`, which fails the test with `message` when `ok` is false.

use super::*;
use dovy_syntax::ast;

impl BodyCk<'_> {
    pub(super) fn compile_assertion(&mut self, name: &str, args: &[ast::Arg], range: TextRange) -> ExprId {
        let mut source = None;
        let mut contains = String::new();
        let mut at = None;
        let mut snapshot = None;
        let mut positional = 0;
        for a in args {
            let Some(e) = a.expr() else { continue };
            let label = a.name().map(|n| n.syntax().text().to_string());
            let which = match label.as_deref() {
                Some(l) => l.to_string(),
                None => {
                    positional += 1;
                    let names =
                        if name == "assertExpands" { ["source", "snapshot", ""] } else { ["source", "contains", "at"] };
                    names.get(positional - 1).map_or(String::new(), |s| s.to_string())
                }
            };
            let x = self.expr(&e, Expect::Ty(Ty::Str));
            let text = self.known_text(x);
            match which.as_str() {
                "source" => source = text,
                "snapshot" if name == "assertExpands" => snapshot = text,
                "contains" if !matches!(name, "assertCompiles" | "assertExpands") => {
                    contains = text.unwrap_or_default()
                }
                "at" if !matches!(name, "assertCompiles" | "assertExpands") => at = text,
                _ => {
                    self.error(e.text_range(), format!("`{name}` takes no argument `{which}`"));
                    return self.error_expr(range);
                }
            }
        }
        let Some(source) = source else {
            self.error_help(
                range,
                format!("`{name}` takes the code to compile as text the compiler knows"),
                "write it as a string: `assertCompiles(\"\"\" ... \"\"\")`".to_string(),
            );
            return self.error_expr(range);
        };
        let (errors, warnings, generated) = self.compile_snippet(&source);
        if name == "assertExpands" && errors.is_empty() && !generated.is_empty() {
            let Some(snapshot) = snapshot.filter(|s| !s.is_empty()) else {
                self.error_help(
                    range,
                    "`assertExpands` takes the name of its snapshot".to_string(),
                    "name it: `assertExpands(\"...\", snapshot = \"point_builder\")`".to_string(),
                );
                return self.error_expr(range);
            };
            let text = self.alloc(ExprKind::Lit(Lit::Str(generated)), Ty::Str, range);
            let file = self.alloc(ExprKind::Lit(Lit::Str(snapshot)), Ty::Str, range);
            return self
                .prelude_call("__snapshotText", vec![text, file], range)
                .unwrap_or_else(|| self.error_expr(range));
        }
        let shown = |list: &[(String, String)]| {
            list.iter().map(|(m, at)| format!("  {m} (at `{at}`)")).collect::<Vec<_>>().join("\n")
        };
        let (ok, message) = match name {
            "assertExpands" if errors.is_empty() => {
                (false, "expected the annotations to generate code, but they generated none".to_string())
            }
            "assertCompiles" | "assertExpands" => match errors.first() {
                None => (true, String::new()),
                Some(_) => (false, format!("expected the code to compile, but:\n{}", shown(&errors))),
            },
            _ => {
                let (list, what) =
                    if name == "assertCompileError" { (&errors, "error") } else { (&warnings, "warning") };
                let hit = list.iter().any(|(m, text)| {
                    m.contains(&contains)
                        && at.as_ref().is_none_or(|a| text.trim() == a.trim() || text.contains(a.as_str()))
                });
                let wanted = match &at {
                    Some(a) => format!("a compile {what} containing `{contains}` at `{a}`"),
                    None => format!("a compile {what} containing `{contains}`"),
                };
                if hit {
                    (true, String::new())
                } else if list.is_empty() {
                    (false, format!("expected {wanted}, but the code compiled without one"))
                } else {
                    (false, format!("expected {wanted}, but got:\n{}", shown(list)))
                }
            }
        };
        let ok = self.alloc(ExprKind::Lit(Lit::Bool(ok)), Ty::Bool, range);
        let message = self.alloc(ExprKind::Lit(Lit::Str(message)), Ty::Str, range);
        self.prelude_call("__compileAssertion", vec![ok, message], range).unwrap_or_else(|| self.error_expr(range))
    }

    /// The errors and the warnings of `source` compiled with the
    /// declarations of this package's other code, each with the text it
    /// points at, and what annotations generated for the types it declares.
    #[allow(clippy::type_complexity)]
    fn compile_snippet(&mut self, source: &str) -> (Vec<(String, String)>, Vec<(String, String)>, String) {
        let snippet = dovy_syntax::parse(source);
        let declared: std::collections::HashSet<String> =
            snippet.tree().decls().filter_map(|d| crate::collect::name_of(&d).map(|(n, _)| n)).collect();
        // One root per file of the package, found through what was
        // collected from it.
        let pkg = self.cx.pkgs.pkg_of(self.file);
        let mut roots: Vec<(usize, SyntaxNode)> = Vec::new();
        for s in &self.cx.sources {
            let (file, node) = match s {
                Source::Fun { file, node }
                | Source::Const { file, node }
                | Source::Ctor { file, node }
                | Source::Lazy { file, node } => (file, node),
                Source::Default { file, expr } => (file, expr),
                Source::Test { file, node, .. } => (file, node),
                _ => continue,
            };
            let file = *file;
            if self.cx.pkgs.pkg_of(file) != pkg || self.cx.is_runner(file) || roots.iter().any(|(f, _)| *f == file) {
                continue;
            }
            if let Some(root) = node.ancestors().last() {
                roots.push((file, root));
            }
        }
        // A file of annotations alone has no function: its `apply` blocks.
        for a in &self.cx.applies {
            let node = match &a.act {
                crate::wrap::Act::Wrap { lambda, .. } => lambda,
                crate::wrap::Act::Register { entry, .. } => entry,
                crate::wrap::Act::Check { block } => block,
            };
            if self.cx.pkgs.pkg_of(a.file) == pkg
                && !roots.iter().any(|(f, _)| *f == a.file)
                && let Some(root) = node.ancestors().last()
            {
                roots.push((a.file, root));
            }
        }
        roots.sort_by_key(|(f, _)| *f);
        let mut context = String::new();
        for (_, root) in &roots {
            for d in root.children() {
                let kind = d.kind();
                if matches!(kind, TEST_DECL | BENCH_DECL | IMPORT | ERROR) {
                    continue;
                }
                let name = crate::collect::name_of(&d).map(|(n, _)| n);
                if name.as_ref().is_some_and(|n| declared.contains(n) || n == "main") {
                    continue;
                }
                context.push_str(&d.text().to_string());
                context.push('\n');
            }
        }
        // One file, the snippet first: what is private to a file of the
        // package is in scope, and the snippet keeps its positions.
        // A program, so that every declaration is checked: with a `main`
        // when the snippet has none.
        if !declared.contains("main") {
            context.push_str("fun main() {}\n");
        }
        let files = [dovy_syntax::parse(&format!("{source}\n{context}"))];
        let (mut hir, diags) = crate::check_view(&files, &[""], &[], &[], None, false);
        let pointed = |d: &crate::Diagnostic| {
            if d.file == 0 && usize::from(d.range.end()) <= source.len() {
                source.get(usize::from(d.range.start())..usize::from(d.range.end())).unwrap_or_default().to_string()
            } else {
                String::new()
            }
        };
        // In the order of the code, then of the messages, as both
        // compilers list them.
        let listed = |list: Vec<&crate::Diagnostic>| {
            let mut out: Vec<(usize, String, String)> =
                list.into_iter().map(|d| (usize::from(d.range.start()), d.message.clone(), pointed(d))).collect();
            out.sort();
            out.dedup();
            out.into_iter().map(|(_, m, at)| (m, at)).collect::<Vec<_>>()
        };
        let errors = listed(diags.iter().collect());
        let warnings = listed(hir.warnings.iter().filter(|d| d.file == 0).collect());
        hir.declared.retain(|(.., on)| declared.contains(on));
        let mut quoted = std::mem::take(&mut hir.quoted);
        quoted.retain(|(adt, ..)| declared.contains(&hir.adts[adt.0 as usize].name));
        let generated = crate::expansion("", &hir, 0, &quoted).trim().to_string();
        (errors, warnings, generated)
    }
}

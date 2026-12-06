//! Lowering from syntax trees to MIR.
//!
//! In the full pipeline this step reads the typed HIR. Until the type
//! checker exists (Phase 1, step 1), it lowers the subset of the language
//! that needs no types: functions without parameters or results, calls
//! between them, and `print` of a string literal. Everything else is
//! reported precisely as not compiled yet, never miscompiled.

use dovy_syntax::ast::{self, AstNode};
use dovy_syntax::{Parse, SyntaxKind, SyntaxNode, TextRange};
use std::collections::HashMap;

use crate::{Block, Callee, FuncId, Function, Inst, Operand, Program, RuntimeFn, mangle};

/// A problem in the program, pointing into one of the package's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Index into the files passed to [`lower_package`].
    pub file: usize,
    pub range: TextRange,
    pub message: String,
    pub help: Option<String>,
}

const SUBSET: &str = "this build compiles functions without parameters or results, calls between them, and `print` of a string literal; the rest of the language arrives with the type checker";

/// Lower every file of the package `package` into one program.
pub fn lower_package(package: &[&str], files: &[Parse]) -> Result<Program, Vec<Diagnostic>> {
    let mut cx = Lowering { package, program: Program::default(), diags: Vec::new(), funcs: HashMap::new() };
    let decls = cx.collect(files);
    for (file, id, decl) in &decls {
        cx.lower_fun(*file, *id, decl);
    }
    if cx.program.entry.is_none() && cx.diags.is_empty() {
        cx.diags.push(Diagnostic {
            file: 0,
            range: TextRange::empty(0.into()),
            message: "this program has no `fun main`".into(),
            help: Some("a program starts at `fun main() { ... }` in `src/main.dovy`".into()),
        });
    }
    if cx.diags.is_empty() { Ok(cx.program) } else { Err(cx.diags) }
}

struct Lowering<'a> {
    package: &'a [&'a str],
    program: Program,
    diags: Vec<Diagnostic>,
    funcs: HashMap<String, FuncId>,
}

impl Lowering<'_> {
    fn error(&mut self, file: usize, node: &SyntaxNode, message: impl Into<String>, help: Option<&str>) {
        self.diags.push(Diagnostic {
            file,
            range: node.text_range(),
            message: message.into(),
            help: help.map(str::to_string),
        });
    }

    fn not_yet(&mut self, file: usize, node: &SyntaxNode, what: &str) {
        self.error(file, node, format!("{what} is not compiled yet"), Some(SUBSET));
    }

    /// Declare every function first, so calls may refer to functions
    /// declared later or in another file of the package.
    fn collect(&mut self, files: &[Parse]) -> Vec<(usize, FuncId, ast::FunDecl)> {
        let mut out = Vec::new();
        for (file, parse) in files.iter().enumerate() {
            for decl in parse.tree().decls() {
                let Some(fun) = ast::FunDecl::cast(decl.clone()) else {
                    if decl.kind() != SyntaxKind::IMPORT {
                        self.not_yet(file, &decl, &format!("a {}", describe_decl(decl.kind())));
                    } else {
                        self.not_yet(file, &decl, "an import");
                    }
                    continue;
                };
                let Some(name) = fun.name() else { continue };
                let name = name.text();
                if self.funcs.contains_key(&name) {
                    self.error(file, fun.name().unwrap().syntax(), format!("`{name}` is declared twice"), None);
                    continue;
                }
                let id = FuncId(self.program.functions.len() as u32);
                self.program.functions.push(Function {
                    name: name.clone(),
                    symbol: mangle(self.package, &name),
                    blocks: Vec::new(),
                });
                if name == "main" {
                    self.program.entry = Some(id);
                }
                self.funcs.insert(name, id);
                out.push((file, id, fun));
            }
        }
        out
    }

    fn lower_fun(&mut self, file: usize, id: FuncId, fun: &ast::FunDecl) {
        let node = fun.syntax();
        if node.children().any(|c| matches!(c.kind(), SyntaxKind::ANNOTATION | SyntaxKind::MODIFIERS)) {
            self.not_yet(file, node, "a function with annotations or modifiers");
            return;
        }
        if fun.has_receiver() || fun.has_type_params() {
            self.not_yet(file, node, "an extension or generic function");
            return;
        }
        if let Some(params) = fun.param_list()
            && params.params().next().is_some()
        {
            self.not_yet(file, params.syntax(), "a function with parameters");
            return;
        }
        if let Some(ret) = fun.ret_type() {
            self.not_yet(file, ret.syntax(), "a declared result type");
            return;
        }
        let mut block = Block::default();
        match fun.body() {
            None => self.error(file, node, "this function has no body", Some("add `{ ... }` or `= expression`")),
            Some(body) => {
                if let Some(b) = body.block() {
                    for stmt in b.stmts() {
                        self.lower_stmt(file, &stmt, &mut block);
                    }
                } else if let Some(e) = body.expr() {
                    self.lower_expr(file, &e, &mut block);
                }
            }
        }
        self.program.functions[id.0 as usize].blocks.push(block);
    }

    fn lower_stmt(&mut self, file: usize, stmt: &SyntaxNode, block: &mut Block) {
        match ast::ExprStmt::cast(stmt.clone()) {
            Some(s) => {
                if let Some(e) = s.expr() {
                    self.lower_expr(file, &e, block);
                }
            }
            None if stmt.kind() == SyntaxKind::ERROR => {}
            None => self.not_yet(file, stmt, &format!("a {}", describe_stmt(stmt.kind()))),
        }
    }

    fn lower_expr(&mut self, file: usize, expr: &SyntaxNode, block: &mut Block) {
        let Some(call) = ast::CallExpr::cast(expr.clone()) else {
            if expr.kind() != SyntaxKind::ERROR {
                self.not_yet(file, expr, "this expression");
            }
            return;
        };
        let callee = call.callee().and_then(ast::PathExpr::cast).and_then(|p| p.name_ref());
        let Some(callee) = callee else {
            self.not_yet(file, expr, "a call of anything but a function name");
            return;
        };
        if let Some(lambda) = call.trailing_lambda() {
            self.not_yet(file, &lambda, "a lambda");
            return;
        }
        let args: Vec<ast::Arg> = call.arg_list().map(|l| l.args().collect()).unwrap_or_default();
        let name = callee.text();
        if let Some(&id) = self.funcs.get(&name) {
            if let Some(arg) = args.first() {
                self.error(file, arg.syntax(), format!("`{name}` takes no arguments"), None);
                return;
            }
            block.insts.push(Inst::Call { callee: Callee::Func(id), args: vec![] });
            return;
        }
        if name == "print" {
            self.lower_print(file, expr, &args, block);
            return;
        }
        let help = closest(&name, self.funcs.keys().map(String::as_str).chain(["print"]))
            .map(|s| format!("did you mean `{s}`?"));
        self.error(file, callee.syntax(), format!("cannot find `{name}`"), help.as_deref());
    }

    fn lower_print(&mut self, file: usize, call: &SyntaxNode, args: &[ast::Arg], block: &mut Block) {
        let [arg] = args else {
            self.error(file, call, "`print` takes one argument: the text to print", None);
            return;
        };
        if arg.name().is_some() || arg.is_spread() {
            self.error(file, arg.syntax(), "`print` takes one plain argument", None);
            return;
        }
        let text = arg.expr().and_then(ast::StringLit::cast);
        let Some(text) = text else {
            self.not_yet(file, arg.syntax(), "printing anything but a string literal");
            return;
        };
        let Some(value) = text.value() else {
            self.not_yet(file, text.syntax(), "string interpolation");
            return;
        };
        let len = value.len() as u64;
        let data = self.program.add_data(value.into_bytes());
        block.insts.push(Inst::Call {
            callee: Callee::Runtime(RuntimeFn::Print),
            args: vec![Operand::DataAddr(data), Operand::Size(len)],
        });
    }
}

fn describe_decl(kind: SyntaxKind) -> &'static str {
    match kind {
        SyntaxKind::VALUE_DECL => "`value` declaration",
        SyntaxKind::CLASS_DECL => "`class` declaration",
        SyntaxKind::TRAIT_DECL => "`trait` declaration",
        SyntaxKind::ENUM_DECL => "`enum` declaration",
        SyntaxKind::EXTEND_DECL => "`extend` block",
        SyntaxKind::CONST_DECL => "`const` declaration",
        SyntaxKind::LET_DECL => "top-level `let`",
        SyntaxKind::TYPE_ALIAS => "type alias",
        SyntaxKind::TEST_DECL => "test",
        SyntaxKind::BENCH_DECL => "benchmark",
        SyntaxKind::ANNOTATION_DECL => "annotation declaration",
        _ => "declaration",
    }
}

fn describe_stmt(kind: SyntaxKind) -> &'static str {
    match kind {
        SyntaxKind::LOCAL_DECL => "local binding",
        SyntaxKind::ASSIGN_STMT => "assignment",
        SyntaxKind::FOR_STMT => "`for` loop",
        SyntaxKind::WHILE_STMT => "`while` loop",
        SyntaxKind::USE_STMT => "`use` binding",
        SyntaxKind::ASSERT_STMT => "`assert`",
        SyntaxKind::FUN_DECL => "local function",
        _ => "statement",
    }
}

/// The candidate closest to `name` by edit distance, if it is close.
fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let limit = (name.chars().count() / 3).max(1);
    candidates.map(|c| (edit_distance(name, c), c)).filter(|(d, _)| *d <= limit).min().map(|(_, c)| c)
}

/// Edit distance counting a swap of two neighbours as one edit, since
/// `pritn` for `print` is the most common typo.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lower(src: &str) -> Result<Program, Vec<Diagnostic>> {
        lower_package(&["app"], &[dovy_syntax::parse(src)])
    }

    #[test]
    fn hello_world() {
        let program =
            lower("fun main() {\n    print(\"Hello, Dovy\")\n    greet()\n}\nfun greet() = print(\"hi\")\n").unwrap();
        let text = program.to_string();
        assert!(text.contains("call dovy_rt_print(&d0, 11)"), "{text}");
        assert!(text.contains("call f1()"), "{text}");
        assert_eq!(program.entry, Some(FuncId(0)));
        assert_eq!(program.functions[1].symbol, "_DV3app5greet");
    }

    #[test]
    fn unsupported_is_reported_not_miscompiled() {
        let errs = lower("fun main() {\n    let x = 1\n    print(\"a $x\")\n}\n").unwrap_err();
        assert_eq!(errs.len(), 2);
        assert!(errs[0].message.contains("local binding"));
        assert!(errs[1].message.contains("interpolation"));
    }

    #[test]
    fn suggestions() {
        let errs = lower("fun main() {\n    pritn(\"x\")\n}\n").unwrap_err();
        assert_eq!(errs[0].message, "cannot find `pritn`");
        assert_eq!(errs[0].help.as_deref(), Some("did you mean `print`?"));
    }

    #[test]
    fn missing_main() {
        let errs = lower("fun helper() {}\n").unwrap_err();
        assert!(errs[0].message.contains("no `fun main`"));
    }
}

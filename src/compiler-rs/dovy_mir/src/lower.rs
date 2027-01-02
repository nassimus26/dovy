// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lowering from the checked HIR to MIR.
//!
//! The HIR has no errors left when it gets here: the driver lowers only a
//! package whose checking reported nothing.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use dovy_hir as hir;
use dovy_hir::{AdtKind, ExprId, ExprKind, FnMarks, FuncKind, Hir, Ty};

use crate::effects::What;

mod affine;
mod alone;
mod array;
mod borrow;
mod called;
mod carried;
mod close;
mod closure;
mod counter;
mod element;
mod eq;
mod filled;
mod foreign;
mod fuse;
mod half;
mod idiom;
mod inplace;
mod lazy;
mod lending;
mod level;
mod list;
mod marks;
mod nest;
mod range;
mod rc;
mod reduce;
mod rooms;
mod settled;
mod simd;
mod small;
mod stepped;
mod string;
mod task;
mod texts;
mod typetest;
pub(crate) mod unwind;
mod update;
mod walked;
mod within;

use rc::at;

use crate::{
    Base, BinOp, Block, BlockId, Callee, Const, DbgTy, FuncId, Function, Layout, LayoutField, LayoutId, Loc, LocalId,
    MTy, Num, OBJECT_HEADER, Operand, Place, Program, RuntimeFn, Rvalue, STRING, Site, SourceFile, Statement, Stmt,
    Terminator, TrapKind, UnOp, VTABLE_HEADER_WORDS, VTable, VTableId, Var, mangle,
};

/// Lower a checked package. `files` are the package's source files, in
/// the order of `Span::file`; `locate` turns a span into the line and
/// column of its start.
///
/// Generic functions are lowered once for each list of type arguments a
/// lowered function calls them with, starting from the functions that are
/// not generic.
pub fn lower(
    hir: &Hir,
    package: &[&str],
    ptr_bytes: u32,
    files: Vec<SourceFile>,
    locate: &dyn Fn(hir::Span) -> Loc,
) -> Program {
    lower_for(hir, package, ptr_bytes, files, locate, None)
}

/// The cells of a live session (chapter 18.7) that each declared a `lazy
/// let` of the notebook last, by its name.
pub type Session = HashMap<String, u32>;

/// `lower`; with a `session`, for a library that a running process loads
/// beside others of the same session. What the libraries share is then
/// found by name: the cells of `lazy let`s, and the classes type tests
/// compare.
pub fn lower_for(
    hir: &Hir,
    package: &[&str],
    ptr_bytes: u32,
    files: Vec<SourceFile>,
    locate: &dyn Fn(hir::Span) -> Loc,
    session: Option<&Session>,
) -> Program {
    let given = files.clone();
    lower_with(hir, package, ptr_bytes, files, locate, session, false)
        .or_else(|| lower_with(hir, package, ptr_bytes, given, locate, session, true))
        .expect("nothing to start again for")
}

/// [`lower_for`]; none when a function turned out to be run that the search
/// for lists that only their field has did not read: with `shared_lists`
/// every list may be shared.
fn lower_with(
    hir: &Hir,
    package: &[&str],
    ptr_bytes: u32,
    files: Vec<SourceFile>,
    locate: &dyn Fn(hir::Span) -> Loc,
    session: Option<&Session>,
    shared_lists: bool,
) -> Option<Program> {
    let mut program = Program::new(ptr_bytes);
    program.files = files;
    let recognised = idiom::recognise(hir);
    let mut l = Lower {
        hir,
        no_alloc: hir::marked(hir, "NoAlloc"),
        no_fail: hir::marked(hir, "NoFail"),
        no_suspend: hir::marked(hir, "NoSuspend"),
        let_go: Vec::new(),
        let_go_ids: HashMap::new(),
        lock_classes: HashMap::new(),
        recognised: &recognised,
        session,
        tys: hir.tys.clone(),
        program,
        adts: HashMap::new(),
        nullables: HashMap::new(),
        funcs: HashMap::new(),
        boxed_funcs: HashMap::new(),
        lending: HashMap::new(),
        lent_slots: HashMap::new(),
        lets_followed: 0,
        self_returning: HashMap::new(),
        unchecked: None,
        update_alone: None,
        alone: None,
        alone_forms: None,
        own_lists: None,
        shared_lists,
        queue: VecDeque::new(),
        locate,
        dyn_layout: None,
        fn_layout: None,
        lambdas: HashMap::new(),
        envs: HashMap::new(),
        task_entries: HashMap::new(),
        class_ids: HashMap::new(),
        pending_classes: Vec::new(),
        bits_layout: None,
        digits_layout: None,
        frame_layouts: HashMap::new(),
        only_called: HashMap::new(),
        vtables: HashMap::new(),
        type_ids: HashMap::new(),
        tabled: Vec::new(),
        held: HashSet::new(),
        casts: Vec::new(),
        cast_ids: HashMap::new(),
        next_func: 0,
        managed_tys: HashMap::new(),
        closed_fns: HashMap::new(),
        changes: HashMap::new(),
        written_calls: HashMap::new(),
        ends: HashMap::new(),
        names_kept: dovy_hir::costs_report::counts_asked()
            || hir.annotations.iter().any(|u| hir.builtin_name_of(u.ann) == Some("NoCount")),
        drops: HashMap::new(),
        dropping: false,
        closers: HashMap::new(),
        eq_fns: HashMap::new(),
        hash_fns: HashMap::new(),
        recursive_tys: HashMap::new(),
        ffi: HashMap::new(),
        callbacks: HashMap::new(),
        callback_entries: HashMap::new(),
        ffi_ptrs: HashMap::new(),
        ffi_vars: HashMap::new(),
        retains: HashMap::new(),
        traces: HashMap::new(),
        tasks_held: HashMap::new(),
        fns_kept: HashMap::new(),
        infos: HashMap::new(),
        cyclic: HashMap::new(),
        symbols: HashMap::new(),
    };
    for (id, def) in hir.adts.iter().enumerate() {
        if def.generics.is_empty() {
            l.layout(Ty::Adt(hir::AdtId(id as u32)));
        }
    }
    for (i, def) in hir.funcs.iter().enumerate() {
        // A C function has no Dovy body: its calls go through a thunk.
        // `Ptr` and `c.Str` are never constructed: C gives them.
        let raw_ctor = matches!(def.kind, FuncKind::Ctor { adt } if [hir.ptr, hir.cstr, hir.cfn].contains(&Some(adt)));
        // The prelude's functions are lowered when something reaches them,
        // so a program carries none of its string tables unless it uses
        // them.
        let prelude = def.span.file == hir.prelude_file;
        // So are the standard library's packages: a program that imports
        // `ml` for one layer does not compile the others, nor every
        // kernel behind them. The program's own packages and its
        // dependencies are lowered whole: something may find their
        // functions by name (a script's host, a test runner). The packages
        // `import rust` makes hold a whole crate, and nothing finds their
        // functions but the program's code (chapter 15.4).
        let library = hir.file_packages.get(def.span.file).is_some_and(|p| {
            p.starts_with("std.") || p.rsplit('.').next().is_some_and(|name| name.starts_with("__rust_"))
        });
        let lazy = library && hir.entry != Some(hir::FuncId(i as u32));
        if def.generics.is_empty() && !hir.foreign.contains(&hir::FuncId(i as u32)) && !raw_ctor && !prelude && !lazy {
            let f = hir::FuncId(i as u32);
            // As its calls want it: a constructor is in no table.
            if l.given(f, &[]).is_empty() {
                l.func_id(f, Vec::new());
            } else {
                l.given_id(f, Vec::new());
            }
        }
    }
    for &f in &hir.exports {
        let func = l.callback(f);
        let ret = hir.func(f).ret;
        let ret_signed = match ret {
            Ty::Int(t) if t.bits() < 32 => Some(t.signed()),
            Ty::Bool => Some(false),
            _ => None,
        };
        l.program.exports.push(crate::Export { func, ret_signed });
        let def = hir.func(f);
        let ret =
            if ret == Ty::Unit { "void".to_string() } else { foreign::c_name(hir, ret, &mut l.program.c_struct_decls) };
        let params = def
            .params
            .iter()
            .map(|p| (foreign::c_name(hir, p.ty, &mut l.program.c_struct_decls), p.name.clone()))
            .collect();
        l.program.prototypes.push(crate::CPrototype { ret, params });
    }
    let verify = crate::verify::enabled();
    // `DOVY_MIR_RAW=1` leaves the program as lowering made it, before the
    // passes below: the compiler written in Dovy is given that program,
    // and its own passes must give this one's result (`selfhost_mir`).
    let raw = std::env::var_os("DOVY_MIR_RAW").is_some_and(|v| v == "1");
    let mut unoptimized = Vec::new();
    let mut made: HashMap<FuncId, hir::FuncId> = HashMap::new();
    if session.is_some() {
        l.carried_casts();
    }
    while let Some(work) = l.next_work() {
        if l.program.endless.is_some() {
            break;
        }
        let id = FuncId(l.program.functions.len() as u32);
        // The code of a kernel is made from its function, which only its
        // launcher calls, and none calls a variant's (chapter 27.7).
        if let Work::Hir(f, _) = &work
            && let Some(&kernel) = hir.kernels.get(f)
        {
            l.func_id(kernel, Vec::new());
        }
        if let Work::Hir(f, _) | Work::Boxed(f, ..) = &work {
            made.insert(id, *f);
        }
        let mut func = match work {
            Work::Hir(f, targs) => FnLower::lower(&mut l, f, &targs, package, Shim::default()),
            Work::Boxed(f, targs, shim) => FnLower::lower(&mut l, f, &targs, package, shim),
            Work::Drop(ty) => l.drop_glue(ty, id, package),
            Work::RetainElems(ty) => l.retain_elems_glue(ty, id, package),
            Work::Trace(ty) => l.trace_glue(ty, id, package),
            Work::Lambda(f, targs, e) => FnLower::lower_lambda(&mut l, f, &targs, e, package),
            Work::EnvGlue(slots, trace) => l.env_glue(&slots, trace, id, package),
            Work::TaskEntry(ty) => l.task_entry(ty, id, package),
            Work::Close(ty) => l.close_glue(ty, id, package),
            Work::Eq(ty) => l.eq_glue(ty, id, package),
            Work::Hash(ty) => l.hash_glue(ty, id, package),
            Work::TraitCast(ty) => l.cast_glue(ty, id, package),
            Work::FfiThunk(f) => l.ffi_thunk(f, package),
            Work::Callback(f) => l.callback_wrapper(f, package),
            Work::FfiPtrThunk(id) => l.ffi_ptr_thunk(id, package),
            Work::FfiVarThunk(id) => l.ffi_var_thunk(id, package),
            Work::CallbackEntry(f) => l.callback_entry(f, package),
        };
        if verify {
            unoptimized.push(func.clone());
        }
        if !raw {
            tidy(&l.program, &mut func);
        }
        l.program.functions.push(func);
    }
    // Nothing of a program whose instances have no end is kept: what was
    // lowered calls functions that never were.
    if l.program.endless.is_some() {
        l.program.functions.clear();
        l.program.exports.clear();
        return Some(l.program);
    }
    // The types trait values hold are known: what each cast to a trait finds.
    for i in 0..l.casts.len() {
        let (to, id) = (l.casts[i].to, l.casts[i].func);
        let mut func = l.cast_glue(to, id, package);
        if verify {
            unoptimized[id.0 as usize] = func.clone();
        }
        if !raw {
            tidy(&l.program, &mut func);
        }
        l.program.functions[id.0 as usize] = func;
    }
    // Classes named only in debug information get their layouts now.
    while let Some(ty) = l.pending_classes.pop() {
        l.layout(ty);
    }
    l.program.entry = hir.entry.map(|f| l.funcs[&(f, Vec::new())]);
    if let Some(found) =
        l.alone.as_ref().filter(|a| !a.fields.is_empty() || !a.params.is_empty() || !a.level.is_empty())
    {
        let free = made.iter().filter(|(_, f)| matches!(hir.func(**f).kind, FuncKind::Free)).map(|(id, _)| *id);
        let exports = l.program.exports.iter().map(|e| e.func);
        let run = crate::reach::reach_from(&l.program, l.program.entry.into_iter().chain(exports).chain(free));
        if made.iter().any(|(id, f)| run.parent.contains_key(id) && found.missed(hir, *f)) {
            return None;
        }
    }
    if !raw {
        crate::moved::fields_taken(&mut l.program);
        crate::lent::uncounted(&mut l.program);
    }
    l.find_let_go();
    l.program.locks = l.hir.locks.clone();
    for f in &l.program.functions {
        let marks = &f.marks;
        let (Some(a), Some(of)) = (marks.locked, marks.of.and(marks.object)) else { continue };
        if a >= crate::lockorder::LAZY {
            l.program.locks.names.insert(a, f.name.clone());
        } else if a != of
            && let Some(name) = l.hir.locks.names.get(&of)
        {
            l.program.locks.names.insert(a, name.clone());
        }
    }
    if crate::recorded_build() {
        l.mark_seen();
        l.program.hidden = dovy_hir::hidden_options(l.hir);
    }
    if session.is_some() {
        l.register_classes();
        l.register_casts();
    }
    if !raw {
        crate::opt::components(&mut l.program);
        crate::opt::lambda_inline(&mut l.program);
        // The reference interpreter keeps every poll a processor would.
        if crate::opt::chunks_polls() || dovy_hir::facts::os() == "none" {
            crate::opt::entry_polls(&mut l.program);
        }
        if crate::opt::chunks_polls() {
            for f in &mut l.program.functions {
                crate::opt::inlined_polls(f);
                // Two loops for one, which a small flash has no room for.
                if dovy_hir::facts::os() != "none" {
                    crate::opt::chunk_polls(f);
                }
            }
        }
        crate::opt::own_frames(&mut l.program);
    }
    if verify {
        // Each pass is checked on its own output: lowering, then the
        // cancelling of retain/release pairs.
        let mut report = crate::verify::Report::default();
        for f in &unoptimized {
            crate::verify::verify_function(&l.program, f, "lowering", &mut report);
        }
        if report.is_ok() {
            report = crate::verify::verify(&l.program, "opt::moves");
        }
        for (name, states) in &report.incomplete {
            eprintln!(
                "warning: the MIR verifier stopped after {states} states in `{name}`: its ownership is not proven"
            );
        }
        if !report.is_ok() {
            if std::env::var_os("DOVY_DUMP_MIR").is_some() {
                eprintln!("{}", l.program);
            }
            let shown: Vec<String> = report.errors.iter().take(8).map(|e| e.to_string()).collect();
            panic!(
                "internal compiler error: the MIR broke an invariant ({} error(s)):\n{}",
                report.errors.len(),
                shown.join("\n")
            );
        }
    }
    Some(l.program)
}

/// The passes each function goes through as it is made.
fn tidy(program: &Program, func: &mut Function) {
    let owners = crate::moved::owners(func);
    crate::opt::moves(func);
    crate::moved::last_uses(program, func, owners);
    crate::moved::empty(program, func);
    crate::taken::taken(func);
}

/// Where the fields of a `value`, `class` or `enum` type are.
#[derive(Debug, Clone)]
struct AdtLayout {
    layout: LayoutId,
    /// Per field: the byte offset, if the field takes space.
    offsets: Vec<Option<u32>>,
    /// Per variant and field, for an enum.
    variants: Vec<Vec<Option<u32>>>,
    /// For a `Closeable` class: the byte, after the fields, saying that
    /// `close()` has run (chapter 10.12).
    closed: Option<u32>,
}

/// How a trait object's table entry differs from the method it calls.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
struct Shim {
    /// A method of a scalar type (a number, `Bool`, `Char`): its receiver
    /// by the address of the box.
    recv: bool,
    /// A member the trait declares returning this trait type, implemented
    /// returning a concrete type: the result boxed into it.
    ret: Option<Ty>,
    /// Not a table entry: a method whose every `return` gives `self`,
    /// as called where the result is dropped. It counts nothing for the
    /// reference it would return, and returns null (chapter 10.4).
    quiet: bool,
    /// Not a table entry: a function that keeps what it is given, called
    /// by its name ([`Lower::given`]). It owns the reference of each such
    /// argument, so the caller's last use moves the object into it.
    given: bool,
    /// Not a table entry: a function that lends its result, as called
    /// where the object is only looked at ([`Lower::lends`]). It counts no
    /// reference for it.
    lent: bool,
}

/// See [`FnLower::kept_subject`].
enum Kept {
    No,
    /// What it refers to stays alive; the place it is read from may change.
    Alive,
    /// The place it is read from does not change either.
    Still,
}

/// A function to make, in the order of the ids given out.
enum Work {
    Hir(hir::FuncId, Vec<Ty>),
    /// A method as a trait object's table calls it (see [`Shim`]).
    Boxed(hir::FuncId, Vec<Ty>, Shim),
    /// What releases the contents of a heap block holding this type.
    Drop(Ty),
    /// What retains the elements of a copied block of this list type.
    RetainElems(Ty),
    /// What visits the blocks a heap block holding this type references.
    Trace(Ty),
    /// The function a lambda of a function instance lowers to.
    Lambda(hir::FuncId, Vec<Ty>, ExprId),
    /// What releases (or, when true, visits) the contents of a closure's
    /// environment or of a captured `var`'s cell.
    EnvGlue(Vec<closure::Slot>, bool),
    /// What a fiber running a `Task<T>` starts in.
    TaskEntry(Ty),
    /// What the runtime calls to close a dying `Closeable` instance.
    Close(Ty),
    /// The comparison of two values of a recursive value or enum type, by
    /// their addresses: 1 when equal.
    Eq(Ty),
    /// The hash of a value of a recursive value or enum type, by its
    /// address.
    Hash(Ty),
    /// What finds a type's method table for this trait type. Its
    /// body is written last, when every type held is known.
    TraitCast(Ty),
    /// The thunk of a C function, run on the carrier's stack.
    FfiThunk(hir::FuncId),
    /// A function of the C convention that calls a Dovy function: what C
    /// calls back, or calls by the symbol of an `@Export`.
    Callback(hir::FuncId),
    /// The thunk of calls through C function pointers of one signature.
    FfiPtrThunk(crate::ForeignId),
    /// The thunk of a call of a C variadic function with these arguments.
    FfiVarThunk(crate::ForeignId),
    /// What a temporary fiber runs when C calls a Dovy function on a thread
    /// Dovy did not start: the arguments and result in slots.
    CallbackEntry(hir::FuncId),
}

struct Lower<'a> {
    hir: &'a Hir,
    /// The functions held to `@NoAlloc` and to `@NoFail`, each with the
    /// one it is written on (chapter 34).
    no_alloc: BTreeMap<hir::FuncId, hir::FuncId>,
    no_fail: BTreeMap<hir::FuncId, hir::FuncId>,
    no_suspend: BTreeMap<hir::FuncId, hir::FuncId>,
    /// The kinds of values released, by the numbers the functions' marks
    /// have for them ([`crate::Program::let_go`]).
    let_go: Vec<marks::LetGo>,
    let_go_ids: HashMap<marks::LetGo, u32>,
    /// The number of each generic class with a lock and its type arguments.
    lock_classes: HashMap<Ty, u32>,
    /// Functions lowered from another body than their own
    /// (`idiom::recognise`).
    recognised: &'a HashMap<hir::FuncId, hir::Body>,
    /// For a library of a live session: see [`lower_for`].
    session: Option<&'a Session>,
    /// The program's types, and the instances of generic types made here.
    tys: hir::TyTable,
    program: Program,
    /// Per type: the layout of a value or enum, or of a class instance's
    /// fields.
    adts: HashMap<Ty, AdtLayout>,
    /// Per nullable type stored with a flag: its layout and the offset of
    /// the value inside.
    nullables: HashMap<Ty, (LayoutId, u32)>,
    /// The function made for each function and list of type arguments.
    funcs: HashMap<(hir::FuncId, Vec<Ty>), FuncId>,
    /// The [`Work::Boxed`] versions of methods.
    boxed_funcs: HashMap<(hir::FuncId, Vec<Ty>, Shim), FuncId>,
    /// What [`Lower::returns_self`] found, by method.
    self_returning: HashMap<hir::FuncId, bool>,
    /// What [`Lower::lends`] found, by function instance.
    lending: HashMap<(hir::FuncId, Vec<Ty>), Option<lending::Kept<hir::LocalId>>>,
    /// What [`Lower::lent_slot`] found, by trait member and the trait's
    /// arguments.
    lent_slots: HashMap<(hir::FuncId, Vec<Ty>), Option<lending::Kept<usize>>>,
    /// The `let` variables followed so far by [`Lower::lends`].
    lets_followed: u32,
    /// `List.getUnchecked` and `List.__setUnchecked`, once a proved index
    /// has asked for them.
    unchecked: Option<[hir::FuncId; 3]>,
    /// `Map.__updateAlone`, once asked for (`borrow.rs`).
    update_alone: Option<Option<usize>>,
    /// The fields whose list nothing else refers to (`alone.rs`), once a
    /// write to a list in a field has asked.
    alone: Option<alone::Found>,
    /// The operations of `List` that a list in such a field has a form of its
    /// own for, with that form, once asked for.
    alone_forms: Option<HashMap<hir::FuncId, hir::FuncId>>,
    /// The same search for the variables of functions.
    own_lists: Option<alone::Alone<'a>>,
    /// A function was made that the search did not read: nothing it found
    /// may be used.
    shared_lists: bool,
    /// Functions given an id and not made yet, in the order of their ids.
    queue: VecDeque<Work>,
    next_func: u32,
    /// Whether each type holds counted references.
    managed_tys: HashMap<Ty, bool>,
    /// Per function instance: whether it is closed (see [`Lower::closed`]).
    closed_fns: HashMap<(hir::FuncId, Vec<Ty>), bool>,
    /// Per function instance: what its own body assigns and calls.
    changes: HashMap<(hir::FuncId, Vec<Ty>), std::rc::Rc<borrow::Changes>>,
    /// The `var` fields a call of each function may assign ([`Lower::written_in_call`]).
    written_calls: HashMap<(hir::FuncId, Vec<Ty>), borrow::Written>,
    /// What letting go of a value of each type may run ([`Lower::ends_of`]).
    ends: HashMap<Ty, std::rc::Rc<borrow::Ends>>,
    /// A function is `@NoCount`: what is counted is named (`Function::kept`).
    names_kept: bool,
    /// The drop function of each type stored in a heap block.
    drops: HashMap<Ty, Option<FuncId>>,
    /// Whether the function being made is a drop function: what it lets go
    /// of last, it destroys in place where it can ([`Lower::rc_ptr`]).
    dropping: bool,
    /// Per `Closeable` class: what the runtime calls to close an instance.
    closers: HashMap<Ty, FuncId>,
    /// Per recursive value or enum type: the function comparing two of
    /// them, and the one hashing one (see `eq`).
    eq_fns: HashMap<Ty, FuncId>,
    hash_fns: HashMap<Ty, FuncId>,
    /// Per value or enum type: whether its fields reach it again.
    recursive_tys: HashMap<Ty, bool>,
    /// Each C function called: its description, thunk and slots.
    ffi: HashMap<hir::FuncId, (crate::ForeignId, FuncId, crate::LayoutId)>,
    callbacks: HashMap<hir::FuncId, FuncId>,
    callback_entries: HashMap<hir::FuncId, (FuncId, crate::LayoutId)>,
    ffi_ptrs: HashMap<Ty, (crate::ForeignId, FuncId, crate::LayoutId)>,
    /// The thunks of calls of C variadic functions, by the function and
    /// the C types of its variable arguments.
    ffi_vars: HashMap<(hir::FuncId, Vec<(MTy, bool)>), (crate::ForeignId, FuncId, crate::LayoutId)>,
    /// The function retaining the elements of each list type.
    retains: HashMap<Ty, Option<FuncId>>,
    traces: HashMap<Ty, Option<FuncId>>,
    /// Whether a value of the type may hold a task (`Lower::holds_task`).
    tasks_held: HashMap<Ty, bool>,
    /// Whether a value of the type keeps a function (`Lower::keeps_fn`).
    fns_kept: HashMap<Ty, bool>,
    /// The type information of each type stored in a heap block.
    infos: HashMap<Ty, Option<crate::TypeInfoId>>,
    /// Whether each class can be part of a cycle.
    cyclic: HashMap<Ty, bool>,
    /// The functions given each symbol so far: methods of one name in
    /// several `extend` blocks of a package, such as `add` for two
    /// operator traits on `Int`, get a numbered suffix.
    symbols: HashMap<String, Vec<(hir::FuncId, Vec<Ty>)>>,
    locate: &'a dyn Fn(hir::Span) -> Loc,
    /// The layout of a trait type: the data's address, then the method
    /// table's.
    dyn_layout: Option<LayoutId>,
    /// The layout of a function value: the code's address, then the
    /// environment's.
    fn_layout: Option<LayoutId>,
    /// The function made for each lambda of each function instance.
    lambdas: HashMap<(hir::FuncId, Vec<Ty>, ExprId), FuncId>,
    /// The type information and glue of each environment shape.
    envs: HashMap<Vec<closure::Slot>, Option<crate::TypeInfoId>>,
    /// The function each task type's fiber starts in.
    task_entries: HashMap<Ty, FuncId>,
    /// Layout ids given to classes before their layouts are made, so that
    /// a class can describe a field of its own type.
    class_ids: HashMap<Ty, LayoutId>,
    pending_classes: Vec<Ty>,
    /// The layout of `bits_intrinsic`, once made.
    bits_layout: Option<LayoutId>,
    digits_layout: Option<LayoutId>,
    /// The layouts of environments in a caller's frame, by their size.
    frame_layouts: HashMap<u32, LayoutId>,
    /// Whether a function only calls what it is given as a parameter, once
    /// asked (`called.rs`).
    only_called: HashMap<(hir::FuncId, usize), bool>,
    /// The method table of each type for each trait type.
    vtables: HashMap<(Ty, Ty), VTableId>,
    /// A number for each type stored in a trait type.
    type_ids: HashMap<Ty, u64>,
    /// The types trait values hold, in the order they were met.
    tabled: Vec<Ty>,
    held: HashSet<Ty>,
    /// The casts to trait types (`typetest.rs`), and the place of each
    /// trait type among them.
    casts: Vec<typetest::TraitCast>,
    cast_ids: HashMap<Ty, usize>,
}

impl<'a> Lower<'a> {
    /// The function for `f` with these type arguments, lowered later if new.
    fn func_id(&mut self, f: hir::FuncId, targs: Vec<Ty>) -> FuncId {
        let (f, targs) = self.expanded(f, targs);
        if let Some(id) = self.funcs.get(&(f, targs.clone())) {
            return *id;
        }
        // An instance for a type nested this deep is the sign of a
        // function that calls itself with a larger type each time: its
        // instances have no end (chapter 2.13). Lowering stops there.
        if self.program.endless.is_none()
            && let Some(deep) = targs.iter().find(|t| self.tys.depth(**t) > crate::MAX_TYPE_DEPTH)
        {
            let shown = self.hir.show_with(&self.tys, *deep);
            // The start of the type says what repeats.
            let cut = shown.match_indices('<').nth(3).map_or(shown.len(), |(i, _)| i + 1);
            let def = self.hir.func(f);
            self.program.endless = Some(crate::Endless {
                name: def.name.clone(),
                loc: (self.locate)(def.span),
                ty: if cut < shown.len() { format!("{}...", &shown[..cut]) } else { shown },
            });
        }
        let id = self.new_func(Work::Hir(f, targs.clone()));
        self.funcs.insert((f, targs), id);
        id
    }

    /// What runs for the instance of `f` with `targs`: for a reflective
    /// member found by the type of a value, its expansion (chapter 13.5).
    fn expanded(&self, f: hir::FuncId, targs: Vec<Ty>) -> (hir::FuncId, Vec<Ty>) {
        if self.hir.late.is_empty() {
            return (f, targs);
        }
        let key = (f, targs);
        match self.hir.late.get(&key) {
            Some(x) => (*x, Vec::new()),
            None => key,
        }
    }

    /// The version of the method `f` that returns null in place of
    /// `self` (see [`Shim::quiet`]).
    fn quiet_id(&mut self, f: hir::FuncId, targs: Vec<Ty>) -> FuncId {
        let (f, targs) = self.expanded(f, targs);
        self.shim_id(f, targs, Shim { quiet: true, ..Shim::default() })
    }

    fn shim_id(&mut self, f: hir::FuncId, targs: Vec<Ty>, shim: Shim) -> FuncId {
        let key = (f, targs, shim);
        if let Some(id) = self.boxed_funcs.get(&key) {
            return *id;
        }
        let id = self.new_func(Work::Boxed(key.0, key.1.clone(), shim));
        self.boxed_funcs.insert(key, id);
        id
    }

    /// The version of `f` that owns what it is given (see [`Shim::given`]).
    fn given_id(&mut self, f: hir::FuncId, targs: Vec<Ty>) -> FuncId {
        self.shim_id(f, targs, Shim { given: true, ..Shim::default() })
    }

    /// Which parameters of `f` take the reference of their argument
    /// (chapter 10.15): in a constructor, and where a list stores an
    /// element, or a `Map` or a `Set` an entry, those that hold references, whatever their value
    /// is. Empty when none does.
    fn given(&mut self, f: hir::FuncId, targs: &[Ty]) -> Vec<bool> {
        let hir = self.hir;
        let def = hir.func(f);
        let method = def.span.file == hir.prelude_file && matches!(def.kind, FuncKind::Method { .. });
        let list = method && matches!(def.name.as_str(), "List.set" | "List.__setSecond");
        // What `update` puts back in its entry, the key only being read.
        let lowers = method && def.name == "Map.__lower";
        let keeps = matches!(def.kind, FuncKind::Ctor { .. })
            || list
            || lowers
            || (method
                && matches!(
                    def.name.as_str(),
                    "Map.set"
                        | "Map.put"
                        | "Map.putOrdered"
                        | "Map.insert"
                        | "Map.insertGrown"
                        | "Map.append"
                        | "Set.add"
                ));
        let written = |b: &hir::Body| b.root.is_some_and(|r| !is_intrinsic(b, r));
        let Some(body) = def.body.as_ref().filter(|b| keeps && (list || written(b))) else {
            return Vec::new();
        };
        if hir.late.contains_key(&(f, targs.to_vec())) {
            return Vec::new();
        }
        let subst: Vec<(hir::ParamId, Ty)> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
        let mut out = Vec::with_capacity(body.params.len());
        for (i, p) in body.params.iter().enumerate() {
            let l = body.local(*p);
            let ty = self.tys.subst(l.ty, &subst);
            let read = lowers && i + 1 < body.params.len();
            let owns = !read && !l.is_self && !l.inout && !l.boxed && self.managed(ty) && {
                let refs = self.refs_of(ty);
                !refs.is_empty() && refs.iter().all(|r| r.kind != crate::RcKind::Weak)
            };
            out.push(owns);
        }
        if out.contains(&true) { out } else { Vec::new() }
    }

    /// Whether `f` is a method of a class whose body is statements and
    /// whose every `return` gives `self`, with no lambda that could hold
    /// a `return` of its own.
    fn returns_self(&mut self, f: hir::FuncId) -> bool {
        if let Some(known) = self.self_returning.get(&f) {
            return *known;
        }
        let def = self.hir.func(f);
        let known = matches!(def.kind, FuncKind::Method { .. })
            && def.body.as_ref().is_some_and(|body| {
                let own = body.params.first().copied().filter(|p| body.local(*p).is_self);
                let statements = body.root.is_some_and(|r| match &body.expr(r).kind {
                    ExprKind::Block { tail: None, .. } => true,
                    ExprKind::Block { tail: Some(t), .. } => matches!(body.expr(*t).kind, ExprKind::Return(_)),
                    _ => false,
                });
                let mut returns = 0;
                let all = body.exprs.iter().all(|e| match &e.kind {
                    ExprKind::Return(Some(v)) => {
                        returns += 1;
                        matches!(body.expr(*v).kind, ExprKind::Local(l) if Some(l) == own)
                    }
                    ExprKind::Return(None) | ExprKind::Lambda { .. } => false,
                    _ => true,
                });
                own.is_some() && statements && all && returns > 0
            });
        self.self_returning.insert(f, known);
        known
    }

    /// What to lower next: once nothing is left, the members that the casts
    /// to trait types give a way to.
    fn next_work(&mut self) -> Option<Work> {
        if self.queue.is_empty() {
            self.find_cast_tables();
        }
        self.queue.pop_front()
    }

    fn new_func(&mut self, work: Work) -> FuncId {
        let id = FuncId(self.next_func);
        self.next_func += 1;
        self.queue.push_back(work);
        id
    }

    /// The method table of a class in a hierarchy: per entry, the function
    /// that runs for an instance of exactly `ty` (chapter 5.6).
    pub(super) fn method_table(&mut self, ty: Ty) -> Vec<crate::TableEntry> {
        let Some((adt, args)) = self.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else { return Vec::new() };
        let Some(entries) = self.hir.method_tables.get(&adt).cloned() else { return Vec::new() };
        let mut out = Vec::new();
        for e in entries {
            match e {
                hir::TableEntry::Func(g) => {
                    let (f, t) = self.instance_for(g, ty);
                    out.push(crate::TableEntry::Func(self.func_id(f, t)));
                }
                hir::TableEntry::Trait(t) => {
                    let s: Vec<(hir::ParamId, Ty)> =
                        self.hir.adt(adt).generics.iter().copied().zip(args.iter().copied()).collect();
                    let imp = self.hir.adt(adt).impls.iter().find(|i| i.trait_ref.trait_ == t).expect("implemented");
                    let targs: Vec<Ty> =
                        imp.trait_ref.args.clone().into_iter().map(|a| self.tys.subst(a, &s)).collect();
                    let dyn_ty = self.tys.dyn_(hir::TraitRef { trait_: t, args: targs });
                    out.push(crate::TableEntry::VTable(self.vtable(ty, dyn_ty)));
                }
            }
        }
        out
    }

    /// The function and type arguments that run the member `g` of the
    /// class type `ty`: declared by `ty`'s class or an ancestor, or the
    /// default of a trait it implements.
    pub(super) fn instance_for(&mut self, g: hir::FuncId, ty: Ty) -> (hir::FuncId, Vec<Ty>) {
        match self.hir.func(g).kind {
            FuncKind::Method { adt: owner, .. } => {
                let up = hir::ancestor(&self.hir.adts, &mut self.tys, ty, owner).unwrap_or(ty);
                let args = self.tys.adt_of(up).map(|(_, a)| a.to_vec()).unwrap_or_default();
                (g, args)
            }
            FuncKind::Trait { trait_, .. } => {
                let (adt, args) = self.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())).expect("a class");
                let imp = self.hir.adt(adt).impls.iter().find(|i| i.trait_ref.trait_ == trait_);
                let s: Vec<(hir::ParamId, Ty)> =
                    self.hir.adt(adt).generics.iter().copied().zip(args.iter().copied()).collect();
                let mut targs: Vec<Ty> = match imp {
                    Some(i) => i.trait_ref.args.clone().into_iter().map(|a| self.tys.subst(a, &s)).collect(),
                    None => Vec::new(),
                };
                targs.push(ty);
                self.resolve(g, targs)
            }
            _ => (g, Vec::new()),
        }
    }

    /// Whether the instance of `f` with `targs` is closed: it runs only
    /// its own code and that of closed functions it calls, never a
    /// function value, a member reached through `any Trait` or a method
    /// table, or foreign code. A closed callee cannot reach a variable of
    /// its callers that a lambda captured, so it cannot replace what an
    /// argument borrowed from the heap points to.
    pub(super) fn closed(&mut self, f: hir::FuncId, targs: &[Ty]) -> bool {
        self.closed_in(f, targs.to_vec(), 0)
    }

    /// Whether `member`, with the type arguments `targs`, is a member of a
    /// trait called on an `any` of that trait.
    pub(super) fn through_table(&self, member: hir::FuncId, targs: &[Ty]) -> bool {
        matches!(self.hir.func(member).kind, FuncKind::Trait { trait_, .. }
            if matches!(targs.get(self.hir.trait_def(trait_).generics.len()), Some(Ty::Dyn(_))))
    }

    /// Whether letting go of an object of the class `adt` runs its
    /// `close()`.
    fn closes(&self, adt: hir::AdtId) -> bool {
        self.hir.closeable.is_some_and(|c| self.hir.adt(adt).impls.iter().any(|i| i.trait_ref.trait_ == c))
    }

    /// The functions that make the text of a `ty`, added to `calls`; false
    /// when they are not known here.
    pub(super) fn shows(&mut self, ty: Ty, calls: &mut Vec<(hir::FuncId, Vec<Ty>)>) -> bool {
        if let Some(inner) = self.tys.inner(ty) {
            return self.shows(inner, calls);
        }
        if let Some(tr) = self.tys.dyn_of(ty) {
            return self.hir.text_slot(tr).is_none();
        }
        let Some((adt, args)) = self.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else { return true };
        let Some(&f) = self.hir.show_methods.get(&adt) else { return true };
        calls.push((f, args));
        !self.hir.dispatch.contains_key(&(adt, f))
    }

    /// Whether making the text of a `ty` runs only closed functions.
    fn shows_quietly(&mut self, ty: Ty, depth: u32) -> bool {
        let mut calls = Vec::new();
        self.shows(ty, &mut calls) && calls.into_iter().all(|(f, args)| self.closed_in(f, args, depth))
    }

    /// Whether letting go of a `ty` runs only closed functions.
    fn ends_quietly(&mut self, ty: Ty, depth: u32) -> bool {
        let ends = self.ends_of(ty);
        !ends.unknown && ends.calls.iter().all(|(f, args)| self.closed_in(*f, args.clone(), depth))
    }

    fn closed_in(&mut self, f: hir::FuncId, targs: Vec<Ty>, depth: u32) -> bool {
        let (member, targs) = self.resolve(f, targs);
        let (f, targs) = self.expanded(member, targs);
        let key = (f, targs.clone());
        if let Some(c) = self.closed_fns.get(&key) {
            return *c;
        }
        // Until known, and for calls nested too deep: not closed.
        self.closed_fns.insert(key.clone(), false);
        if depth > 8 {
            self.closed_fns.remove(&key);
            return false;
        }
        let hir: &'a hir::Hir = self.hir;
        let def = hir.func(f);
        // Reached through `any Trait`: whatever implements it.
        if self.through_table(member, &targs) {
            return false;
        }
        let Some(body) = def.body.as_ref() else {
            // A trait member on a primitive `Self` with no body of its own
            // is a built-in operator.
            let primitive = matches!(def.kind, FuncKind::Trait { trait_, .. }
                if targs.get(hir.trait_def(trait_).generics.len()).is_some_and(|t| self.tys.adt_of(*t).is_none() && !matches!(t, Ty::Dyn(_) | Ty::Fn(_) | Ty::Param(_))));
            self.closed_fns.insert(key, primitive);
            return primitive;
        };
        if hir.dispatch.keys().any(|(_, g)| *g == member) {
            return false;
        }
        let takes_fn = def.params.iter().any(|p| matches!(p.ty, Ty::Fn(_) | Ty::Dyn(_)));
        let closed = if body.root.is_some_and(|r| is_intrinsic(body, r)) {
            // The `show()` of a collection runs that of its elements.
            !takes_fn
                && (!def.name.ends_with(".show") || targs.iter().all(|t| self.shows_quietly(*t, depth + 1)))
                && (!self.drops_elements(f) || targs.iter().all(|t| self.ends_quietly(*t, depth + 1)))
        } else {
            let subst: Vec<(hir::ParamId, Ty)> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
            let local = |e: ExprId| matches!(body.expr(e).kind, ExprKind::Local(_));
            // It changes only its own variables: no field of anything it
            // was given or can reach, so not the storage an argument
            // borrowed from.
            let mut ok = body.exprs.iter().all(|e| match &e.kind {
                ExprKind::Block { stmts, .. } => stmts.iter().all(|st| match st {
                    hir::Stmt::Assign { target, .. } | hir::Stmt::CompoundAssign { target, .. } => local(*target),
                    // It runs a `close()`.
                    hir::Stmt::Use { .. } => false,
                    _ => true,
                }),
                ExprKind::New { adt, .. } => !self.closes(*adt),
                ExprKind::Call { func, receiver: Some(r), .. } => {
                    let mutates = match hir.func(*func).kind {
                        FuncKind::Method { mutates, .. } => mutates,
                        FuncKind::Trait { trait_, index } => {
                            hir.trait_def(trait_).members.get(index).is_some_and(|m| m.mutates)
                        }
                        _ => false,
                    };
                    !mutates || local(*r)
                }
                _ => true,
            });
            for e in &body.exprs {
                if !ok {
                    break;
                }
                match &e.kind {
                    ExprKind::CallValue { .. } | ExprKind::CallC { .. } => ok = false,
                    // What the variable had may end.
                    ExprKind::Block { stmts, .. } => {
                        for st in stmts {
                            if let hir::Stmt::Assign { target, .. } | hir::Stmt::CompoundAssign { target, .. } = st {
                                let ty = self.tys.subst(body.expr(*target).ty, &subst);
                                ok = ok && self.ends_quietly(ty, depth + 1);
                            }
                        }
                    }
                    ExprKind::Call { func, targs: ct, defaults, .. } => {
                        let ct: Vec<Ty> = ct.iter().map(|t| self.tys.subst(*t, &subst)).collect();
                        let params = &hir.func(*func).params;
                        ok = self.closed_in(*func, ct, depth + 1)
                            && defaults
                                .iter()
                                .filter_map(|i| params.get(*i)?.default)
                                .all(|f| self.closed_in(f, Vec::new(), depth + 1));
                    }
                    ExprKind::Interp(_) | ExprKind::Builtin(hir::Builtin::Print, _) => {
                        for x in shown_by(&e.kind) {
                            let ty = self.tys.subst(body.expr(x).ty, &subst);
                            ok = ok && self.shows_quietly(ty, depth + 1);
                        }
                    }
                    _ => {}
                }
                if !ok {
                    break;
                }
            }
            ok
        };
        self.closed_fns.insert(key, closed);
        closed
    }

    /// A call to a trait member, sent to the function that implements it
    /// for the concrete `Self` (static dispatch).
    fn resolve(&mut self, f: hir::FuncId, targs: Vec<Ty>) -> (hir::FuncId, Vec<Ty>) {
        let FuncKind::Trait { trait_, index } = self.hir.func(f).kind else { return (f, targs) };
        // The expansion of a trait's default is for one type already.
        if targs.is_empty() {
            return (f, targs);
        }
        let g = self.hir.trait_def(trait_).generics.len();
        // A trait implemented for a built-in type in an `extend` block: the
        // block's function, or the trait's default for this `Self`.
        if let Some(imp) = self.hir.builtin_impl(targs[g], trait_) {
            let target = imp.funcs[index];
            if target == f {
                return (f, targs);
            }
            return (target, targs[g + 1..].to_vec());
        }
        // A generated `Hash` (on a primitive, or a type that does not write
        // its own) is the trait's default, made for this `Self`.
        let Some((adt, args)) = self.tys.adt_of(targs[g]) else { return (f, targs) };
        // `show()`: generated or written, without naming the trait; and
        // a derived `compare`.
        if Some(trait_) == self.hir.show_trait
            && let Some(m) = self.hir.show_methods.get(&adt)
        {
            return (*m, args.to_vec());
        }
        if Some(trait_) == self.hir.ord_trait
            && let Some(m) = self.hir.ord_methods.get(&adt)
        {
            return (*m, args.to_vec());
        }
        let Some(imp) = self.hir.adt(adt).impls.iter().find(|i| i.trait_ref.trait_ == trait_) else {
            return (f, targs);
        };
        let target = imp.funcs[index];
        if target == f {
            // The trait's default, made for this `Self`.
            return (f, targs);
        }
        let mut t: Vec<Ty> = args.to_vec();
        // A method inherited from a superclass takes the superclass's
        // type arguments.
        if let FuncKind::Method { adt: owner, .. } = self.hir.func(target).kind
            && owner != adt
            && let Some(up) = hir::ancestor(&self.hir.adts, &mut self.tys, targs[g], owner)
            && let Some((_, a)) = self.tys.adt_of(up)
        {
            t = a.to_vec();
        }
        t.extend_from_slice(&targs[g + 1..]);
        (target, t)
    }

    /// The counted references a value of type `ty` holds, from its start:
    /// what `rc` retains or releases for it.
    pub(super) fn refs_of(&mut self, ty: Ty) -> Vec<crate::RefSlot> {
        use crate::{RcKind, RefSlot};
        if !self.managed(ty) {
            return Vec::new();
        }
        let one = |offset, kind| vec![RefSlot { offset, kind, guards: Vec::new() }];
        match ty {
            Ty::Str => one(0, RcKind::Str),
            Ty::Dyn(_) => one(0, RcKind::Dyn),
            Ty::Fn(_) => one(self.program.ptr_bytes, RcKind::Strong),
            Ty::Nullable(_) if self.niche(ty) => one(0, RcKind::Strong),
            Ty::Nullable(_) => {
                let (l, _) = self.nullable_layout(ty);
                self.program.layouts[l.0 as usize].refs.clone()
            }
            _ if self.is_class(ty) || self.list_elem(ty).is_some() => one(0, RcKind::Strong),
            _ => match self.mty(ty) {
                Some(MTy::Agg(l)) => self.program.layouts[l.0 as usize].refs.clone(),
                Some(_) => one(0, RcKind::Strong),
                None => Vec::new(),
            },
        }
    }

    fn show(&self, ty: Ty) -> String {
        self.hir.show_with(&self.tys, ty)
    }

    fn dyn_layout(&mut self) -> LayoutId {
        if let Some(l) = self.dyn_layout {
            return l;
        }
        let l = self.pair_layout("dyn", "data", "vtable");
        self.program.layouts[l.0 as usize].refs =
            vec![crate::RefSlot { offset: 0, kind: crate::RcKind::Dyn, guards: Vec::new() }];
        self.dyn_layout = Some(l);
        l
    }

    fn fn_layout(&mut self) -> LayoutId {
        if let Some(l) = self.fn_layout {
            return l;
        }
        let l = self.pair_layout("fn", "code", "env");
        let p = self.program.ptr_bytes;
        self.program.layouts[l.0 as usize].refs =
            vec![crate::RefSlot { offset: p, kind: crate::RcKind::Strong, guards: Vec::new() }];
        self.fn_layout = Some(l);
        l
    }

    /// Eight bytes, read and written as any scalar (`bits_intrinsic`).
    fn bits_layout(&mut self) -> LayoutId {
        if let Some(l) = self.bits_layout {
            return l;
        }
        let l = LayoutId(self.program.layouts.len() as u32);
        self.program.layouts.push(Layout {
            size: 8,
            align: 8,
            name: "bits".into(),
            class: false,
            variants: Vec::new(),
            refs: Vec::new(),
            fields: vec![LayoutField { name: "bits".into(), offset: 0, ty: DbgTy::Int { bits: 64, signed: false } }],
        });
        self.bits_layout = Some(l);
        l
    }

    /// Room for a number's text behind a block header: 40 bytes
    /// (`RuntimeFn::FmtI64In`).
    fn digits_layout(&mut self) -> LayoutId {
        if let Some(l) = self.digits_layout {
            return l;
        }
        let l = LayoutId(self.program.layouts.len() as u32);
        let word =
            |i: u32| LayoutField { name: format!("w{i}"), offset: i * 8, ty: DbgTy::Int { bits: 64, signed: false } };
        self.program.layouts.push(Layout {
            size: 40,
            align: 8,
            name: "digits".into(),
            class: false,
            variants: Vec::new(),
            refs: Vec::new(),
            fields: (0..5).map(word).collect(),
        });
        self.digits_layout = Some(l);
        l
    }

    /// Two pointer-sized words.
    fn pair_layout(&mut self, name: &str, a: &str, b: &str) -> LayoutId {
        let p = self.program.ptr_bytes;
        let word = DbgTy::Int { bits: 8 * p as u8, signed: false };
        let l = LayoutId(self.program.layouts.len() as u32);
        self.program.layouts.push(Layout {
            size: 2 * p,
            align: p,
            name: name.into(),
            class: false,
            variants: Vec::new(),
            refs: Vec::new(),
            fields: vec![
                LayoutField { name: a.into(), offset: 0, ty: word },
                LayoutField { name: b.into(), offset: p, ty: word },
            ],
        });
        l
    }

    /// The number that names `ty` in tests of what a trait value holds:
    /// its place among the types numbered, or in a live session a hash
    /// of the type, which the other libraries give it too.
    fn type_id(&mut self, ty: Ty) -> u64 {
        if self.session.is_some() {
            return hir::live::hash(hir::live::type_key(self.hir, &self.tys, ty).as_bytes()) >> 1 | 1;
        }
        if crate::patched_build() {
            // The same in the patches built after it (30.8).
            return hir::live::hash(hir::live::type_name(self.hir, &self.tys, ty).as_bytes()) >> 1 | 1;
        }
        let next = self.type_ids.len() as u64 + 1;
        *self.type_ids.entry(ty).or_insert(next)
    }

    /// Tell the runtime, as a library of a live session starts, which
    /// class each type information that type tests read stands for.
    fn register_classes(&mut self) {
        let Some(entry) = self.program.entry else { return };
        let mut classes: Vec<(crate::TypeInfoId, Ty)> =
            self.infos.iter().filter_map(|(ty, i)| Some(((*i)?, *ty))).filter(|(_, ty)| self.in_line(*ty)).collect();
        classes.sort_by_key(|(i, _)| i.0);
        let loc = self.program.functions[entry.0 as usize].loc;
        let mut stmts = Vec::new();
        for (info, ty) in classes {
            let mut name = hir::live::type_key(self.hir, &self.tys, ty).into_bytes();
            name.push(0);
            let name = Operand::Const(Const::Data(self.program.add_data(name)));
            let args = vec![name, Operand::Const(Const::TypeInfo(info))];
            let kind = Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::LiveType), args };
            stmts.push(Statement { kind, loc, unwind: None });
        }
        self.program.functions[entry.0 as usize].blocks[0].stmts.splice(0..0, stmts);
    }

    /// The method table of `concrete` for the trait type `dyn_ty`, for a
    /// trait value that holds one.
    fn vtable(&mut self, concrete: Ty, dyn_ty: Ty) -> VTableId {
        if self.held.insert(concrete) {
            self.tabled.push(concrete);
        }
        self.table_for(concrete, dyn_ty)
    }

    /// As [`Self::vtable`], for a cast, which makes no value.
    fn table_for(&mut self, concrete: Ty, dyn_ty: Ty) -> VTableId {
        if let Some(v) = self.vtables.get(&(concrete, dyn_ty)) {
            return *v;
        }
        let tr = self.tys.dyn_of(dyn_ty).expect("a trait type").clone();
        let type_id = self.type_id(concrete);
        // The trait's members, then those of the traits it extends, in the
        // order `with_supers` gives (`dyn_slot` counts the same way).
        let mut members: Vec<(hir::FuncId, Vec<Ty>)> = Vec::new();
        let tys = &mut self.tys;
        for t in hir::Hir::supers_in(&self.hir.traits, &tr, None, &mut |t, sb| tys.subst(t, sb)) {
            for m in &self.hir.trait_def(t.trait_).members {
                members.push((m.func, t.args.clone()));
            }
        }
        let mut funcs = Vec::new();
        // A scalar is boxed, and its methods take it by value: the table
        // has versions that read it from the box.
        let scalar = !self.by_ref(concrete) && self.mty(concrete).is_some_and(|m| !m.is_agg());
        for (m, args) in members {
            // Every implementation lends its result: the entry counts none.
            let lent = self.lent_slot(m, &args).is_some();
            let mut targs = args;
            targs.push(concrete);
            // The return the trait declares, against the implementation's.
            let declared = {
                let mdef = self.hir.func(m);
                let sub: Vec<(hir::ParamId, Ty)> = mdef.generics.iter().copied().zip(targs.iter().copied()).collect();
                self.tys.subst(mdef.ret, &sub)
            };
            let (f, t) = self.resolve(m, targs);
            let actual = {
                let fdef = self.hir.func(f);
                let sub: Vec<(hir::ParamId, Ty)> = fdef.generics.iter().copied().zip(t.iter().copied()).collect();
                self.tys.subst(fdef.ret, &sub)
            };
            let ret = (declared != actual && self.tys.dyn_of(declared).is_some() && self.tys.dyn_of(actual).is_none())
                .then_some(declared);
            let (f, t) = self.expanded(f, t);
            let shim = Shim { recv: scalar, ret, ..Shim::default() };
            if lent {
                assert!(shim == Shim::default(), "a lent entry of a table for a value in a box");
                funcs.push(self.lent_id(f, t));
            } else if shim != Shim::default() {
                let key = (f, t, shim);
                let id = match self.boxed_funcs.get(&key) {
                    Some(id) => *id,
                    None => {
                        let id = self.new_func(Work::Boxed(key.0, key.1.clone(), shim));
                        self.boxed_funcs.insert(key, id);
                        id
                    }
                };
                funcs.push(id);
            } else {
                funcs.push(self.func_id(f, t));
            }
        }
        let id = VTableId(self.program.vtables.len() as u32);
        let obj_offset = if self.by_ref(concrete) { 0 } else { OBJECT_HEADER };
        let dyn_key = match dyn_ty {
            Ty::Dyn(id) => id.0,
            _ => u32::MAX,
        };
        self.program.vtables.push(VTable { type_id, obj_offset, funcs, dyn_key });
        self.vtables.insert((concrete, dyn_ty), id);
        id
    }

    fn adt(&mut self, ty: Ty) -> AdtLayout {
        if let Some(a) = self.adts.get(&ty) {
            return a.clone();
        }
        let (id, _) = self.tys.adt_of(ty).expect("a declared type");
        if self.hir.adt(id).kind == AdtKind::Enum {
            return self.enum_layout(ty);
        }
        // The lock of a `shared class` comes first.
        let mut size = if self.lock_room(id) { crate::MONITOR } else { 0 };
        let mut align = 1u32;
        let mut offsets = Vec::new();
        let mut fields = Vec::new();
        let mut refs = Vec::new();
        let repr = self.hir.reprs.get(&id).copied().unwrap_or_default();
        // The closed flag of a `Closeable` class follows its fields; in a
        // hierarchy it comes before the own fields of the class that made
        // the line `Closeable`, so that it has one offset in all of them.
        let closed_at = self.closed_index(ty);
        let mut closed = None;
        for fi in 0..self.field_count(ty) {
            if closed_at == Some(fi) {
                closed = Some(size);
                size += 1;
            }
            let fty = self.field_ty(ty, fi);
            match self.mty(fty) {
                Some(t) => {
                    // `@Layout(Packed)`: no padding (chapter 10.5).
                    let (s, a) = (self.program.size_of(t), if repr.packed { 1 } else { self.program.align_of(t) });
                    size = size.next_multiple_of(a);
                    offsets.push(Some(size));
                    if self.is_weak(ty, fi) {
                        refs.push(crate::RefSlot { offset: size, kind: crate::RcKind::Weak, guards: Vec::new() });
                    } else {
                        refs.extend(self.refs_of(fty).iter().map(|r| r.shifted(size, None)));
                    }
                    if let Some(dty) = self.dbg_ty(fty) {
                        fields.push(LayoutField { name: self.field_name(ty, fi), offset: size, ty: dty });
                    }
                    size += s;
                    align = align.max(a);
                }
                None => offsets.push(None),
            }
        }
        if closed_at.is_some() && closed.is_none() {
            closed = Some(size);
            size += 1;
        }
        if let Some(n) = repr.align {
            align = align.max(n);
        }
        let size = size.next_multiple_of(align);
        let class = self.hir.adt(id).kind == AdtKind::Class;
        let name = self.show(ty);
        let made = Layout { size, align, name, class, fields, variants: Vec::new(), refs };
        let layout = match self.class_ids.get(&ty) {
            Some(&l) => {
                self.program.layouts[l.0 as usize] = made;
                l
            }
            None => {
                self.program.layouts.push(made);
                LayoutId(self.program.layouts.len() as u32 - 1)
            }
        };
        let a = AdtLayout { layout, offsets, variants: Vec::new(), closed };
        self.adts.insert(ty, a.clone());
        a
    }

    /// A class with a superclass or subclasses: its `close()` may be
    /// replaced, and `super.close()` must still run, so the flag is tested
    /// where `close()` is called, not inside it.
    pub(super) fn in_line(&self, ty: Ty) -> bool {
        self.tys.adt_of(ty).is_some_and(|(a, _)| {
            let d = self.hir.adt(a);
            d.kind == AdtKind::Class && (d.open || d.parent.is_some())
        })
    }

    /// Before which field a `Closeable` class keeps its closed flag.
    fn closed_index(&mut self, ty: Ty) -> Option<usize> {
        self.close_method(ty)?;
        let (id, _) = self.tys.adt_of(ty)?;
        let def = self.hir.adt(id);
        if def.parent.is_none() && !def.open {
            return Some(def.fields.len());
        }
        // The topmost class of the line that is `Closeable`.
        let mut at = ty;
        loop {
            let (a, args) = self.tys.adt_of(at).map(|(a, x)| (a, x.to_vec()))?;
            let d = self.hir.adt(a);
            let Some(p) = d.parent else { return Some(d.inherited) };
            let s: Vec<(hir::ParamId, Ty)> = d.generics.iter().copied().zip(args).collect();
            let up = self.tys.subst(p, &s);
            if self.close_method(up).is_none() {
                return Some(d.inherited);
            }
            at = up;
        }
    }

    /// The `close()` of a class that implements `Closeable`.
    fn close_method(&self, ty: Ty) -> Option<hir::FuncId> {
        let closeable = self.hir.closeable?;
        let (id, _) = self.tys.adt_of(ty)?;
        let def = self.hir.adt(id);
        if def.kind != AdtKind::Class {
            return None;
        }
        def.impls.iter().find(|i| i.trait_ref.trait_ == closeable).map(|i| i.funcs[0])
    }

    /// The offset in a `Closeable` class instance's fields of the byte
    /// saying it is closed.
    fn closed_flag(&mut self, ty: Ty) -> Option<u32> {
        self.adt(ty).closed
    }

    /// The layout id of a class, made later if it is not made yet.
    fn class_layout_id(&mut self, ty: Ty) -> LayoutId {
        if let Some(a) = self.adts.get(&ty) {
            return a.layout;
        }
        if let Some(&l) = self.class_ids.get(&ty) {
            return l;
        }
        let l = LayoutId(self.program.layouts.len() as u32);
        let name = self.show(ty);
        let placeholder =
            Layout { size: 0, align: 1, name, class: true, fields: Vec::new(), variants: Vec::new(), refs: Vec::new() };
        self.program.layouts.push(placeholder);
        self.class_ids.insert(ty, l);
        self.pending_classes.push(ty);
        l
    }

    /// Whether field `index` of the class `ty` is `weak`.
    /// A `weak` field of a type parameter's type holds weakly only where
    /// the parameter is a class: elsewhere it holds its value as any field.
    fn is_weak(&mut self, ty: Ty, index: usize) -> bool {
        let declared =
            self.tys.adt_of(ty).is_some_and(|(id, _)| self.hir.adt(id).fields.get(index).is_some_and(|f| f.weak));
        if !declared {
            return false;
        }
        let field = self.field_ty(ty, index);
        let inner = self.tys.inner(field).unwrap_or(field);
        self.is_class(inner)
    }

    /// The element type of a `List`.
    /// Whether a value of `ty` is a reference to a counted heap block of
    /// its own (a class instance or a list), which a trait value holds as
    /// it is rather than in a box.
    fn by_ref(&self, ty: Ty) -> bool {
        self.is_class(ty) || self.list_elem(ty).is_some()
    }

    fn list_elem(&self, ty: Ty) -> Option<Ty> {
        match self.tys.adt_of(ty) {
            Some((id, args)) if Some(id) == self.hir.list => Some(args[0]),
            _ => None,
        }
    }

    fn layout(&mut self, ty: Ty) -> LayoutId {
        self.adt(ty).layout
    }

    fn adt_subst(&self, ty: Ty) -> Vec<(hir::ParamId, Ty)> {
        match self.tys.adt_of(ty) {
            Some((adt, args)) => self.hir.adt(adt).generics.iter().copied().zip(args.iter().copied()).collect(),
            None => Vec::new(),
        }
    }

    /// The element type and length of an `Array<T, N>`.
    pub(crate) fn array_of(&self, ty: Ty) -> Option<(Ty, u32)> {
        match self.tys.adt_of(ty) {
            Some((id, args)) if Some(id) == self.hir.array || Some(id) == self.hir.simd => match args[1] {
                Ty::Size(n) => Some((args[0], n)),
                _ => None,
            },
            Some((id, args)) if Some(id) == self.hir.mask => match args[0] {
                Ty::Size(n) => Some((Ty::Bool, n)),
                _ => None,
            },
            _ => None,
        }
    }

    /// How many fields a value of `ty` has: an `Array<T, N>` has `N`, all
    /// of type `T`, laid out as fields are.
    pub(crate) fn field_count(&self, ty: Ty) -> usize {
        match self.array_of(ty) {
            Some((_, n)) => n as usize,
            None => self.tys.adt_of(ty).map_or(0, |(id, _)| self.hir.adt(id).fields.len()),
        }
    }

    /// The fields `==` and `hash()` read on a value of `ty`.
    pub(crate) fn eq_fields(&self, ty: Ty) -> Vec<usize> {
        match self.array_of(ty) {
            Some((_, n)) => (0..n as usize).collect(),
            None => self.hir.eq_fields(self.tys.adt_of(ty).unwrap().0),
        }
    }

    fn field_name(&self, ty: Ty, index: usize) -> String {
        match self.array_of(ty) {
            Some(_) => format!("[{index}]"),
            None => self.hir.adt(self.tys.adt_of(ty).unwrap().0).fields[index].name.clone(),
        }
    }

    /// The inlining hint of `@Inline`, `@NoInline` or `@Cold` on `func`.
    fn inline_hint(&self, func: hir::FuncId) -> crate::Inline {
        let on = |name| self.hir.has_builtin(hir::Annotated::Func(func), name);
        if on("Cold") {
            crate::Inline::Cold
        } else if on("NoInline") {
            crate::Inline::Never
        } else if on("Inline") {
            crate::Inline::Always
        } else if self.hir.func(func).params.iter().any(|p| matches!(p.ty, hir::Ty::Fn(_))) {
            // A function that takes a lambda (`map`, `filter`, `fold`) is
            // inlined where it is called, so the lambda is too: the loop
            // then runs the lambda's code with no call through a pointer
            // (chapter 27.3). Not a long one called often: see `opt::lambda_inline`.
            crate::Inline::Lambda
        } else {
            crate::Inline::Default
        }
    }

    /// What the constructor `func` stores in each field, in order, when
    /// that is all it does: its parameters, each once, and literals (`pub
    /// var n = 0` in the body); no superclass, no `init`. A call of it
    /// builds the instance in place, so the arguments the caller owns move
    /// into the fields rather than being retained by the constructor and
    /// released by the caller. A value that holds no reference has nothing
    /// to gain, and keeps the call.
    fn plain_ctor(&mut self, func: hir::FuncId, ty: Ty) -> Option<(hir::AdtId, Vec<Filled<'a>>)> {
        let hir = self.hir;
        let def = hir.func(func);
        let FuncKind::Ctor { adt } = def.kind else { return None };
        let a = hir.adt(adt);
        let fits = match a.kind {
            AdtKind::Class => a.parent.is_none() && a.inherited == 0,
            // A list, an array and a pointer are made in ways of their own.
            AdtKind::Value => self.managed(ty) && self.array_of(ty).is_none() && self.list_elem(ty).is_none(),
            AdtKind::Enum => false,
        };
        if !fits {
            return None;
        }
        let body = def.body.as_ref()?;
        let ExprKind::Block { stmts, tail: Some(tail) } = &body.expr(body.root?).kind else { return None };
        let mut literals: Vec<(hir::LocalId, Filled)> = Vec::new();
        for s in stmts {
            let hir::Stmt::Let { local, init: Some(init) } = s else { return None };
            let slot = match &body.expr(*init).kind {
                ExprKind::Lit(lit) => Filled::Lit(lit),
                ExprKind::ListLit(elems) if elems.is_empty() => Filled::Empty,
                _ => return None,
            };
            literals.push((*local, slot));
        }
        let ExprKind::New { adt: made, fields } = &body.expr(*tail).kind else { return None };
        let mut slots = Vec::new();
        let mut next = 0;
        for f in fields {
            let ExprKind::Local(l) = body.expr(*f).kind else { return None };
            slots.push(match literals.iter().find(|(x, _)| *x == l) {
                Some((_, slot)) => *slot,
                None if body.params.get(next) == Some(&l) => {
                    next += 1;
                    Filled::Param(next - 1)
                }
                None => return None,
            });
        }
        (*made == adt && next == body.params.len()).then_some((adt, slots))
    }

    /// The type of field `index` of a value or class of type `ty`.
    fn field_ty(&mut self, ty: Ty, index: usize) -> Ty {
        if let Some((elem, _)) = self.array_of(ty) {
            return elem;
        }
        let (id, _) = self.tys.adt_of(ty).unwrap();
        let raw = self.hir.adt(id).fields[index].ty;
        let subst = self.adt_subst(ty);
        self.tys.subst(raw, &subst)
    }

    /// The declared type of a field of a variant of the enum type `ty`.
    fn variant_value_ty(&mut self, ty: Ty, variant: usize, index: usize) -> Ty {
        let (id, _) = self.tys.adt_of(ty).unwrap();
        let raw = self.hir.adt(id).variants[variant].fields[index].ty;
        let subst = self.adt_subst(ty);
        self.tys.subst(raw, &subst)
    }

    /// The type a field of a variant of the enum type `ty` is stored as:
    /// its declared type, or `__Indirect<T>` for a field whose type holds
    /// the enum again (chapter 2.6).
    fn variant_field_ty(&mut self, ty: Ty, variant: usize, index: usize) -> Ty {
        let t = self.variant_value_ty(ty, variant, index);
        match self.boxed_ty(ty, variant, index, t) {
            Some(b) => b,
            None => t,
        }
    }

    /// The box type of a boxed field, whose declared type is `t`.
    fn boxed_ty(&mut self, ty: Ty, variant: usize, index: usize, t: Ty) -> Option<Ty> {
        let (id, _) = self.tys.adt_of(ty)?;
        if !self.hir.boxed_fields.contains(&(id, variant, index)) {
            return None;
        }
        let indirect = self.hir.indirect.expect("the prelude declares `__Indirect`");
        Some(self.tys.app(indirect, vec![t]))
    }

    /// An enum: a tag, then the fields of the variant it holds, each
    /// variant laid out from the same offset.
    fn enum_layout(&mut self, ty: Ty) -> AdtLayout {
        let (id, _) = self.tys.adt_of(ty).unwrap();
        let tag = self.tag_mty(id);
        let tag_size = self.program.size_of(tag);
        let mut per_variant = Vec::new();
        let mut payload_align = 1u32;
        for vi in 0..self.hir.adt(id).variants.len() {
            let mut size = 0u32;
            let mut offsets = Vec::new();
            for fi in 0..self.hir.adt(id).variants[vi].fields.len() {
                let fty = self.variant_field_ty(ty, vi, fi);
                match self.mty(fty) {
                    Some(t) => {
                        let (s, a) = (self.program.size_of(t), self.program.align_of(t));
                        size = size.next_multiple_of(a);
                        offsets.push(Some(size));
                        size += s;
                        payload_align = payload_align.max(a);
                    }
                    None => offsets.push(None),
                }
            }
            per_variant.push((offsets, size));
        }
        let start = tag_size.next_multiple_of(payload_align);
        let align = payload_align.max(tag_size);
        let mut size = tag_size;
        let tag_names = crate::TagNames {
            name: format!("{}.tag", self.show(ty)),
            bytes: tag_size as u8,
            variants: self.hir.adt(id).variants.iter().map(|v| v.name.clone()).collect(),
            values: (0..self.hir.adt(id).variants.len()).map(|v| self.hir.tag_value(id, v)).collect(),
        };
        let tag_id = self.program.tags.len() as u32;
        self.program.tags.push(tag_names);
        let fields = vec![LayoutField { name: "variant".into(), offset: 0, ty: DbgTy::Tag(tag_id) }];
        let mut all = Vec::new();
        let mut dbg_variants = Vec::new();
        let mut refs = Vec::new();
        for (vi, (offsets, vsize)) in per_variant.into_iter().enumerate() {
            let mut vfields = Vec::new();
            if vsize > 0 {
                size = size.max(start + vsize);
            }
            let offsets: Vec<Option<u32>> = offsets.into_iter().map(|o| o.map(|o| start + o)).collect();
            for (fi, off) in offsets.iter().enumerate() {
                let fty = self.variant_field_ty(ty, vi, fi);
                if let Some(off) = off {
                    let guard = crate::Guard { offset: 0, ty: tag, test: crate::GuardTest::Eq(vi as i64) };
                    refs.extend(self.refs_of(fty).iter().map(|r| r.shifted(*off, Some(guard))));
                }
                if let (Some(off), Some(dty)) = (off, self.dbg_ty(fty)) {
                    let v = &self.hir.adt(id).variants[vi];
                    vfields.push(LayoutField { name: v.fields[fi].name.clone(), offset: *off, ty: dty });
                }
            }
            dbg_variants.push((self.hir.adt(id).variants[vi].name.clone(), vfields));
            all.push(offsets);
        }
        let size = size.next_multiple_of(align);
        let layout = LayoutId(self.program.layouts.len() as u32);
        let name = self.show(ty);
        self.program.layouts.push(Layout { size, align, name, class: false, fields, variants: dbg_variants, refs });
        let a = AdtLayout { layout, offsets: Vec::new(), variants: all, closed: None };
        self.adts.insert(ty, a.clone());
        a
    }

    /// Whether a `T?` is a pointer that is null for null: when `T` is a class.
    fn niche(&self, ty: Ty) -> bool {
        match self.tys.inner(ty).and_then(|t| self.tys.adt_of(t)) {
            Some((id, _)) => {
                self.hir.adt(id).kind == AdtKind::Class
                    || [self.hir.ptr, self.hir.cstr, self.hir.cfn].contains(&Some(id))
            }
            None => false,
        }
    }

    /// A `T?` that is not a class reference: a byte that is 1 when there
    /// is a value, then the value.
    fn nullable_layout(&mut self, ty: Ty) -> (LayoutId, u32) {
        if let Some(l) = self.nullables.get(&ty) {
            return *l;
        }
        let inner = self.tys.inner(ty).unwrap();
        let mut fields = vec![LayoutField { name: "some".into(), offset: 0, ty: DbgTy::Bool }];
        let flag = crate::Guard { offset: 0, ty: MTy::I8, test: crate::GuardTest::NonZero };
        let mut refs = Vec::new();
        let (size, align, off) = match self.mty(inner) {
            Some(t) => {
                let (s, a) = (self.program.size_of(t), self.program.align_of(t));
                let off = 1u32.next_multiple_of(a);
                refs = self.refs_of(inner).iter().map(|r| r.shifted(off, Some(flag))).collect();
                if let Some(d) = self.dbg_ty(inner) {
                    fields.push(LayoutField { name: "value".into(), offset: off, ty: d });
                }
                ((off + s).next_multiple_of(a), a, off)
            }
            None => (1, 1, 1),
        };
        let layout = LayoutId(self.program.layouts.len() as u32);
        let name = self.show(ty);
        self.program.layouts.push(Layout { size, align, name, class: false, fields, variants: Vec::new(), refs });
        self.nullables.insert(ty, (layout, off));
        (layout, off)
    }

    /// The type of an enum's tag: the variant's index, or for a
    /// `@Layout(C)` enum its backing value (chapter 25.8).
    pub(super) fn tag_mty(&self, id: hir::AdtId) -> MTy {
        if let Some(t) = self.hir.c_enum(id) {
            return match t.bits() {
                8 => MTy::I8,
                16 => MTy::I16,
                32 => MTy::I32,
                _ => MTy::I64,
            };
        }
        match self.hir.adt(id).variants.len() {
            0..=256 => MTy::I8,
            257..=65536 => MTy::I16,
            _ => MTy::I32,
        }
    }

    fn variant_field(&mut self, ty: Ty, variant: usize, index: usize) -> Option<(u32, MTy)> {
        let off = self.adt(ty).variants[variant][index]?;
        let fty = self.variant_field_ty(ty, variant, index);
        Some((off, self.mty(fty)?))
    }

    /// What the prelude asks about a type, a constant of each instance:
    /// whether letting go of a value of `ty` may run code of the program, and
    /// whether one holds counted references. `None` for the name of any
    /// other function.
    fn about_type(&mut self, name: &str, ty: Ty) -> Option<bool> {
        match name {
            "__mayClose" => Some(self.hir.may_close(&mut self.tys, ty)),
            "__counted" => Some(self.managed(ty)),
            _ => None,
        }
    }

    /// The machine type of a value of `ty`; `None` for types without values.
    fn mty(&mut self, ty: Ty) -> Option<MTy> {
        Some(match ty {
            Ty::Unit | Ty::Never | Ty::Null => return None,
            Ty::Nullable(_) if self.niche(ty) => MTy::Ptr,
            Ty::Nullable(_) => MTy::Agg(self.nullable_layout(ty).0),
            Ty::Bool => MTy::I8,
            Ty::Char => MTy::I32,
            Ty::Str => MTy::Agg(STRING),
            Ty::Int(t) => match t.bits() {
                8 => MTy::I8,
                16 => MTy::I16,
                32 => MTy::I32,
                _ => MTy::I64,
            },
            Ty::Float(hir::FloatTy::F32) => MTy::F32,
            Ty::Float(hir::FloatTy::F64) => MTy::F64,
            Ty::Float(hir::FloatTy::F16 | hir::FloatTy::BF16) => MTy::I16,
            _ if self.list_elem(ty).is_some() || self.is_raw_ptr(ty) => MTy::Ptr,
            Ty::Adt(_) | Ty::App(_) => match self.hir.adt(self.tys.adt_of(ty).unwrap().0).kind {
                AdtKind::Value | AdtKind::Enum => MTy::Agg(self.layout(ty)),
                AdtKind::Class => MTy::Ptr,
            },
            Ty::Dyn(_) => MTy::Agg(self.dyn_layout()),
            Ty::Fn(_) => MTy::Agg(self.fn_layout()),
            Ty::Param(_) => unreachable!("a type parameter in an instance"),
            Ty::Size(_) => unreachable!("a size is not the type of a value"),
            Ty::Error => unreachable!("lowering a program with type errors"),
        })
    }

    /// The type the debugger shows for a value of `ty`.
    fn dbg_ty(&mut self, ty: Ty) -> Option<DbgTy> {
        Some(match ty {
            Ty::Unit | Ty::Never | Ty::Error | Ty::Null => return None,
            Ty::Nullable(_) if self.niche(ty) => return self.dbg_ty(self.tys.inner(ty).unwrap()),
            Ty::Nullable(_) => DbgTy::Value(self.nullable_layout(ty).0),
            Ty::Bool => DbgTy::Bool,
            Ty::Char => DbgTy::Char,
            Ty::Str => DbgTy::String,
            Ty::Int(t) => DbgTy::Int { bits: t.bits() as u8, signed: t.signed() },
            Ty::Float(hir::FloatTy::F32) => DbgTy::Float { bits: 32 },
            Ty::Float(hir::FloatTy::F64) => DbgTy::Float { bits: 64 },
            Ty::Float(hir::FloatTy::F16) => DbgTy::Float { bits: 16 },
            Ty::Float(hir::FloatTy::BF16) => DbgTy::Int { bits: 16, signed: false },
            _ if self.is_raw_ptr(ty) => DbgTy::Int { bits: 64, signed: false },
            _ if self.list_elem(ty).is_some() => DbgTy::Bytes,
            Ty::Adt(_) | Ty::App(_) => match self.hir.adt(self.tys.adt_of(ty).unwrap().0).kind {
                AdtKind::Value | AdtKind::Enum => DbgTy::Value(self.layout(ty)),
                AdtKind::Class => DbgTy::Class(self.class_layout_id(ty)),
            },
            Ty::Dyn(_) => DbgTy::Value(self.dyn_layout()),
            Ty::Fn(_) => DbgTy::Value(self.fn_layout()),
            Ty::Param(_) | Ty::Size(_) => return None,
        })
    }

    fn loc(&self, span: hir::Span) -> Loc {
        (self.locate)(span)
    }

    /// The position of the last character of `span`.
    fn end_loc(&self, span: hir::Span) -> Loc {
        let end = span.range.end().checked_sub(1.into()).unwrap_or(span.range.end()).max(span.range.start());
        (self.locate)(hir::Span { file: span.file, range: hir::TextRange::empty(end) })
    }

    fn num(&self, ty: Ty) -> Num {
        match ty {
            Ty::Int(t) => Num::Int { bits: t.bits() as u8, signed: t.signed() },
            Ty::Float(hir::FloatTy::F32) => Num::Float { bits: 32 },
            Ty::Float(hir::FloatTy::F64) => Num::Float { bits: 64 },
            Ty::Float(hir::FloatTy::F16) => Num::Half { brain: false },
            Ty::Float(hir::FloatTy::BF16) => Num::Half { brain: true },
            Ty::Bool => Num::Int { bits: 8, signed: false },
            Ty::Char => Num::Int { bits: 32, signed: false },
            _ => self.ptr_num(),
        }
    }

    fn ptr_num(&self) -> Num {
        Num::Int { bits: (self.program.ptr_bytes * 8) as u8, signed: false }
    }

    fn field(&mut self, ty: Ty, index: usize) -> Option<(u32, MTy)> {
        let off = self.adt(ty).offsets[index]?;
        let fty = self.field_ty(ty, index);
        Some((off, self.mty(fty)?))
    }
}

/// What a handler releases first: a variable, or a temporary.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Owner {
    Var(LocalId, Ty),
    Temp(Place, Ty),
}

/// A loop being lowered: where `continue` and `break` go, and the depths
/// of the ownership scopes they leave.
#[derive(Debug, Clone, Copy)]
struct Loop {
    cont: BlockId,
    brk: BlockId,
    temps: usize,
    scopes: usize,
}

/// An expression's result.
#[derive(Debug, Clone, Copy)]
enum Val {
    /// No value: `Unit`, or code that is never reached.
    None,
    Op(Operand),
    /// An aggregate, in memory.
    Mem(Place),
}

/// What a plain constructor stores in a field ([`Lower::plain_ctor`]).
#[derive(Clone, Copy)]
enum Filled<'a> {
    Param(usize),
    Lit(&'a hir::Lit),
    /// `[]`.
    Empty,
}

struct FnLower<'l, 'a> {
    l: &'l mut Lower<'a>,
    body: &'a hir::Body,
    func: Function,
    cur: BlockId,
    locals: Vec<Option<LocalId>>,
    /// `self` of a `mut fun` is a pointer to the caller's value.
    self_by_ref: bool,
    loops: Vec<Loop>,
    /// Temporaries holding references not stored anywhere yet, which the
    /// statement making them releases (see `rc`).
    owned: Vec<(Place, Ty)>,
    /// Those of them that are one more reference to what something else
    /// holds too (`pin`).
    pins: HashSet<LocalId>,
    /// Where each open temporary scope starts in `owned`.
    temp_scopes: Vec<usize>,
    /// The variables owning references, per block.
    scopes: Vec<Vec<(LocalId, Ty)>>,
    /// Locals made for intermediate results, which nothing else changes.
    temps: HashSet<LocalId>,
    /// The source position of the code being lowered.
    loc: Loc,
    /// The type arguments of this instance.
    subst: Vec<(hir::ParamId, Ty)>,
    /// The type of each expression and local, in this instance.
    expr_tys: Vec<Ty>,
    ret_ty: Ty,
    /// The trait type the result is boxed into (see [`Shim::ret`]).
    ret_dyn: Option<Ty>,
    local_tys: Vec<Ty>,
    /// The function instance being lowered, or the one whose lambda is.
    owner: hir::FuncId,
    targs: Vec<Ty>,
    /// The parameters of the function or lambda being lowered.
    params: Vec<hir::LocalId>,
    /// Per local: it is a `var` a lambda captures, so its local holds the
    /// address of a heap cell holding the value.
    cells: Vec<bool>,
    /// The locals that borrow what they hold (`find_borrowers`).
    borrowed: Vec<hir::LocalId>,
    /// The `var` fields this function, or one it calls, may assign, once
    /// asked for (`keeps_field`): `None` inside when it may be any.
    written: Option<borrow::Written>,
    /// While `find_borrowers` runs: the assignments that take nothing from
    /// some locals, which `written` leaves out, and the local it decides on.
    last_writes: Vec<borrow::Last>,
    deciding: Option<hir::LocalId>,
    /// What the checker proved of this body is not taken (`others_change`).
    doubted: bool,
    /// Temporaries that hold a string literal, which is never counted.
    literals: HashSet<LocalId>,
    /// The expression each place was the value of, with `names_kept`.
    origins: Vec<(Place, ExprId)>,
    /// The variables of `for x in list` loops: each reads an element of
    /// the block the loop holds, which keeps it alive through the body.
    lent: Vec<hir::LocalId>,
    /// While [`Self::place`] finds a place only to read it: a field of a
    /// list's element is then read in the list's block, without copying
    /// the element.
    reading: bool,
    /// The place being found is used after more code has run, or by code that
    /// may let go of the object it is in: that object is held until the end
    /// of the statement. `Some(true)` when variables may change too.
    holding: Option<bool>,
    /// The variables of loops whose lists take the blocks that the turn
    /// before left ([`rooms`]).
    rooms: HashMap<LocalId, Vec<rooms::Room>>,
    /// Whether nothing but the variable refers to its list, once asked.
    own_lists: HashMap<hir::LocalId, bool>,
    /// The locals holding cells this function owns.
    cell_locals: HashSet<LocalId>,
    /// The failure handlers made so far, by the ownership state they
    /// release (see `unwind`).
    handlers: crate::fast::HashMap<Option<(BlockId, Owner)>, BlockId>,
    /// Lowering a handler, whose own code raises nothing.
    in_handler: bool,
    /// The `use` variables, with the `close()` call each runs.
    uses: HashMap<LocalId, ExprId>,
    /// While lowering a `close()` of `use`: where its failure goes.
    forced_unwind: Option<BlockId>,
    /// While lowering the stage-by-stage form of a chain whose fused loop
    /// failed: no chain is fused, and these expressions, computed before
    /// the loop, are not computed again (see `fuse`).
    stage_by_stage: Vec<(ExprId, Val)>,
    /// What those stage-by-stage forms give: they fail as the loop did, so
    /// no value comes from there that the loop does not compute (`within`).
    computed_again: Vec<LocalId>,
    /// The variable that stands for an element of a list, changed where it
    /// is: its local has the element's address ([`element`]).
    viewed: Option<hir::LocalId>,
    /// The `inout` parameters looked at by `reached_by_others`.
    reached: HashMap<hir::LocalId, bool>,
    /// While [`Self::held_row`] looks at a loop: the indices of the rows
    /// that it changes.
    changed_rows: Option<Vec<ExprId>>,
    /// The elements that are the next step of a walk ([`Self::note_steps`]).
    walk_steps: HashSet<ExprId>,
    /// The range of the elements of the function's local lists of `Int`,
    /// computed when first asked for (`range`).
    elem_ranges: Option<HashMap<hir::LocalId, (i64, i64)>>,
    /// The intervals of its `Int` locals, for loops that only fill lists,
    /// found when first asked for; `None` inside when there are none.
    ranges: Option<Option<range::Analysis<'a>>>,
    /// The lists that trade places in a loop around and are each their
    /// block's only user in it, and how many there were before each loop
    /// (`inplace`).
    alone: Vec<hir::LocalId>,
    alone_before: Vec<usize>,
    /// While a loop is written twice for the loops inside it (`nest`), and
    /// in the copy where they are proven in range, their accesses.
    nested: bool,
    trusted: Vec<ExprId>,
    /// The count of each list parameter the function never reassigns,
    /// read once at entry: its block is shared with the caller, so nothing
    /// changes it in place while the function runs (copy on write), and
    /// one read lets the optimizer see that a loop bound and the index
    /// checks against it agree.
    list_counts: HashMap<hir::LocalId, Operand>,
    /// The strings a loop reads byte by byte, and where the bytes of those
    /// that have their value already are ([`texts`]).
    texts: HashSet<hir::LocalId>,
    text_data: HashMap<hir::LocalId, LocalId>,
    /// Lists the loops being lowered write in place ([`inplace`]).
    in_place: Vec<(hir::LocalId, Operand)>,
    /// Element accesses of the loop being written whose indices a test
    /// before the loop proved in range (see `affine`).
    proven: Vec<affine::Proven>,
    /// While a loop is looked at by `affine_plan`: what each `let` of its
    /// body is given, and those the index being read is made with.
    loop_lets: Vec<(hir::LocalId, ExprId)>,
    through: Vec<hir::LocalId>,
    /// The body of a counted `while` being lowered as a loop over a range
    /// (`affine::counted_while`): its last statement, the step, is left
    /// to the loop.
    skip_last: Option<ExprId>,
    /// Set while the copy of a loop whose integers were shown to stay
    /// small is written: its `Int` operations are not checked.
    wrap: bool,
    /// Set while a loop that only fills lists is written: its `Int`
    /// operations were shown to stay in range ([`filled`]).
    in_range: bool,
    /// Locals whose `+= 1` cannot overflow ([`counter`]).
    counters: HashSet<hir::LocalId>,
    /// This function is the version of a method returning `self` that
    /// is called where the result is dropped (see [`Shim::quiet`]).
    quiet: bool,
    /// This is the version that lends its result (see [`Shim::lent`]).
    lent_result: bool,
    /// The call evaluated next is to lend its result.
    asks_lent: bool,
    /// The receiver of the call that the statement being lowered is: its
    /// result is dropped.
    dropped: Option<ExprId>,
    /// The block, `if` or `match` evaluated next whose value is dropped, and
    /// so that of what it ends with ([`Self::unread`]).
    unread: Option<ExprId>,
    /// The `s + x` whose result goes back into the local `s`, a String:
    /// its text may be joined in the room left in `s`'s block.
    growing: Option<ExprId>,
    /// The lists written in the body that it only reads, once one is
    /// asked for ([`Self::read_only_list`]).
    read_only: Option<HashSet<ExprId>>,
    /// Set for the one concatenation that `growing` names.
    grow: bool,
    /// The text of an integer that the call being lowered only copies, so
    /// that it may stay in this function\'s memory.
    framed: Option<ExprId>,
    /// The lambdas given to a call that only calls them: what they capture
    /// lies in this function's frame (`called.rs`).
    called: HashSet<ExprId>,
}

impl<'a> Lower<'a> {
    /// The path symbols of `file`'s declarations start with: the program's,
    /// then the file's package under `src/` (chapter 12.1).
    pub(crate) fn package_path<'p>(&self, package: &[&'p str], file: usize) -> Vec<&'p str>
    where
        'a: 'p,
    {
        let mut path: Vec<&'p str> = package.to_vec();
        let sub = self.hir.file_packages.get(file).map_or("", String::as_str);
        path.extend(sub.split('.').filter(|s| !s.is_empty()));
        path
    }
}

impl Lower<'_> {
    /// Whether `func` takes `self` by address: a `mut fun` of a value, or
    /// a trait's `mut fun` default run on a value.
    fn self_by_ref(&self, func: hir::FuncId, targs: &[Ty]) -> bool {
        let def = self.hir.func(func);
        match def.kind {
            FuncKind::Method { adt, mutates: true } => self.hir.adt(adt).kind.is_value(),
            FuncKind::Trait { trait_, index } => {
                let t = self.hir.trait_def(trait_);
                if !t.members.get(index).is_some_and(|m| m.mutates) {
                    return false;
                }
                let at = def.generics.iter().position(|p| *p == t.self_param);
                // The expansion of a default takes the type it is for.
                let own = def.body.as_ref().and_then(|b| b.params.first().map(|p| b.local(*p)));
                at.and_then(|i| targs.get(i).copied())
                    .or_else(|| own.filter(|l| at.is_none() && l.is_self).map(|l| l.ty))
                    .and_then(|ty| self.tys.adt_of(ty))
                    .is_some_and(|(a, _)| self.hir.adt(a).kind.is_value())
            }
            _ => false,
        }
    }
}

impl<'l, 'a> FnLower<'l, 'a> {
    fn lower(l: &'l mut Lower<'a>, id: hir::FuncId, targs: &[Ty], package: &[&str], shim: Shim) -> Function {
        let def: &'a hir::FuncDef = l.hir.func(id);
        let recognised: &'a HashMap<hir::FuncId, hir::Body> = l.recognised;
        let body = recognised.get(&id).or(def.body.as_ref()).expect("checked functions have bodies");
        let self_by_ref = l.self_by_ref(id, targs);
        let subst: Vec<(hir::ParamId, Ty)> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
        let expr_tys: Vec<Ty> = body.exprs.iter().map(|e| l.tys.subst(e.ty, &subst)).collect();
        let local_tys: Vec<Ty> = body.locals.iter().map(|x| l.tys.subst(x.ty, &subst)).collect();
        let ret_ty = l.tys.subst(def.ret, &subst);
        let ret = l.mty(shim.ret.unwrap_or(ret_ty));
        let path = l.package_path(package, def.span.file);
        let package = path.as_slice();
        // A parent-construction function shares its class's name in messages, not its symbol.
        let base = if l.hir.parent_inits.values().chain(l.hir.trait_inits.values()).any(|(f, _)| *f == id) {
            format!("{}$parts", def.name)
        } else {
            def.name.clone()
        };
        let (name, symbol) = if let Some(test) = l.hir.test_name(id) {
            (format!("test \"{test}\""), mangle(package, &def.name))
        } else if targs.is_empty() {
            (def.name.clone(), mangle(package, &base))
        } else {
            let shown: Vec<String> = targs.iter().map(|t| l.show(*t)).collect();
            let name = format!("{}<{}>", def.name, shown.join(", "));
            let plain: String = shown.join("_").chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
            (name, mangle(package, &format!("{base}$${plain}")))
        };
        let symbol = {
            let users = l.symbols.entry(symbol.clone()).or_default();
            let k = users.iter().position(|(f, t)| *f == id && t.as_slice() == targs).unwrap_or_else(|| {
                users.push((id, targs.to_vec()));
                users.len() - 1
            });
            let symbol = if k == 0 { symbol } else { format!("{symbol}${k}") };
            match (shim.recv, shim.ret.is_some()) {
                (false, false) if shim.quiet => format!("{symbol}$quiet"),
                (false, false) if shim.given => format!("{symbol}$given"),
                (false, false) if shim.lent => format!("{symbol}$lent"),
                (false, false) => symbol,
                (true, false) => format!("{symbol}$boxed"),
                (false, true) => format!("{symbol}$dyn"),
                (true, true) => format!("{symbol}$boxed$dyn"),
            }
        };
        let func = Function {
            name,
            symbol,
            locals: Vec::new(),
            params: Vec::new(),
            ret,
            ret_local: None,
            blocks: vec![Block::default()],
            loc: l.loc(def.span),
            vars: Vec::new(),
            abi: crate::Abi::Dovy,
            exn: None,
            ret_refs: Vec::new(),
            local_refs: Default::default(),
            by_ref: Default::default(),
            given: Vec::new(),
            optimize: l.hir.has_builtin(hir::Annotated::Func(id), "Optimize"),
            inline: l.inline_hint(id),
            hot: l.hir.has_builtin(hir::Annotated::Func(id), "Hot"),
            marks: {
                let marks = l.marks_of(id);
                let locked = l.locked_of(id, &subst).or(marks.object);
                crate::effects::Marks { both: l.both_of(id, &subst), locked, ends: l.moves_of(id, &subst), ..marks }
            },
            fields: Default::default(),
            vcalls: Default::default(),
            field_at: Default::default(),
            list_blocks: Default::default(),
            list_elems: Default::default(),
            elem_ranges: Default::default(),
            idiom: None,
        };
        let mut f = FnLower {
            l,
            body,
            func,
            cur: BlockId(0),
            locals: Vec::new(),
            self_by_ref,
            loops: Vec::new(),
            owned: Vec::new(),
            pins: HashSet::new(),
            temp_scopes: Vec::new(),
            scopes: vec![Vec::new()],
            temps: HashSet::new(),
            loc: Loc::default(),
            subst,
            expr_tys,
            local_tys,
            ret_ty,
            ret_dyn: None,
            owner: id,
            targs: targs.to_vec(),
            params: body.params.clone(),
            cells: body.locals.iter().map(|x| x.boxed).collect(),
            borrowed: Vec::new(),
            written: None,
            last_writes: Vec::new(),
            deciding: None,
            doubted: false,
            literals: HashSet::new(),
            origins: Vec::new(),
            lent: Vec::new(),
            reading: false,
            holding: None,
            own_lists: Default::default(),
            cell_locals: HashSet::new(),
            handlers: Default::default(),
            in_handler: false,
            uses: HashMap::new(),
            rooms: HashMap::new(),
            forced_unwind: None,
            stage_by_stage: Vec::new(),
            computed_again: Vec::new(),
            viewed: None,
            reached: HashMap::new(),
            changed_rows: None,
            walk_steps: HashSet::new(),
            elem_ranges: None,
            ranges: None,
            alone: Vec::new(),
            alone_before: Vec::new(),
            nested: false,
            trusted: Vec::new(),
            list_counts: HashMap::new(),
            texts: HashSet::new(),
            text_data: HashMap::new(),
            in_place: Vec::new(),
            proven: Vec::new(),
            loop_lets: Vec::new(),
            through: Vec::new(),
            skip_last: None,
            wrap: false,
            in_range: false,
            counters: HashSet::new(),
            quiet: false,
            lent_result: false,
            asks_lent: false,
            dropped: None,
            unread: None,
            growing: None,
            read_only: None,
            grow: false,
            framed: None,
            called: HashSet::new(),
        };
        f.loc = f.func.loc;
        if def.span.file == f.l.hir.prelude_file && def.name.rsplit('.').next() == Some("dotAccumulate") {
            f.func.idiom = Some(crate::Idiom::DotAccumulate);
        }
        let lambda_of = closure::lambda_of_locals(body);
        f.make_locals(|i| lambda_of[i].is_none());
        f.know_locals();
        f.func.params = body.params.iter().filter_map(|p| f.locals[p.0 as usize]).collect();
        if let Some(t) = ret {
            let r = f.new_local(t);
            f.func.ret_local = Some(r);
            let rt = shim.ret.unwrap_or(f.ret_ty);
            if shim.quiet {
                // Null comes back: no reference for the caller to give up.
                f.quiet = true;
            } else if shim.lent {
                f.lent_result = true;
            } else {
                f.func.ret_refs = f.l.refs_of(rt);
                f.note_refs(r, rt);
            }
        }
        f.ret_dyn = shim.ret;
        if shim.recv
            && let Some(&recv) = f.func.params.first()
        {
            // The receiver is read from the box whose address is given.
            let mty = f.func.locals[recv.0 as usize];
            let addr = f.new_local(MTy::Ptr);
            f.func.params[0] = addr;
            let from = Place { base: Base::Deref(addr), offset: 0, ty: mty };
            f.assign(Place::local(recv, mty), Rvalue::Use(Operand::Copy(from)));
        }
        if let Some(&init) = f.l.hir.lazy_lets.get(&id) {
            f.lazy_getter(init);
        } else if let Some(root) = body.root
            && is_intrinsic(body, root)
        {
            if shim.given {
                let given = f.l.given(id, targs);
                f.own_given(&given);
            }
            match def.kind {
                FuncKind::Trait { trait_, .. } if Some(trait_) == f.l.hir.hash_trait => f.hash_intrinsic(),
                FuncKind::Trait { trait_, .. } if Some(trait_) == f.l.hir.show_trait => f.show_intrinsic(),
                FuncKind::Trait { trait_, .. } if Some(trait_) == f.l.hir.ord_trait => f.compare_intrinsic(),
                FuncKind::Free if def.name == "__sleepFor" => f.sleep_intrinsic(),
                FuncKind::Free if def.name == "runCaught" => f.run_caught_intrinsic(),
                FuncKind::Free if def.name == "raise" => f.raise_intrinsic(),
                FuncKind::Free if def.name == "readLine" => f.read_line_intrinsic(),
                FuncKind::Free if matches!(def.name.as_str(), "__fs" | "__fsNow") => f.fs_intrinsic(),
                FuncKind::Free if def.name == "__errorTrace" => f.err_trace_intrinsic(),
                FuncKind::Free if matches!(def.name.as_str(), "__argAt" | "__printError") => {
                    f.string_intrinsic(&def.name)
                }
                FuncKind::Free if let Some(rt) = unwind::runtime_intrinsic(&def.name) => f.call_intrinsic(rt),
                FuncKind::Method { adt, .. } if f.l.hir.eq_methods.get(&adt).is_some_and(|m| m.0 == id) => {
                    f.class_eq_intrinsic()
                }
                FuncKind::Method { adt, .. } if f.l.hir.eq_methods.get(&adt).is_some_and(|m| m.1 == id) => {
                    f.class_hash_intrinsic()
                }
                FuncKind::Method { adt, .. } if Some(adt) == f.l.hir.failure => f.failure_intrinsic(&def.name),
                FuncKind::Method { adt, .. } if [f.l.hir.ptr, f.l.hir.cstr, f.l.hir.cfn].contains(&Some(adt)) => {
                    f.ptr_intrinsic(&def.name)
                }
                FuncKind::Method { adt, .. } | FuncKind::Static { adt } if Some(adt) == f.l.hir.array => {
                    f.array_intrinsic(&def.name)
                }
                FuncKind::Method { adt, .. } | FuncKind::Static { adt }
                    if Some(adt) == f.l.hir.simd || Some(adt) == f.l.hir.mask =>
                {
                    f.simd_intrinsic(&def.name, Some(adt) == f.l.hir.mask)
                }
                FuncKind::Free if def.name == "__hex" => f.hex_intrinsic(),
                FuncKind::Free if def.name == "__sameType" => f.same_type_intrinsic(),
                FuncKind::Free if def.name == "__shareable" => f.shareable_intrinsic(),
                FuncKind::Free if ["__mayClose", "__counted"].contains(&def.name.as_str()) => {
                    f.type_intrinsic(&def.name)
                }
                FuncKind::Free if def.name == "__as" => f.as_intrinsic(),
                FuncKind::Free if def.name == "__typeKey" => f.type_key_intrinsic(),
                FuncKind::Free | FuncKind::Extension { .. }
                    if matches!(
                        def.name.as_str(),
                        "String.__byte"
                            | "String.__slice"
                            | "String.__find"
                            | "String.__count"
                            | "String.__hasAt"
                            | "String.__asciiState"
                            | "String.__asciiCased"
                            | "__string"
                            | "__parseFloat"
                    ) =>
                {
                    f.text_intrinsic(&def.name)
                }
                FuncKind::Extension { .. } if def.name.rsplit('.').next() == Some("sqrt") => f.sqrt_intrinsic(),
                FuncKind::Extension { .. }
                    if matches!(def.name.rsplit('.').next(), Some("wrappingAdd" | "wrappingSub" | "wrappingMul")) =>
                {
                    f.wrapping_intrinsic(&def.name)
                }
                FuncKind::Free
                    if matches!(def.name.as_str(), "__f64Bits" | "__f64FromBits" | "__f32Bits" | "__f32FromBits") =>
                {
                    f.bits_intrinsic(&def.name)
                }
                _ => f.intrinsic(&def.name),
            }
        } else if let FuncKind::Trait { trait_, index } = def.kind
            && let Some((slot, key)) = f.forward_slot(trait_, index)
        {
            // A member made for a trait object `Self`: what a trait object
            // of a trait extending it is called through when it is passed
            // as this trait (chapter 5.2). A default too, which the object's
            // own type may replace.
            let g = f.l.hir.trait_def(trait_).generics.len();
            let counts = !shim.lent && f.l.lent_slot(id, &targs[..g]).is_some();
            f.forward_to_table(slot, key, counts);
        } else if let Some(root) = body.root {
            if shim.given {
                let given = f.l.given(id, targs);
                f.hold_given(&given);
            }
            f.poll();
            f.start_ownership();
            f.count_lists();
            f.texts = f.looped_texts();
            for p in f.params.clone() {
                f.start_text(p);
            }
            f.counters = f.bounded_counters();
            f.close_once();
            if f.func.ret_local.is_none() && !f.lent_result {
                f.unread(root);
            }
            let v = if f.lent_result { f.borrow_value(root) } else { f.expr(root) };
            // The implicit return stops at the end of the body.
            f.loc = f.l.end_loc(f.body.expr(root).span);
            f.store_ret(v);
            f.unwind(0, 0);
            f.term(Terminator::Return);
            if let FuncKind::Method { adt, .. } = def.kind
                && !f.l.hir.unlocked.contains(&f.owner)
            {
                f.hold_lock(adt);
            }
        }
        f.settle_sums();
        f.func
    }

    /// The slot of member `index` of `trait_` in the table of the trait
    /// object type this instance has as `Self`, and that type's key.
    fn forward_slot(&mut self, trait_: hir::TraitId, index: usize) -> Option<(usize, u32)> {
        let g = self.l.hir.trait_def(trait_).generics.len();
        let this = *self.targs.get(g)?;
        let Ty::Dyn(key) = this else { return None };
        let tr = self.l.tys.dyn_of(this)?.clone();
        let mut at = 0;
        let tys = &mut self.l.tys;
        for t in hir::Hir::supers_in(&self.l.hir.traits, &tr, None, &mut |t, sb| tys.subst(t, sb)) {
            if t.trait_ == trait_ {
                return Some((at + index, key.0));
            }
            at += self.l.hir.trait_def(t.trait_).members.len();
        }
        None
    }

    /// The body that calls slot `slot` of the receiver's table with the
    /// same arguments, and returns what it returns.
    /// `counts`: the entry counts no reference for what it gives
    /// ([`Lower::lent_slot`]), and this function is called for a result
    /// that owns one.
    fn forward_to_table(&mut self, slot: usize, key: u32, counts: bool) {
        let p = self.l.program.ptr_bytes;
        let params = self.func.params.clone();
        let Some(&recv) = params.first() else {
            self.term(Terminator::Unreachable);
            return;
        };
        let layout = self.l.dyn_layout();
        let fat = match self.func.locals[recv.0 as usize] {
            MTy::Ptr => Place { base: Base::Deref(recv), offset: 0, ty: MTy::Agg(layout) },
            m => Place::local(recv, m),
        };
        let table = self.temp(MTy::Ptr);
        self.assign(table, Rvalue::Use(Operand::Copy(fat.field(p, MTy::Ptr))));
        let Base::Local(t) = table.base else { unreachable!() };
        self.func.vcalls.insert(t, key);
        let callee = Place { base: Base::Deref(t), offset: p * (VTABLE_HEADER_WORDS + slot as u32), ty: MTy::Ptr };
        self.know(callee, FnMarks::default(), What::Trait(key));
        let mut args = vec![Operand::Copy(fat.field(0, MTy::Ptr))];
        for &q in &params[1..] {
            let m = self.func.locals[q.0 as usize];
            args.push(if m.is_agg() { Operand::Addr(Place::local(q, m)) } else { Operand::Copy(Place::local(q, m)) });
        }
        let dest = self.func.ret_local.map(|r| Place::local(r, self.func.locals[r.0 as usize]));
        self.push(Stmt::Call { dest, callee: Callee::Indirect(callee), args });
        if counts && let Some(d) = dest {
            self.retain(Val::Op(Operand::Copy(d)), self.ret_ty);
        }
        self.term(Terminator::Return);
    }

    /// Give a local to each variable of the body `keep` selects. A `var`
    /// a lambda captures gets a local holding the address of its cell.
    fn make_locals(&mut self, keep: impl Fn(usize) -> bool) {
        let body = self.body;
        for (i, local) in body.locals.iter().enumerate() {
            if !keep(i) {
                self.locals.push(None);
                continue;
            }
            let lty = self.local_tys[i];
            let by_ref = self.by_ref(hir::LocalId(i as u32));
            let ty = if by_ref { Some(MTy::Ptr) } else { self.l.mty(lty) };
            let ty = if self.cells[i] { Some(MTy::Ptr) } else { ty };
            let id = ty.map(|t| self.new_local(t));
            self.locals.push(id);
            if let Some(id) = id {
                if self.cells[i] {
                    self.func.local_refs.insert(id, crate::RcKind::Strong);
                } else if by_ref {
                    let refs = self.l.refs_of(lty);
                    self.func.by_ref.insert(id, refs);
                } else {
                    self.note_refs(id, lty);
                }
            }
            // Compiler temporaries have names such as `<temp>`.
            if let Some(id) = id
                && !local.name.starts_with('<')
                && !self.cells[i]
                && let Some(dty) = self.l.dbg_ty(lty)
            {
                self.func.vars.push(Var {
                    name: local.name.clone(),
                    local: id,
                    ty: dty,
                    param: self.params.contains(&hir::LocalId(i as u32)),
                    by_ref,
                });
            }
        }
    }

    /// Whether the variable `l` holds the address of the caller's storage:
    /// `self` in a `mut fun` on a value, or an `inout` parameter.
    pub(crate) fn by_ref(&self, l: hir::LocalId) -> bool {
        let def = self.body.local(l);
        def.inout || (def.is_self && self.self_by_ref) || self.viewed == Some(l)
    }

    /// Where the variable `l` lives: its local, or the cell or caller's
    /// value its local points to.
    fn var_place(&mut self, l: hir::LocalId) -> Option<Place> {
        let local = self.locals[l.0 as usize]?;
        let i = l.0 as usize;
        if self.cells[i] || self.by_ref(l) {
            let mty = self.l.mty(self.local_tys[i])?;
            let offset = if self.cells[i] { OBJECT_HEADER } else { 0 };
            return Some(Place { base: Base::Deref(local), offset, ty: mty });
        }
        Some(Place::local(local, self.func.locals[local.0 as usize]))
    }

    // ------------------------------------------------------------ building

    fn new_local(&mut self, ty: MTy) -> LocalId {
        self.func.locals.push(ty);
        LocalId(self.func.locals.len() as u32 - 1)
    }

    /// Record that the scalar local `l` holds a counted reference when it
    /// holds a `ty` (see [`Function::local_refs`]).
    pub(super) fn note_refs(&mut self, l: LocalId, ty: Ty) {
        if self.func.locals[l.0 as usize].is_agg() {
            return;
        }
        if let [r] = self.l.refs_of(ty).as_slice()
            && r.offset == 0
            && r.guards.is_empty()
        {
            self.func.local_refs.insert(l, r.kind);
        }
    }

    fn temp(&mut self, ty: MTy) -> Place {
        let l = self.new_local(ty);
        self.temps.insert(l);
        Place::local(l, ty)
    }

    fn new_block(&mut self) -> BlockId {
        self.func.blocks.push(Block::default());
        BlockId(self.func.blocks.len() as u32 - 1)
    }

    fn switch(&mut self, b: BlockId) {
        self.cur = b;
    }

    fn push(&mut self, s: Stmt) {
        let loc = self.loc;
        let unwind = match self.forced_unwind {
            Some(b) if unwind::may_raise(&s) => Some(b),
            _ if unwind::may_raise(&s) => self.handler(),
            _ => None,
        };
        self.func.blocks[self.cur.0 as usize].stmts.push(Statement { kind: s, loc, unwind });
    }

    /// End the current block. Code after this goes to a new block that
    /// nothing jumps to.
    fn term(&mut self, t: Terminator) {
        self.set_term(t);
        let dead = self.new_block();
        self.switch(dead);
    }

    /// End the current block, continuing in `next`.
    fn term_to(&mut self, t: Terminator, next: BlockId) {
        self.set_term(t);
        self.switch(next);
    }

    fn set_term(&mut self, t: Terminator) {
        let unwind = if matches!(t, Terminator::Fail { .. } | Terminator::Trap { .. }) {
            self.forced_unwind.or_else(|| self.handler())
        } else {
            None
        };
        let block = &mut self.func.blocks[self.cur.0 as usize];
        block.term = t;
        block.term_loc = self.loc;
        block.unwind = unwind;
    }

    fn site(&mut self, e: ExprId) -> Site {
        let loc = self.l.loc(self.body.expr(e).span);
        let text = format!("{}:{}", self.l.program.files[loc.file as usize].display, loc.line);
        self.l.program.add_data(text.into_bytes())
    }

    fn ty(&self, e: ExprId) -> Ty {
        self.expr_tys[e.0 as usize]
    }

    fn assign(&mut self, dst: Place, rv: Rvalue) {
        if half::on_half(&rv) {
            return self.assign_half(dst, rv);
        }
        self.push(Stmt::Assign(dst, rv));
    }

    /// Compute `rv` into a new scalar temporary.
    fn compute(&mut self, ty: MTy, rv: Rvalue) -> Operand {
        let t = self.temp(ty);
        self.assign(t, rv);
        Operand::Copy(t)
    }

    /// Whether the function being lowered is of the package `name`.
    fn in_package(&self, name: &str) -> bool {
        let file = self.l.hir.func(self.owner).span.file;
        self.l.hir.file_packages.get(file).is_some_and(|p| p == name)
    }

    /// The address of the block at `p`, as the program may see it. In a
    /// program built for a recorded run it is an input when it `named` an
    /// object: a replay gives the recorded one (33.4).
    fn identity(&mut self, p: Operand, named: bool) -> Operand {
        if !named || !crate::recorded_build() {
            return self.compute(MTy::I64, Rvalue::Use(p));
        }
        let out = self.temp(MTy::I64);
        self.push(Stmt::Call { dest: Some(out), callee: Callee::Runtime(RuntimeFn::Identity), args: vec![p] });
        Operand::Copy(out)
    }

    fn store(&mut self, dst: Place, v: Val) {
        match v {
            Val::None => {}
            Val::Op(o) => self.assign(dst, Rvalue::Use(o)),
            Val::Mem(src) => {
                if src != dst {
                    self.push(Stmt::Copy { dst, src });
                }
            }
        }
    }

    fn op(&mut self, v: Val, ty: MTy) -> Operand {
        match v {
            Val::Op(o) => o,
            // Unreachable code: any value will do.
            Val::None => Operand::Const(match ty {
                MTy::F32 => Const::F32(0.0),
                MTy::F64 => Const::F64(0.0),
                t => Const::Int(0, t),
            }),
            Val::Mem(p) => panic!("aggregate {p} used as a scalar"),
        }
    }

    fn mem(&mut self, v: Val, ty: MTy) -> Place {
        match v {
            Val::Mem(p) => p,
            Val::None => self.temp(ty),
            Val::Op(o) => panic!("scalar {o} used as an aggregate"),
        }
    }

    fn int(&self, v: i64, ty: MTy) -> Operand {
        Operand::Const(Const::Int(v, ty))
    }

    // --------------------------------------------------------------- order

    /// Whether evaluating `e` can change a variable or a field.
    fn may_write(&mut self, e: ExprId) -> bool {
        let body = self.body;
        match &body.expr(e).kind {
            // A size parameter `N` is a constant of the instance.
            ExprKind::Lit(_) | ExprKind::Local(_) | ExprKind::Lambda { .. } | ExprKind::SizeParam(_) => false,
            ExprKind::Field { base, .. } => self.may_write(*base),
            ExprKind::Unary(_, a) | ExprKind::Lift(a) | ExprKind::NonNull(a) | ExprKind::Upcast(a) => {
                self.may_write(*a)
            }
            ExprKind::IsNull { value, .. } => self.may_write(*value),
            ExprKind::Variant { fields, .. } => fields.iter().any(|(_, e)| self.may_write(*e)),
            ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) => self.may_write(*a) || self.may_write(*b),
            ExprKind::Interp(parts) => {
                parts.iter().any(|p| matches!(p, hir::InterpPart::Expr(e) if self.may_write_shown(*e)))
            }
            ExprKind::Builtin(hir::Builtin::Convert | hir::Builtin::ByteCount | hir::Builtin::CharCount, a) => {
                a.iter().any(|e| self.may_write(*e))
            }
            // `if big { -size } else { size }`, a number either way.
            ExprKind::If { cond, then, els: Some(els) } => {
                let ty = self.ty(e);
                self.l.managed(ty) || self.may_write(*cond) || self.may_write(*then) || self.may_write(*els)
            }
            ExprKind::Block { stmts, tail: Some(x) } if stmts.is_empty() => self.may_write(*x),
            // A call of a `closed` function, such as a getter or a method
            // that only computes, changes no variable of the caller.
            ExprKind::Call { func, receiver, args, targs, .. } => {
                let def = self.l.hir.func(*func);
                if matches!(def.kind, FuncKind::Ctor { .. } | FuncKind::Method { mutates: true, .. })
                    || def.params.iter().any(|p| p.inout)
                    || self.body.direct.contains(&e)
                {
                    return true;
                }
                if receiver.is_some_and(|r| self.may_write(r)) || args.iter().any(|(_, a)| self.may_write(*a)) {
                    return true;
                }
                let targs: Vec<Ty> = targs.iter().map(|t| self.l.tys.subst(*t, &self.subst)).collect();
                !self.l.closed(*func, &targs)
            }
            _ => true,
        }
    }

    /// Whether evaluating `e` and making its text can.
    fn may_write_shown(&mut self, e: ExprId) -> bool {
        let ty = self.ty(e);
        self.may_write(e) || !self.l.shows_quietly(ty, 0)
    }

    /// Whether what `access` calls with can, the call itself left out.
    fn args_write(&mut self, access: ExprId) -> bool {
        let body = self.body;
        match &body.expr(access).kind {
            ExprKind::Call { receiver, args, defaults, .. } => {
                !defaults.is_empty()
                    || receiver.is_some_and(|r| self.may_write(r))
                    || args.iter().any(|(_, a)| self.may_write(*a))
            }
            _ => self.may_write(access),
        }
    }

    /// Whether `v`, read from `e`, may be let go of by code that runs
    /// before `v` is used: nothing this function has keeps it. `locals`
    /// when that code may change variables of this function too.
    fn loose(&mut self, v: Val, e: ExprId, locals: bool) -> bool {
        let of_param = self.unchanging_local(e)
            && matches!(self.body.expr(e).kind, ExprKind::Local(l) if self.params.contains(&l) || self.lent.contains(&l));
        (in_heap(v) || (locals && !self.unchanging_local(e)))
            && !of_param
            && !self.lent_path(e)
            && self.fixed_element(e).is_none()
    }

    /// `v`, read from `e`, with a reference of its own until the end of the
    /// statement: one that [`crate::lent`] takes out again where nothing
    /// can let go of the object meanwhile.
    fn hold(&mut self, v: Val, e: ExprId) -> Val {
        let ty = self.ty(e);
        if !self.l.managed(ty) {
            return self.snapshot(v);
        }
        let Some(p) = rc::place_of(v) else { return v };
        if self.literal(v) || self.owned.iter().any(|(q, _)| *q == p) {
            return v;
        }
        let object = self.l.is_class(ty) || self.l.niche(ty);
        if p.ty != MTy::Ptr || !object || self.l.hir.shareable_with(&mut self.l.tys, ty) {
            return self.pin(v, ty);
        }
        let v = self.snapshot(v);
        if let Val::Op(Operand::Copy(Place { base: Base::Local(l), .. })) = v {
            self.func.marks.peeked.push(l);
        }
        self.note_origin(v, e);
        self.retain(v, ty);
        self.own(v, ty)
    }

    /// A local that holds the pointer `obj`: the one that [`Self::hold`]
    /// counted, which a copy would not name as the one that is counted.
    fn object_local(&mut self, obj: Operand) -> LocalId {
        if let Operand::Copy(Place { base: Base::Local(l), offset: 0, .. }) = obj
            && self.func.marks.peeked.contains(&l)
        {
            return l;
        }
        let t = self.temp(MTy::Ptr);
        self.assign(t, Rvalue::Use(obj));
        let Base::Local(l) = t.base else { unreachable!() };
        l
    }

    /// [`Self::place`] for a use that comes after other code, or in it.
    fn held_place(&mut self, e: ExprId, holding: Option<bool>) -> Option<Place> {
        let outer = std::mem::replace(&mut self.holding, holding);
        let p = self.place(e);
        self.holding = outer;
        p
    }

    /// Evaluate in order. A value read from a variable is copied when a
    /// later expression could change the variable before it is used.
    fn eval_list(&mut self, exprs: &[ExprId]) -> Vec<Val> {
        self.eval_args(exprs, None)
    }

    /// Evaluate in order; a reference that a later expression could
    /// release gets a reference of its own. With `call`, the expressions
    /// are a call's arguments, borrowed for the call, which could release
    /// what is in the heap; `Some(true)` pins every reference, for a call
    /// that can change the caller's variable through `self`.
    fn eval_args(&mut self, exprs: &[ExprId], call: Option<bool>) -> Vec<Val> {
        self.eval_args_to(exprs, call, false, None)
    }

    /// The argument `e` of a call that changes its receiver or an `inout`
    /// argument: what else its value was computed from is released before
    /// the call, which would otherwise copy a collection that a method
    /// called in `e` still holds (chapter 25.5). An object made in `e` whose
    /// `close()` runs with it stays until the end of the statement.
    fn argument_apart(&mut self, e: ExprId) -> Val {
        self.open_temps();
        let v = self.expr(e);
        let start = self.temp_scopes.pop().expect("an open scope");
        let made: Vec<(Place, Ty)> = self.owned[start..].to_vec();
        let mut goes = Vec::new();
        for (p, ty) in made {
            let held = matches!(p.base, Base::Local(l) if self.pins.contains(&l));
            let quiet = held || {
                let ends = self.l.ends_of(ty);
                !ends.unknown && ends.calls.is_empty()
            };
            if quiet && rc::place_of(v) != Some(p) {
                goes.push(p);
            }
        }
        if goes.is_empty() {
            return v;
        }
        let ty = self.ty(e);
        let v = if self.l.managed(ty) { self.pin(v, ty) } else { self.snapshot(v) };
        for p in goes.into_iter().rev() {
            if let Some(i) = self.owned.iter().rposition(|(q, _)| *q == p) {
                let (p, ty) = self.owned.remove(i);
                self.release(at(p), ty);
            }
        }
        v
    }

    /// [`Self::eval_args`] for a call of a `closed` callee, which cannot
    /// replace what an argument borrowed from the heap points to.
    /// With `callee`, the function called: a field it cannot assign keeps
    /// what an argument read from it ([`Self::field_kept`]).
    fn eval_args_to(
        &mut self,
        exprs: &[ExprId],
        call: Option<bool>,
        closed: bool,
        callee: Option<(hir::FuncId, &[Ty])>,
    ) -> Vec<Val> {
        let mut out = Vec::with_capacity(exprs.len());
        for (i, &e) in exprs.iter().enumerate() {
            let kept = if call == Some(false) { self.kept_element(e, exprs) } else { None };
            // Nothing a closed callee runs lets go of an element.
            let peeked = kept.is_none() && closed && call == Some(false) && self.glances(e);
            let v = match kept {
                Some((r, index)) => self.lend_element(r, index, self.proved(e)).expect("elements take space"),
                None if peeked => self.glance(e).expect("elements take space"),
                // What a lambda in this frame reads stays as long as the call.
                None if call == Some(true) && !self.called.contains(&e) => self.argument_apart(e),
                None => self.expr(e),
            };
            // A `let` or a parameter nothing can reassign keeps its value
            // whatever the later expressions do.
            let later_writes = !self.unchanging_local(e) && exprs[i + 1..].iter().any(|&x| self.may_write(x));
            let ty = self.ty(e);
            let v = if self.l.managed(ty) {
                let in_heap = in_heap(v);
                // A parameter that nothing reassigns is the caller's to
                // keep alive until this function returns: lending it on
                // needs no reference of its own.
                // So is the variable of a loop over a list, kept alive by
                // the block the loop holds.
                let held = self.lent_path(e) || self.held_field(e, e, exprs);
                let kept_field =
                    !held && call == Some(false) && in_heap && callee.is_some_and(|c| self.field_kept(e, c));
                let lent = held
                    || kept_field
                    || (self.unchanging_local(e)
                        && matches!(self.body.expr(e).kind, ExprKind::Local(root)
                        if self.params.contains(&root) || self.lent.contains(&root)))
                    || self.fixed_element(e).is_some()
                    || self.called.contains(&e)
                    || kept.is_some()
                    || peeked;
                let pin = match call {
                    Some(all) => !lent && (all || (in_heap && !closed)),
                    None => false,
                };
                if later_writes && held {
                    self.snapshot(v)
                } else if pin || later_writes {
                    self.pin(v, ty)
                } else {
                    v
                }
            } else if later_writes {
                self.snapshot(v)
            } else {
                v
            };
            out.push(v);
        }
        out
    }

    /// Whether `e`, an argument of a call of `callee`, reads a `var` field
    /// of an object that lives until this function returns, and nothing
    /// the call runs assigns that field: the field keeps what the argument
    /// points to until the call returns, so lending it needs no reference
    /// of its own. No other fiber assigns it either: the class is not a
    /// `shared` one.
    fn field_kept(&mut self, e: ExprId, (f, targs): (hir::FuncId, &[Ty])) -> bool {
        let e = match self.body.expr(e).kind {
            ExprKind::Lift(x) if self.l.niche(self.ty(e)) => x,
            _ => e,
        };
        let ExprKind::Field { base, index } = self.body.expr(e).kind else { return false };
        let of = self.ty(base);
        let Some((adt, _)) = self.l.tys.adt_of(of) else { return false };
        let def = self.l.hir.adt(adt);
        if def.kind != hir::AdtKind::Class || def.shared || def.fields.get(index).is_none_or(|f| f.weak) {
            return false;
        }
        let lives = (self.unchanging_local(base)
            && matches!(self.body.expr(base).kind, ExprKind::Local(l) if self.params.contains(&l) || self.lent.contains(&l)))
            || self.lent_path(base);
        if !lives {
            return false;
        }
        let top = self.l.top_of(adt);
        self.l.written_in_call(f, targs).is_some_and(|w| !w.contains(&(top, index)))
    }

    /// Whether `e` reads a `let` field, on a path of such fields from a
    /// variable that nothing reassigns: the variable holds what is there
    /// until the call returns. None of `exprs` names it, `part` aside, the
    /// one that `e` is read for, so no reference of it goes with another.
    fn held_field(&mut self, e: ExprId, part: ExprId, exprs: &[ExprId]) -> bool {
        let mut root = e;
        while let ExprKind::Field { base: x, .. } | ExprKind::NonNull(x) = self.body.expr(root).kind {
            root = x;
        }
        let ExprKind::Local(root) = self.body.expr(root).kind else { return false };
        !matches!(self.body.expr(e).kind, ExprKind::Local(_))
            && !self.by_ref(root)
            && self.stays(e)
            && exprs.iter().all(|&x| x == part || hir::uses::only(self.l.hir, self.body, x, root, false, &|_, _| false))
    }

    /// Whether `r` is a variable of this function that no lambda captures
    /// and that none of `exprs` names.
    fn apart(&mut self, r: ExprId, exprs: &[ExprId]) -> bool {
        let ExprKind::Local(root) = self.body.expr(r).kind else { return false };
        let d = self.body.local(root);
        !(d.boxed || d.inout || d.is_self || self.cells[root.0 as usize])
            && exprs.iter().all(|&x| hir::uses::only(self.l.hir, self.body, x, root, false, &|_, _| false))
    }

    /// Whether `e` is `xs[i]` with `xs` a variable of this function that
    /// no lambda captures, `i` only computing, and no other argument of
    /// the call naming `xs`. The callee is given values only, so nothing
    /// it runs reaches `xs`: the list keeps the element until the call
    /// returns, and lending it needs no reference of its own. So it is with
    /// `xs` a field that never changes ([`Self::held_field`]).
    fn kept_element(&mut self, e: ExprId, exprs: &[ExprId]) -> Option<(ExprId, ExprId)> {
        let (r, index) = self.list_get(e)?;
        let elem = self.l.list_elem(self.ty(r))?;
        let ExprKind::Local(root) = self.body.expr(r).kind else {
            let kept = self.quiet_index(index) && self.l.managed(elem) && self.held_field(r, e, exprs);
            return kept.then_some((r, index));
        };
        let rd = self.body.local(root);
        if rd.boxed || rd.inout || rd.is_self || self.cells[root.0 as usize] || !self.quiet_index(index) {
            return None;
        }
        let alone =
            exprs.iter().all(|&x| x == e || hir::uses::only(self.l.hir, self.body, x, root, false, &|_, _| false));
        (alone && self.l.managed(elem)).then_some((r, index))
    }

    /// Whether `v`, the value of `e` in memory, is or is part of a variable
    /// of this function that nothing reassigns: it is there unchanged until
    /// a call that is given it returns, whatever the call changes.
    fn stays_put(&self, v: Val, mut e: ExprId) -> bool {
        while let ExprKind::Field { base, .. } = self.body.expr(e).kind {
            e = base;
        }
        matches!(v, Val::Mem(p) if matches!(p.base, Base::Local(_))) && self.unchanging_local(e)
    }

    fn snapshot(&mut self, v: Val) -> Val {
        match v {
            Val::Op(Operand::Copy(p)) if !self.is_temp(p) => {
                let t = self.temp(p.ty);
                self.assign(t, Rvalue::Use(Operand::Copy(p)));
                Val::Op(Operand::Copy(t))
            }
            Val::Mem(p) if !self.is_temp(p) => {
                let t = self.temp(p.ty);
                self.push(Stmt::Copy { dst: t, src: p });
                Val::Mem(t)
            }
            v => v,
        }
    }

    fn is_temp(&self, p: Place) -> bool {
        matches!(p.base, Base::Local(l) if self.temps.contains(&l))
    }

    // --------------------------------------------------------- expressions

    fn expr(&mut self, e: ExprId) -> Val {
        // A lanes loop over its list itself, unless a lambda captures the
        // list's variable, which could then change it from anywhere.
        if let Some(&(_, list, written)) = self.body.live_lanes.iter().find(|l| l.0 == e)
            && self.body.local(list).boxed
        {
            return self.expr(written);
        }
        if let Some(&(_, v)) = self.stage_by_stage.iter().find(|(x, _)| *x == e) {
            return v;
        }
        let outer = self.loc;
        self.loc = self.l.loc(self.body.expr(e).span);
        let v = self.expr_inner(e);
        if let Val::Mem(p) = v {
            self.know_value(p, self.ty(e));
        }
        if self.ty(e) == Ty::Never {
            self.term(Terminator::Unreachable);
            self.loc = outer;
            return Val::None;
        }
        self.loc = outer;
        self.note_origin(v, e);
        v
    }

    fn expr_inner(&mut self, e: ExprId) -> Val {
        let ty = self.ty(e);
        match &self.body.expr(e).kind {
            ExprKind::Lit(lit) => self.lit(lit, ty),
            ExprKind::SizeParam(p) => match self.l.tys.subst(Ty::Param(*p), &self.subst) {
                Ty::Size(n) => Val::Op(self.int(i64::from(n), MTy::I64)),
                t => unreachable!("a size parameter given `{t:?}`"),
            },
            ExprKind::CallC { callee, args } => self.c_pointer_call(*callee, args),
            ExprKind::CCallback(f) => {
                let addr = if self.l.hir.foreign.contains(f) {
                    Const::ForeignAddr(self.l.foreign_id(*f))
                } else {
                    Const::FuncAddr(self.l.callback(*f))
                };
                Val::Op(self.compute(MTy::Ptr, Rvalue::Use(Operand::Const(addr))))
            }
            ExprKind::Field { base, index } if self.l.is_weak(self.ty(*base), *index) => {
                // A weak reference reads as a strong one, or null.
                let Some(p) = self.place(e) else { return Val::None };
                let out = self.temp(MTy::Ptr);
                self.push(Stmt::Call {
                    dest: Some(out),
                    callee: Callee::Runtime(RuntimeFn::WeakLoad),
                    args: vec![Operand::Copy(p)],
                });
                self.own(Val::Op(Operand::Copy(out)), ty)
            }
            ExprKind::Local(_) | ExprKind::Field { .. } => match self.read_place(e) {
                Some(p) if p.ty.is_agg() => Val::Mem(p),
                Some(p) => Val::Op(Operand::Copy(p)),
                None => Val::None,
            },
            ExprKind::Call { func, args, .. } if self.l.hir.foreign.contains(func) => {
                self.foreign_call(*func, args, ty)
            }
            ExprKind::Call { .. } if self.known_count(e).is_some() => Val::Op(self.known_count(e).unwrap()),
            ExprKind::Call { .. } if let Some(v) = self.constant_list(e, ty) => v,
            ExprKind::Call { .. } if let Some(v) = self.read_text(e) => v,
            ExprKind::Call { .. } if let Some(v) = self.proven_access(e) => v,
            ExprKind::Call { .. } if let Some(v) = self.carried_least(e, ty) => v,
            ExprKind::Call { .. }
                if self.wrap
                    && let Some(v) = self.small_call(e) =>
            {
                v
            }
            ExprKind::Call { .. } if let Some(v) = self.known_shuffle(e) => v,
            ExprKind::Call { .. } if let Some(v) = self.known_lane(e) => v,
            ExprKind::Call { .. } if let Some(v) = self.set_in_place(e) => v,
            ExprKind::Call { .. } if let Some(v) = self.load_in_place(e) => v,
            ExprKind::Call { .. } if let Some(v) = self.swap_in_place(e) => v,
            ExprKind::Call { .. } if let Some(v) = self.array_in_place(e) => v,
            ExprKind::Call { receiver: Some(r), args, .. } if self.known_get(e).is_some() => {
                // `xs[i]` on a list parameter whose count was read at entry:
                // checked against that count, then read in place.
                let n = self.known_get(e).unwrap();
                let (r, idx) = (*r, args[0].1);
                let block = match self.body.expr(r).kind {
                    ExprKind::Local(y) => self.in_place_block(y),
                    _ => None,
                };
                let list = match block {
                    Some(b) => b,
                    None => {
                        let list = self.expr(r);
                        self.op(list, MTy::Ptr)
                    }
                };
                let index = self.expr(idx);
                let index = self.op(index, MTy::I64);
                if !self.proved(e) {
                    self.check_index_against(n, index);
                }
                let elem = self.l.list_elem(self.ty(r)).expect("a list");
                match self.elem_place(list, index, elem) {
                    Some(place) => self.take(at(place), elem),
                    None => Val::None,
                }
            }
            ExprKind::Call { .. } if let Some(v) = self.level_get(e) => v,
            ExprKind::Call { .. } if let Some(v) = self.alone_set(e) => v,
            ExprKind::Call { .. } if self.fixed_element(e).is_some() => self.get_in_place(e).unwrap_or(Val::None),
            ExprKind::Call { .. } if self.row_element(e) => self.get_in_row(e).unwrap_or(Val::None),
            ExprKind::Call { .. } if let Some(r) = self.row_count(e) => self.count_in_row(r).unwrap_or(Val::None),
            ExprKind::Call { func, receiver, args, defaults, targs } => {
                if let Some(v) = self.fused(e) {
                    return v;
                }
                if let Some(v) = self.seq_fused(e) {
                    return v;
                }
                if let Some((update, change)) = self.update_lambda(e) {
                    self.give_lambda_locals(change);
                    self.open_scope();
                    self.open_temps();
                    self.move_update(&update);
                    self.close_temps();
                    return self.close_scope(Val::None, ty);
                }
                let targs: Vec<Ty> = targs.iter().map(|t| self.l.tys.subst(*t, &self.subst)).collect();
                // `super.m()` runs exactly the member it names.
                let direct = self.body.direct.contains(&e);
                let func = if self.proved(e) { self.without_check(*func) } else { self.update_alone(*func, args) };
                let func = self.list_alone(func, *receiver);
                self.call_with(func, targs, *receiver, args, defaults, ty, direct)
            }
            ExprKind::New { adt, fields } => self.new_instance(*adt, ty, fields),
            ExprKind::Variant { adt, variant, fields } => self.variant(e, *adt, ty, *variant, fields),
            ExprKind::Match { scrutinee, arms } => {
                let ty = if self.is_unread(e) { Ty::Unit } else { ty };
                self.match_expr(ty, *scrutinee, arms)
            }
            ExprKind::Lift(x) => {
                let v = self.expr(*x);
                self.wrap(v, ty)
            }
            ExprKind::ToDyn(x) => self.box_dyn(*x, ty),
            // The same reference: a subclass keeps its superclass's layout.
            ExprKind::Upcast(x) => self.expr(*x),
            // The prelude may name a type parameter in the target.
            ExprKind::TypeTest { value, target, negated } => {
                let target = self.l.tys.subst(*target, &self.subst);
                self.lower_type_test(*value, target, *negated)
            }
            ExprKind::Downcast(x) => {
                let (from, v) = (self.ty(*x), self.expr(*x));
                self.downcast(v, from, ty)
            }
            ExprKind::Cast { value, target, optional } => {
                let target = self.l.tys.subst(*target, &self.subst);
                self.cast(e, *value, target, *optional)
            }
            ExprKind::Matches { value, pat } => self.matches(*value, *pat),
            ExprKind::Lambda { captures, .. } => self.make_closure(e, captures, ty),
            ExprKind::Async(f) => self.start_task(*f, ty),
            ExprKind::Await(t) => self.await_task(*t, ty),
            ExprKind::CallValue { callee, args } => self.call_value(*callee, args, ty),
            ExprKind::NonNull(x) => {
                let v = self.expr(*x);
                self.payload(v, self.ty(*x))
            }
            ExprKind::IsNull { value, negated } => {
                let vt = self.ty(*value);
                let v = match self.peek(*value) {
                    Some(v) => v,
                    None if self.glances(*value) => self.glance(*value).expect("elements take space"),
                    None => self.expr(*value),
                };
                if vt == Ty::Null {
                    return Val::Op(self.int(i64::from(!*negated), MTy::I8));
                }
                let some = self.some_flag(v, vt);
                if *negated {
                    return Val::Op(some);
                }
                let site = self.l.program.add_data(Vec::new());
                let one = self.int(1, MTy::I8);
                Val::Op(
                    self.compute(
                        MTy::I8,
                        Rvalue::Bin(BinOp::Xor, Num::Int { bits: 8, signed: false }, some, one, site),
                    ),
                )
            }
            ExprKind::Elvis { value, default } => self.elvis(ty, *value, *default),
            ExprKind::Try(x) => self.try_expr(*x),
            ExprKind::SafeAccess { base, tmp, access } => self.safe_access(ty, *base, *tmp, *access),
            ExprKind::Builtin(b, args) => self.builtin(e, *b, args),
            ExprKind::Unary(op, a) => self.unary(e, *op, *a),
            ExprKind::Binary(op, a, b) => {
                let vals = match self.texts_in_place(*op, *a, *b) {
                    Some(lent) => lent,
                    None => self.eval_list(&[*a, *b]),
                };
                let operand_ty = self.ty(*a);
                let site = self.site_of(e, e);
                self.grow = self.growing == Some(e);
                let r = self.binary(site, *op, operand_ty, vals[0], vals[1]);
                self.grow = false;
                r
            }
            ExprKind::Logic(op, a, b) => self.logic(*op, *a, *b),
            ExprKind::Block { .. } if let Some((var, list, body)) = self.list_iteration(e) => {
                self.for_each(var, list, body);
                Val::None
            }
            ExprKind::Block { stmts, tail } if let Some(stepped) = self.stepped(stmts, *tail) => {
                self.stepped_loop(&stepped);
                Val::None
            }
            ExprKind::Block { stmts, tail } => {
                let unread = self.is_unread(e);
                self.open_scope();
                let stmts = if self.skip_last == Some(e) { &stmts[..stmts.len() - 1] } else { &stmts[..] };
                let mut left = stmts;
                while let Some(s) = left.first() {
                    let done = if self.swaps(left) {
                        left[..3].iter().for_each(|s| self.swap_step(s));
                        3
                    } else if let Some((update, n)) = self.update_steps(left) {
                        self.open_temps();
                        self.move_update(&update);
                        self.close_temps();
                        n
                    } else if let Some(change) = self.element_change(left, *tail) {
                        self.open_temps();
                        self.change_element(&change);
                        self.close_temps();
                        change.count()
                    } else {
                        self.stmt(s);
                        1
                    };
                    left = &left[done..];
                }
                let (v, ty) = match tail {
                    Some(t) if unread => {
                        self.unread(*t);
                        self.expr(*t);
                        (Val::None, Ty::Unit)
                    }
                    Some(t) => (self.expr(*t), ty),
                    None => (Val::None, ty),
                };
                if self.body.root == Some(e) && self.is_entry() {
                    // What is left of the program is the release of
                    // `main`'s variables.
                    self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::MainEnd), args: Vec::new() });
                }
                self.close_scope(v, ty)
            }
            ExprKind::If { cond, then, els } => {
                let ty = if self.is_unread(e) { Ty::Unit } else { ty };
                self.if_expr(ty, *cond, *then, *els)
            }
            ExprKind::While { cond, body } => {
                if self.always(*cond, false) {
                    // No turn is ever made.
                } else {
                    let rooms = self.open_rooms(*body);
                    if let Some(plan) = self.small_loop(*cond, *body) {
                        self.small_while(&plan, *cond, *body);
                    } else if let Some(counted) = self.counted_while(*cond, *body) {
                        self.counted_loop(&counted, *cond, *body);
                    } else {
                        self.plain_while(*cond, *body);
                    }
                    if rooms {
                        self.close_rooms();
                    }
                }
                Val::None
            }
            ExprKind::ListLit(elems) if self.l.array_of(ty).is_some() => {
                let adt = self.l.hir.array.expect("an array");
                self.new_instance(adt, ty, elems)
            }
            ExprKind::ListLit(elems) => {
                match self.read_only_list(e).then(|| self.fixed_list(self.body, elems, ty)).flatten() {
                    Some(v) => v,
                    None => self.list_lit(elems, ty),
                }
            }
            ExprKind::ForEach { var, list, body } => {
                let rooms = self.open_rooms(*body);
                self.for_each(*var, *list, *body);
                if rooms {
                    self.close_rooms();
                }
                Val::None
            }
            ExprKind::ForRange { var, start, end, inclusive, body } => {
                let rooms = self.open_rooms(*body);
                self.for_range(*var, *start, *end, *inclusive, *body);
                if rooms {
                    self.close_rooms();
                }
                Val::None
            }
            ExprKind::Return(value) => {
                if self.quiet {
                    self.wait_tasks(0);
                    // `return self` to a caller that drops it.
                    if let Some(r) = self.func.ret_local {
                        let null = self.int(0, MTy::Ptr);
                        self.store(Place::local(r, MTy::Ptr), Val::Op(null));
                    }
                } else if let Some(v) = value {
                    let ty = self.ty(*v);
                    let v = if self.lent_result { self.borrow_value(*v) } else { self.expr(*v) };
                    if self.task_vars(0).is_empty() {
                        self.store_ret(v);
                    } else {
                        // The value waits in a temporary of its own, which
                        // a failure found while waiting releases.
                        let v = self.keep(v, ty);
                        self.wait_tasks(0);
                        self.store_ret(v);
                    }
                } else {
                    self.wait_tasks(0);
                }
                self.unwind(0, 0);
                self.term(Terminator::Return);
                Val::None
            }
            ExprKind::Break(n) | ExprKind::Continue(n) => {
                let at = self.loops.len().checked_sub(1 + *n as usize).expect("checked: inside the loop named");
                let lp = self.loops[at];
                let again = matches!(self.body.expr(e).kind, ExprKind::Continue(_));
                let target = if again { lp.cont } else { lp.brk };
                self.wait_tasks(lp.scopes);
                self.unwind_to(lp.temps, lp.scopes, again);
                self.term(Terminator::Goto(target));
                Val::None
            }
            ExprKind::Interp(parts) => {
                // Every part's text first, then the parts joined up to
                // four at a time: one new string for most interpolations,
                // not one per part.
                let mut texts = self.texts_of(e, parts);
                while texts.len() > 1 {
                    let group: Vec<Place> = texts.drain(..texts.len().min(4)).collect();
                    let joined = self.concat_all(&group);
                    texts.insert(0, joined);
                }
                Val::Mem(texts.pop().unwrap_or_else(|| self.str_lit("")))
            }
            ExprKind::Error => unreachable!("lowering a program with errors"),
        }
    }

    /// The text of each part of the interpolation `e`.
    fn texts_of(&mut self, e: ExprId, parts: &[hir::InterpPart]) -> Vec<Place> {
        let mut texts: Vec<Place> = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            texts.push(match part {
                hir::InterpPart::Text(t) => self.str_lit(t),
                hir::InterpPart::Expr(x) => {
                    let v = self.expr(*x);
                    let v = if self.ty(*x) == Ty::Str {
                        // It is joined after the parts that follow.
                        let write =
                            |p: &hir::InterpPart| matches!(p, hir::InterpPart::Expr(y) if self.may_write_shown(*y));
                        let later = parts[i + 1..].iter().any(write);
                        if !later || self.unchanging_local(*x) {
                            v
                        } else if self.loose(v, *x, true) {
                            self.hold(v, *x)
                        } else {
                            self.snapshot(v)
                        }
                    } else {
                        self.held_for_text(v, *x)
                    };
                    match self.ty(*x) {
                        // Joined by the caller and not kept: its text
                        // needs no block of its own.
                        Ty::Int(_) if parts.len() > 1 || self.framed == Some(e) => self.show_in_frame(v, self.ty(*x)),
                        ty => self.show(v, ty),
                    }
                }
            });
        }
        texts
    }

    /// `v`, read from `e`, for its `show()`, which may let go of it.
    fn held_for_text(&mut self, v: Val, e: ExprId) -> Val {
        let ty = self.ty(e);
        if in_heap(v) && !self.l.shows_quietly(ty, 0) && self.loose(v, e, false) { self.hold(v, e) } else { v }
    }

    /// A preemption poll (chapter 11.1): at the entry of every function
    /// and lambda and at the start of every loop iteration, so that no
    /// fiber runs unbounded between two of them.
    fn poll(&mut self) {
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Poll), args: Vec::new() });
    }

    /// A loop's body, which `continue` leaves for `cont`.
    fn loop_body(&mut self, cont: BlockId, brk: BlockId, body: ExprId) {
        self.loops.push(Loop { cont, brk, temps: self.owned.len(), scopes: self.scopes.len() });
        self.poll();
        self.open_temps();
        self.unread(body);
        self.expr(body);
        self.close_temps();
        self.loops.pop();
    }

    fn lit(&mut self, lit: &hir::Lit, ty: Ty) -> Val {
        let mty = if *lit == hir::Lit::Null { None } else { self.l.mty(ty) };
        Val::Op(Operand::Const(match *lit {
            hir::Lit::Int(v) => Const::Int(v as i64, mty.unwrap()),
            hir::Lit::Float(v) if mty == Some(MTy::F32) => Const::F32(v as f32),
            hir::Lit::Float(v) if mty == Some(MTy::I16) => {
                let brain = matches!(self.l.tys.inner(ty).unwrap_or(ty), Ty::Float(hir::FloatTy::BF16));
                Const::Int(i64::from(hir::half::round(v, brain)), MTy::I16)
            }
            hir::Lit::Float(v) => Const::F64(v),
            hir::Lit::Bool(b) => Const::Int(b as i64, MTy::I8),
            hir::Lit::Char(c) => Const::Int(c as i64, MTy::I32),
            hir::Lit::Str(ref s) => return Val::Mem(self.str_lit(s)),
            hir::Lit::Unit => return Val::None,
            // A discarded `null` keeps the type `Null`, which has no value.
            hir::Lit::Null if ty == Ty::Null => return Val::None,
            hir::Lit::Null => return self.null_of(ty),
        }))
    }

    fn str_lit(&mut self, s: &str) -> Place {
        let t = self.temp(MTy::Agg(STRING));
        let pb = self.l.program.ptr_bytes;
        let ptr = if s.is_empty() {
            self.int(0, MTy::Ptr)
        } else if s.len() < pb as usize {
            // In the string's own word, as the runtime makes a short text
            // (2.3): what reads it needs no memory.
            let mut word = [0; 8];
            word[0] = 1;
            word[1..=s.len()].copy_from_slice(s.as_bytes());
            self.int(i64::from_le_bytes(word), MTy::Ptr)
        } else {
            // A block header that is never counted, then the bytes.
            let mut data = crate::IMMORTAL.to_le_bytes().to_vec();
            data.extend_from_slice(&[0; 8]);
            data.extend_from_slice(s.as_bytes());
            Operand::Const(Const::DataAt(self.l.program.add_data(data), OBJECT_HEADER))
        };
        self.assign(t.field(0, MTy::Ptr), Rvalue::Use(ptr));
        let len = self.int(s.len() as i64, MTy::Ptr);
        self.assign(t.field(pb, MTy::Ptr), Rvalue::Use(len));
        self.literals.insert(self.local_of(t));
        t
    }

    fn concat(&mut self, a: Place, b: Place) -> Place {
        if std::mem::take(&mut self.grow) {
            let out = self.temp(MTy::Agg(STRING));
            let args = vec![Operand::Addr(out), Operand::Addr(a), Operand::Addr(b)];
            self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::ConcatGrow), args });
            self.own(Val::Mem(out), Ty::Str);
            return out;
        }
        self.concat_all(&[a, b])
    }

    /// Whether `target` is a String local of this function alone: not
    /// captured, not shared with a caller. `target += x` and `target =
    /// target + x` then join in place when the string has room (27.4).
    fn grows(&self, target: ExprId) -> bool {
        let ExprKind::Local(l) = self.body.expr(target).kind else { return false };
        let d = self.body.local(l);
        self.ty(target) == Ty::Str && !d.boxed && !d.inout && !self.cells[l.0 as usize]
    }

    /// Two, three or four texts joined in one new string.
    fn concat_all(&mut self, parts: &[Place]) -> Place {
        let out = self.temp(MTy::Agg(STRING));
        let callee = match parts.len() {
            2 => RuntimeFn::Concat,
            3 => RuntimeFn::Concat3,
            _ => RuntimeFn::Concat4,
        };
        let mut args = vec![Operand::Addr(out)];
        args.extend(parts.iter().map(|p| Operand::Addr(*p)));
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(callee), args });
        self.own(Val::Mem(out), Ty::Str);
        out
    }

    /// The text of an integer in memory of this function's own, for an
    /// interpolation that joins it at once: no allocation. The string
    /// must not leave the statement.
    fn show_in_frame(&mut self, v: Val, ty: Ty) -> Place {
        let Ty::Int(t) = ty else { unreachable!("an integer") };
        let from = self.l.num(ty);
        let to = Num::Int { bits: 64, signed: t.signed() };
        let o = self.op(v, from.mty());
        let o = if t.bits() == 64 {
            o
        } else {
            // Widening always fits; the site is never used.
            let site = self.l.program.add_data(Vec::new());
            self.compute(MTy::I64, Rvalue::Cast { from, to, value: o, site })
        };
        let layout = self.l.digits_layout();
        let room = self.temp(MTy::Agg(layout));
        let out = self.temp(MTy::Agg(STRING));
        let rt = if t.signed() { RuntimeFn::FmtI64In } else { RuntimeFn::FmtU64In };
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(rt),
            args: vec![Operand::Addr(out), o, Operand::Addr(room)],
        });
        // Not owned: the text lies in this function's memory, and its
        // header says that no count is kept, so there is nothing to
        // release.
        out
    }

    /// The text of a value, for `print` and interpolation.
    fn show(&mut self, v: Val, ty: Ty) -> Place {
        let (rt, value) = match ty {
            Ty::Str => return self.mem(v, MTy::Agg(STRING)),
            Ty::Nullable(_) => {
                let out = self.temp(MTy::Agg(STRING));
                let some = self.some_flag(v, ty);
                let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: some, then: yes, els: no }, yes);
                self.branch_into(Some(out), Ty::Str, |f| {
                    let inner = f.payload(v, ty);
                    let s = f.show(inner, f.l.tys.inner(ty).unwrap());
                    Val::Mem(s)
                });
                self.term_to(Terminator::Goto(join), no);
                self.branch_into(Some(out), Ty::Str, |f| Val::Mem(f.str_lit("null")));
                self.term_to(Terminator::Goto(join), join);
                self.own(Val::Mem(out), Ty::Str);
                return out;
            }
            Ty::Int(t) => {
                let from = self.l.num(ty);
                let to = Num::Int { bits: 64, signed: t.signed() };
                let o = self.op(v, from.mty());
                let o = if t.bits() == 64 {
                    o
                } else {
                    // Widening always fits; the site is never used.
                    let site = self.l.program.add_data(Vec::new());
                    self.compute(MTy::I64, Rvalue::Cast { from, to, value: o, site })
                };
                (if t.signed() { RuntimeFn::FmtI64 } else { RuntimeFn::FmtU64 }, o)
            }
            Ty::Float(hir::FloatTy::F64) => (RuntimeFn::FmtF64, self.op(v, MTy::F64)),
            Ty::Float(hir::FloatTy::F32) => (RuntimeFn::FmtF32, self.op(v, MTy::F32)),
            Ty::Float(hir::FloatTy::F16) => (RuntimeFn::FmtF16, self.op(v, MTy::I16)),
            Ty::Float(hir::FloatTy::BF16) => (RuntimeFn::FmtBf16, self.op(v, MTy::I16)),
            Ty::Bool => (RuntimeFn::FmtBool, self.op(v, MTy::I8)),
            Ty::Char => (RuntimeFn::FmtChar, self.op(v, MTy::I32)),
            Ty::Never => return self.temp(MTy::Agg(STRING)),
            // `Ok(())` shows as `Ok(())`.
            Ty::Unit => return self.str_lit("()"),
            // An error shows its message, and a value held as a trait that
            // extends `Show` its own text.
            Ty::Dyn(_)
                if let Some(tr) = self.l.tys.dyn_of(ty)
                    && let Some(index) = self.l.hir.text_slot(tr) =>
            {
                let p = self.l.program.ptr_bytes;
                let mty = self.l.mty(ty).unwrap();
                let fat = self.mem(v, mty);
                let table = self.temp(MTy::Ptr);
                self.assign(table, Rvalue::Use(Operand::Copy(fat.field(p, MTy::Ptr))));
                let Base::Local(t) = table.base else { unreachable!() };
                let slot =
                    Place { base: Base::Deref(t), offset: p * (VTABLE_HEADER_WORDS + index as u32), ty: MTy::Ptr };
                if let Ty::Dyn(id) = ty {
                    self.know(slot, FnMarks::default(), What::Trait(id.0));
                }
                let out = self.temp(MTy::Agg(STRING));
                self.push(Stmt::Call {
                    dest: Some(out),
                    callee: Callee::Indirect(slot),
                    args: vec![Operand::Copy(fat.field(0, MTy::Ptr))],
                });
                self.own(Val::Mem(out), Ty::Str);
                return out;
            }
            // Reached through a type parameter: a trait type or a function.
            Ty::Dyn(_) | Ty::Fn(_) => {
                let text = format!("<{}>", self.l.show(ty));
                let s = self.str_lit(&text);
                return s;
            }
            _ => {
                // Values, enums, classes and lists: their `show()`,
                // generated or written (chapter 4.8).
                let (adt, args) = self.l.tys.adt_of(ty).map(|(a, x)| (a, x.to_vec())).expect("checked: showable");
                let f = *self.l.hir.show_methods.get(&adt).expect("checked: the type has `show()`");
                let mty = self.l.mty(ty);
                // A class in a line names its own class: its `show()`
                // through the instance's method table (5.6).
                if let Some(slot) = self.l.hir.dispatch.get(&(adt, f)).copied() {
                    let obj = self.op(v, MTy::Ptr);
                    let o = self.object_local(obj);
                    let objp = Place::local(o, MTy::Ptr);
                    let info = self.temp(MTy::Ptr);
                    let header = Place { base: Base::Deref(o), offset: 8, ty: MTy::Ptr };
                    self.assign(info, Rvalue::Use(Operand::Copy(header)));
                    let Base::Local(t) = info.base else { unreachable!() };
                    let p = self.l.program.ptr_bytes;
                    let at = p * (crate::TYPE_INFO_WORDS + slot as u32);
                    let out = self.temp(MTy::Agg(STRING));
                    let slot = Place { base: Base::Deref(t), offset: at, ty: MTy::Ptr };
                    let below = self.l.replaced_by(f);
                    self.know_method(slot, f, What::Class(below));
                    let callee = Callee::Indirect(slot);
                    self.push(Stmt::Call { dest: Some(out), callee, args: vec![Operand::Copy(objp)] });
                    self.own(Val::Mem(out), Ty::Str);
                    return out;
                }
                let callee = Callee::Func(self.l.func_id(f, args));
                let recv = match mty {
                    Some(m) => vec![self.arg(v, m)],
                    None => Vec::new(),
                };
                let out = self.temp(MTy::Agg(STRING));
                self.push(Stmt::Call { dest: Some(out), callee, args: recv });
                self.own(Val::Mem(out), Ty::Str);
                return out;
            }
        };
        let out = self.temp(MTy::Agg(STRING));
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(rt), args: vec![Operand::Addr(out), value] });
        self.own(Val::Mem(out), Ty::Str);
        out
    }

    /// [`Self::place`] for a read.
    fn read_place(&mut self, e: ExprId) -> Option<Place> {
        let outer = std::mem::replace(&mut self.reading, true);
        let p = self.place(e);
        self.reading = outer;
        p
    }

    /// `xs[i]`, a value element of a list, as a place in the list's block,
    /// for a read of one of its fields: `pairs[at].0` reads the key alone.
    fn element_place(&mut self, e: ExprId) -> Option<Place> {
        let ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else { return None };
        let def = self.l.hir.func(func);
        let FuncKind::Method { adt, .. } = def.kind else { return None };
        if Some(adt) != self.l.hir.list || def.name != "List.get" || args.len() != 1 {
            return None;
        }
        let elem = self.ty(e);
        let (eadt, _) = self.l.tys.adt_of(elem)?;
        if !matches!(self.l.hir.adt(eadt).kind, AdtKind::Value) || self.l.mty(elem).is_none() {
            return None;
        }
        let index = args[0].1;
        let list = self.expr(r);
        // The index is computed before the list is read again: nothing in
        // it may change the list, or the element is copied as before.
        let list = if self.may_write(index) { self.pin(list, self.ty(r)) } else { list };
        let i = self.expr(index);
        let p = self.op(list, MTy::Ptr);
        let i = self.op(i, MTy::I64);
        if !self.proved(e) {
            self.check_index_of(r, index, p, i);
        }
        self.elem_place(p, i, elem)
    }

    /// The place of the field `index` of `base`: [`Self::place`].
    fn field_place(&mut self, base: ExprId, index: usize, reading: bool, holding: Option<bool>) -> Option<Place> {
        let bt = self.ty(base);
        let (adt, _) = self.l.tys.adt_of(bt).unwrap();
        let (off, mty) = match self.l.field(bt, index) {
            Some(f) => f,
            None => {
                self.expr(base);
                return None;
            }
        };
        match self.l.hir.adt(adt).kind {
            AdtKind::Value | AdtKind::Enum => {
                let element = if reading { self.element_place(base) } else { None };
                let bp = match element {
                    Some(p) => p,
                    None if reading => self.read_place(base)?,
                    None => self.held_place(base, holding)?,
                };
                Some(bp.field(off, mty))
            }
            AdtKind::Class => {
                // An element read only to reach its field.
                let peeked = if holding.is_none() && self.glances(base) { self.glance(base) } else { None };
                let v = match peeked {
                    Some(v) => v,
                    None => self.expr(base),
                };
                let v = match holding {
                    Some(locals) if self.loose(v, base, locals) => self.hold(v, base),
                    _ => v,
                };
                let ptr = self.op(v, MTy::Ptr);
                let tl = self.object_local(ptr);
                if let Some(f) = self.l.hir.adt(adt).fields.get(index) {
                    self.func.fields.insert(tl, !f.mutable);
                    self.func.field_at.insert(tl, OBJECT_HEADER + off);
                }
                self.l.know_field(&mut self.func, tl, OBJECT_HEADER + off, bt, index);
                Some(Place { base: Base::Deref(tl), offset: OBJECT_HEADER + off, ty: mty })
            }
        }
    }

    /// The place an expression denotes, or a temporary holding its value.
    fn place(&mut self, e: ExprId) -> Option<Place> {
        // Only this place is read: what is evaluated to find it is not.
        let reading = std::mem::replace(&mut self.reading, false);
        let holding = std::mem::take(&mut self.holding);
        let ty = self.ty(e);
        match self.body.expr(e).kind {
            ExprKind::Local(l) => self.var_place(l),
            ExprKind::Field { base, index } => self.field_place(base, index, reading, holding),
            _ => {
                let mty = self.l.mty(ty)?;
                match self.expr(e) {
                    Val::Mem(p) => Some(p),
                    Val::Op(o) => {
                        let t = self.temp(mty);
                        self.assign(t, Rvalue::Use(o));
                        Some(t)
                    }
                    Val::None => Some(self.temp(mty)),
                }
            }
        }
    }

    fn call(
        &mut self,
        func: hir::FuncId,
        targs: Vec<Ty>,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
        defaults: &[usize],
        ret_ty: Ty,
    ) -> Val {
        self.call_with(func, targs, receiver, args, defaults, ret_ty, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn call_with(
        &mut self,
        func: hir::FuncId,
        targs: Vec<Ty>,
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
        defaults: &[usize],
        ret_ty: Ty,
        direct: bool,
    ) -> Val {
        // `sb.append("$n")` copies the digits into its own buffer.
        if let [(_, text)] = args
            && let ExprKind::Interp(parts) = &self.body.expr(*text).kind
            && parts.len() == 1
            && matches!(self.l.hir.func(func).name.as_str(), "StringBuilder.append" | "ByteBuffer.addText")
        {
            self.framed = Some(*text);
        }
        let lent = std::mem::take(&mut self.asks_lent);
        // Whether this is the call a statement is made of.
        let dropped = receiver.is_some() && self.dropped == receiver;
        if dropped {
            self.dropped = None;
        }
        // A trait member called on a trait type goes through the table.
        let dyn_slot = match self.l.hir.func(func).kind {
            FuncKind::Trait { trait_, index } => {
                let g = self.l.hir.trait_def(trait_).generics.len();
                match self.l.tys.dyn_of(targs[g]).cloned() {
                    // A member of a trait the trait type's trait extends
                    // comes after the members of the traits before it.
                    Some(tr) => {
                        let mut at = 0;
                        let tys = &mut self.l.tys;
                        for t in hir::Hir::supers_in(&self.l.hir.traits, &tr, None, &mut |t, sb| tys.subst(t, sb)) {
                            if t.trait_ == trait_ {
                                break;
                            }
                            at += self.l.hir.trait_def(t.trait_).members.len();
                        }
                        Some(at + index)
                    }
                    None => None,
                }
            }
            _ => None,
        };
        let lent_slot = dyn_slot.is_some()
            && match self.l.hir.func(func).kind {
                FuncKind::Trait { trait_, .. } => {
                    let g = self.l.hir.trait_def(trait_).generics.len();
                    self.l.lent_slot(func, &targs[..g]).is_some()
                }
                _ => false,
            };
        // `super.m()` naming a trait's default runs that default.
        let keep = dyn_slot.is_some() || (direct && matches!(self.l.hir.func(func).kind, FuncKind::Trait { .. }));
        let (func, targs) = if keep { (func, targs) } else { self.l.resolve(func, targs) };
        // An operator trait's member on a primitive, reached through a
        // bound such as `T: Add`: the built-in operator.
        if let FuncKind::Trait { trait_, .. } = self.l.hir.func(func).kind
            && let Some(v) = self.primitive_operator(trait_, &targs, receiver, args)
        {
            return v;
        }
        if let Some(v) = self.add_in_place(func, receiver, args, defaults) {
            return v;
        }
        // A member a subclass replaces, called on an instance of an open
        // class, goes through the instance's method table (chapter 5.6).
        let class_slot = match receiver {
            Some(r) if dyn_slot.is_none() && !direct => {
                let rt = self.ty(r);
                self.l.tys.adt_of(rt).and_then(|(a, _)| self.l.hir.dispatch.get(&(a, func)).copied())
            }
            _ => None,
        };
        let mut indirect = None;
        let def = self.l.hir.func(func);
        let callee_subst: Vec<(hir::ParamId, Ty)> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
        let by_ref = self.l.self_by_ref(func, &targs);
        // What the place it changes is in must live as long as the call,
        // and through what the arguments run.
        let changes = by_ref || args.iter().any(|(i, _)| def.params.get(*i).is_some_and(|p| p.inout));
        let holding = if !changes {
            None
        } else if args.iter().any(|(_, a)| self.may_write(*a)) {
            Some(true)
        } else {
            (!defaults.is_empty() || !self.l.closed(func, &targs)).then_some(false)
        };
        let mut operands = Vec::new();
        let mut exprs: Vec<ExprId> = Vec::new();
        // A `@NoCopy` function is given collections held once (33.1).
        let mut held: Vec<(usize, Ty)> = Vec::new();
        let ready = self.l.hir.no_copy.contains(&func);
        // A list that is an element of a list: its indices now, its
        // place once the arguments are evaluated, which may change the
        // lists on the way to it.
        let mut element = None;
        if let Some(r) = receiver {
            if by_ref && ready {
                held.push((operands.len(), self.ty(r)));
            }
            if by_ref && let Some(path) = self.element_path(r) {
                let indices = self.path_indices(&path);
                element = Some((operands.len(), path, indices));
                operands.push(self.int(0, MTy::Ptr));
            } else if by_ref {
                let p = self.held_place(r, holding).expect("values take space");
                operands.push(Operand::Addr(p));
            } else {
                exprs.push(r);
            }
        }
        // `inout` arguments are places, taken after the others are
        // evaluated (the checker allows no other argument to reach them).
        let inout = |i: usize| def.params.get(i).is_some_and(|p| p.inout);
        let has_inout = args.iter().any(|(i, _)| inout(*i));
        exprs.extend(args.iter().filter(|(i, _)| !inout(*i)).map(|(_, e)| *e));
        // A constructor keeps what it is given: its arguments are pinned as
        // before, which is what the verifier follows into the new fields.
        let closed = !matches!(def.kind, FuncKind::Ctor { .. }) && self.l.closed(func, &targs);
        if dyn_slot.is_none() && class_slot.is_none() && !has_inout {
            self.keep_in_frame(func, &targs, args);
        }
        // Such a callee changes nothing but the receiver: when that is a
        // variable of this function alone, what the arguments read stays.
        let apart = closed && !has_inout && by_ref && receiver.is_some_and(|r| self.apart(r, &exprs));
        let callee = (!matches!(def.kind, FuncKind::Ctor { .. })).then_some((func, &targs[..]));
        let vals = self.eval_args_to(&exprs, Some((by_ref || has_inout) && !apart), closed, callee);
        // The callee may change the storage it is given: every other
        // argument is its own copy, unless nothing can change it.
        let vals: Vec<Val> = if has_inout || element.is_some() {
            vals.into_iter()
                .zip(&exprs)
                .map(|(v, e)| if self.stays_put(v, *e) { v } else { self.snapshot(v) })
                .collect()
        } else {
            vals
        };
        if let Some((at, path, indices)) = element {
            operands[at] = self.path_slot(&path, &indices, holding).expect("lists take space");
        }
        let mut vals = vals.into_iter();
        if let Some(r) = receiver
            && !by_ref
        {
            let v = vals.next().unwrap();
            let mty = self.l.mty(self.ty(r)).unwrap();
            match dyn_slot {
                Some(index) => {
                    let p = self.l.program.ptr_bytes;
                    let fat = self.mem(v, mty);
                    let table = self.temp(MTy::Ptr);
                    self.assign(table, Rvalue::Use(Operand::Copy(fat.field(p, MTy::Ptr))));
                    let Base::Local(t) = table.base else { unreachable!() };
                    let slot =
                        Place { base: Base::Deref(t), offset: p * (VTABLE_HEADER_WORDS + index as u32), ty: MTy::Ptr };
                    indirect = Some(slot);
                    if let Ty::Dyn(id) = self.ty(r) {
                        self.func.vcalls.insert(t, id.0);
                        self.know_method(slot, func, What::Trait(id.0));
                    }
                    operands.push(Operand::Copy(fat.field(0, MTy::Ptr)));
                }
                None if class_slot.is_some() => {
                    let obj = self.op(v, MTy::Ptr);
                    let o = self.object_local(obj);
                    let objp = Place::local(o, MTy::Ptr);
                    let info = self.temp(MTy::Ptr);
                    let header = Place { base: Base::Deref(o), offset: 8, ty: MTy::Ptr };
                    self.assign(info, Rvalue::Use(Operand::Copy(header)));
                    let Base::Local(t) = info.base else { unreachable!() };
                    let p = self.l.program.ptr_bytes;
                    let at = p * (crate::TYPE_INFO_WORDS + class_slot.unwrap() as u32);
                    let slot = Place { base: Base::Deref(t), offset: at, ty: MTy::Ptr };
                    indirect = Some(slot);
                    let below = self.l.replaced_by(func);
                    self.know_method(slot, func, What::Class(below));
                    operands.push(Operand::Copy(objp));
                }
                None => operands.push(self.arg(v, mty)),
            }
        }
        let mut by_param: Vec<Option<Val>> = vec![None; def.params.len()];
        let mut places: Vec<Option<Operand>> = vec![None; def.params.len()];
        for (index, e) in args.iter().filter(|(i, _)| inout(*i)) {
            let addr = match self.held_place(*e, holding) {
                Some(p) => Operand::Addr(p),
                // Storage that takes no space: any address will do.
                None => self.int(OBJECT_HEADER as i64, MTy::Ptr),
            };
            places[*index] = Some(addr);
        }
        for ((index, _), v) in args.iter().filter(|(i, _)| !inout(*i)).zip(vals) {
            by_param[*index] = Some(v);
        }
        for &d in defaults {
            let thunk = def.params[d].default.expect("checked: the parameter has a default");
            let pty = self.l.tys.subst(def.params[d].ty, &callee_subst);
            // A default has the type parameters of its function. Called
            // from an expansion of a reflective function (chapter 13.5),
            // which has none, its type does not depend on them.
            let n = self.l.hir.func(thunk).generics.len();
            let ttargs: Vec<Ty> = (0..n).map(|i| targs.get(i).copied().unwrap_or(Ty::Unit)).collect();
            let v = self.call(thunk, ttargs, None, &[], &[], pty);
            by_param[d] = Some(v);
        }
        if receiver.is_none()
            && by_param.iter().all(Option::is_some)
            && let Some((adt, slots)) = self.l.plain_ctor(func, ret_ty)
        {
            let mut vals = Vec::with_capacity(slots.len());
            for (i, slot) in slots.into_iter().enumerate() {
                let fty = self.l.field_ty(ret_ty, i);
                vals.push(match slot {
                    Filled::Param(p) => by_param[p].expect("given"),
                    Filled::Lit(hir::Lit::Null) => self.null_of(fty),
                    Filled::Lit(lit) => self.lit(lit, fty),
                    Filled::Empty => self.list_lit(&[], fty),
                });
            }
            return match self.l.hir.adt(adt).kind {
                AdtKind::Class => self.new_object(adt, ret_ty, vals),
                _ => self.new_value(ret_ty, vals),
            };
        }
        // Self is no parameter of the definition, but is one of the body.
        let mut given = if indirect.is_none() { self.l.given(func, &targs) } else { Vec::new() };
        let owns = !given.is_empty();
        if owns {
            given.drain(..given.len() - def.params.len());
        }
        for (i, ((p, v), addr)) in def.params.iter().zip(by_param).zip(places).enumerate() {
            if let Some(addr) = addr {
                if ready {
                    held.push((operands.len(), self.l.tys.subst(p.ty, &callee_subst)));
                }
                operands.push(addr);
                continue;
            }
            let pty = self.l.tys.subst(p.ty, &callee_subst);
            if let Some(mty) = self.l.mty(pty) {
                let v = match v {
                    // In a local of its own, whose reference the call takes.
                    Some(v) if given.get(i) == Some(&true) => {
                        let v = self.pin(v, pty);
                        self.take(v, pty)
                    }
                    v => v.unwrap_or(Val::None),
                };
                operands.push(self.arg(v, mty));
            }
        }
        // A member declared to return `any Trait`, implemented by a method
        // returning its own type: boxed here, for the caller through the
        // trait (chapter 5.2).
        let actual = if indirect.is_none() { self.l.tys.subst(def.ret, &callee_subst) } else { ret_ty };
        let reboxed = actual != ret_ty && self.l.tys.dyn_of(ret_ty).is_some() && self.l.tys.dyn_of(actual).is_none();
        let (ret_ty, boxed_as) = if reboxed { (actual, Some(ret_ty)) } else { (ret_ty, None) };
        let dest = self.l.mty(ret_ty).map(|t| self.temp(t));
        // `close()` on a class of a line runs at most once (chapter 10.12).
        let once = match receiver {
            Some(r) if !direct && !operands.is_empty() => {
                let rt = self.ty(r);
                (self.l.in_line(rt) && self.l.close_method(rt) == Some(func)).then(|| self.l.closed_flag(rt)).flatten()
            }
            _ => None,
        };
        let join = once.map(|off| {
            let objp = self.temp(MTy::Ptr);
            self.assign(objp, Rvalue::Use(operands[0]));
            operands[0] = Operand::Copy(objp);
            let Base::Local(o) = objp.base else { unreachable!() };
            let flag = Place { base: Base::Deref(o), offset: OBJECT_HEADER + off, ty: MTy::I8 };
            let (go, join) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: Operand::Copy(flag), then: join, els: go }, go);
            let one = self.int(1, MTy::I8);
            self.assign(flag, Rvalue::Use(one));
            join
        });
        // A method that returns `self`, called for what it does: the
        // version that counts no reference for a result nothing reads.
        let quiet = dropped
            && indirect.is_none()
            && boxed_as.is_none()
            && join.is_none()
            && !by_ref
            && dest.is_some_and(|d| d.ty == MTy::Ptr)
            && self.l.returns_self(func);
        for (i, ty) in held {
            if let Operand::Addr(p) = operands[i] {
                self.hold_once(p, ty);
            }
        }
        let callee = match indirect {
            Some(slot) => Callee::Indirect(slot),
            None if quiet => Callee::Func(self.l.quiet_id(func, targs)),
            None if lent => Callee::Func(self.l.lent_id(func, targs)),
            None if owns => Callee::Func(self.l.given_id(func, targs)),
            None => Callee::Func(self.l.func_id(func, targs)),
        };
        self.push(Stmt::Call { dest, callee, args: operands });
        if let Some(join) = join {
            self.term_to(Terminator::Goto(join), join);
        }
        if quiet {
            return Val::None;
        }
        let v = self.result_of(dest);
        if lent {
            return v;
        }
        // The entries of the table count no reference for what they
        // give ([`Lower::lent_slot`]): this caller keeps it, and counts.
        let v = if lent_slot { self.pin(v, ret_ty) } else { self.own(v, ret_ty) };
        match boxed_as {
            Some(t) => self.box_val(v, ret_ty, t),
            None => v,
        }
    }

    /// Copies each list of the value at `place` that something else holds
    /// too: those that are always there, in it or in fields of values
    /// (chapter 33.1). `Costs::entry` names the same ones.
    fn hold_once(&mut self, place: Place, ty: Ty) {
        if self.l.list_elem(ty).is_some() {
            self.reserve(Operand::Addr(place), ty, 0);
            return;
        }
        let Some((adt, _)) = self.l.tys.adt_of(ty) else { return };
        if self.l.hir.adt(adt).kind != AdtKind::Value {
            return;
        }
        for i in 0..self.l.hir.adt(adt).fields.len() {
            if let Some((off, mty)) = self.l.field(ty, i) {
                let t = self.l.field_ty(ty, i);
                self.hold_once(place.field(off, mty), t);
            }
        }
    }

    /// Box a value as the trait type `ty`: a class instance is already a
    /// reference; any other value is copied to the heap.
    fn box_dyn(&mut self, x: ExprId, ty: Ty) -> Val {
        let concrete = self.ty(x);
        let v = self.expr(x);
        self.box_val(v, concrete, ty)
    }

    /// Store the value returned, boxed into the trait type a table entry
    /// returns (see [`Shim::ret`]).
    fn store_ret(&mut self, v: Val) {
        if let Some(r) = self.func.ret_local {
            let t = self.func.ret.unwrap();
            let v = match self.ret_dyn {
                // Its list or its object keeps it.
                _ if self.lent_result => v,
                Some(d) => {
                    let b = self.box_val(v, self.ret_ty, d);
                    self.take(b, d)
                }
                None => self.take(v, self.ret_ty),
            };
            self.store(Place::local(r, t), v);
        }
    }

    fn box_val(&mut self, v: Val, concrete: Ty, ty: Ty) -> Val {
        if concrete == ty {
            return v;
        }
        let mty = self.l.mty(concrete);
        let v = self.take(v, concrete);
        let data = match mty {
            // A class instance or a list is its own box.
            Some(MTy::Ptr) if self.l.by_ref(concrete) => self.op(v, MTy::Ptr),
            Some(m) => {
                let size = self.int((OBJECT_HEADER + self.l.program.size_of(m)) as i64, MTy::Ptr);
                let align = self.int(self.l.program.align_of(m).max(8) as i64, MTy::Ptr);
                let ptr = self.temp(MTy::Ptr);
                self.push(Stmt::Call {
                    dest: Some(ptr),
                    callee: Callee::Runtime(RuntimeFn::Alloc),
                    args: vec![size, align],
                });
                let Base::Local(pl) = ptr.base else { unreachable!() };
                let obj = Place { base: Base::Deref(pl), offset: 0, ty: MTy::I64 };
                self.header(obj, concrete);
                let payload = obj.field(OBJECT_HEADER, m);
                self.store(payload, v);
                Operand::Addr(payload)
            }
            // A value that takes no space: any address will do.
            None => self.int(OBJECT_HEADER as i64, MTy::Ptr),
        };
        let p = self.l.program.ptr_bytes;
        // An instance of an open class may be of a subclass: its own class's
        // table for the trait is in its method table (chapter 5.6).
        let entry = self
            .l
            .tys
            .adt_of(concrete)
            .zip(self.l.tys.dyn_of(ty))
            .and_then(|((a, _), tr)| self.l.hir.trait_entries.get(&(a, tr.trait_)).copied());
        let table = match entry {
            Some(i) => {
                let objp = self.temp(MTy::Ptr);
                self.assign(objp, Rvalue::Use(data));
                let Base::Local(o) = objp.base else { unreachable!() };
                let info = self.temp(MTy::Ptr);
                self.assign(info, Rvalue::Use(Operand::Copy(Place { base: Base::Deref(o), offset: 8, ty: MTy::Ptr })));
                let Base::Local(t) = info.base else { unreachable!() };
                let at = p * (crate::TYPE_INFO_WORDS + i as u32);
                Operand::Copy(Place { base: Base::Deref(t), offset: at, ty: MTy::Ptr })
            }
            None => Operand::Const(Const::VTable(self.l.vtable(concrete, ty))),
        };
        let layout = self.l.dyn_layout();
        let fat = self.temp(MTy::Agg(layout));
        self.assign(fat.field(0, MTy::Ptr), Rvalue::Use(data));
        self.assign(fat.field(p, MTy::Ptr), Rvalue::Use(table));
        self.own(Val::Mem(fat), ty)
    }

    /// Whether this is the program's `main`, which nothing in the program
    /// calls: the end of its body is then the end of the program.
    fn is_entry(&self) -> bool {
        let Some(entry) = self.l.hir.entry else { return false };
        entry == self.owner
            && !self.l.hir.funcs.iter().filter_map(|f| f.body.as_ref()).any(|b| {
                b.exprs.iter().any(|e| match e.kind {
                    ExprKind::Call { func, .. } | ExprKind::CCallback(func) => func == entry,
                    _ => false,
                })
            })
    }

    /// Write the header of a new heap block holding a `ty`: one reference,
    /// and the function that releases what it holds.
    fn header(&mut self, obj: Place, ty: Ty) {
        // A task is counted atomically too: a scope keeps its tasks in a
        // shared object, and the fiber that started one lets go of it while
        // another, on another carrier, takes it out of the scope. Counted as
        // a plain word, two releases at once could lose one, and the task,
        // with all it holds, would never be freed.
        let shared =
            self.l.tys.adt_of(ty).is_some_and(|(id, _)| self.l.hir.adt(id).shared || Some(id) == self.l.hir.task);
        let one = self.int(if shared { 1 | crate::ATOMIC } else { 1 }, MTy::I64);
        self.assign(obj.field(0, MTy::I64), Rvalue::Use(one));
        let info = match self.l.type_info(ty) {
            Some(i) => Operand::Const(Const::TypeInfo(i)),
            None => self.int(0, MTy::Ptr),
        };
        self.assign(obj.field(8, MTy::Ptr), Rvalue::Use(info));
    }

    fn arg(&mut self, v: Val, mty: MTy) -> Operand {
        if mty.is_agg() { Operand::Addr(self.mem(v, mty)) } else { self.op(v, mty) }
    }

    fn new_instance(&mut self, adt: hir::AdtId, ty: Ty, fields: &[ExprId]) -> Val {
        if Some(adt) == self.l.hir.list {
            // `List<T>()`: empty.
            return self.list_lit(&[], ty);
        }
        match self.l.hir.adt(adt).kind {
            AdtKind::Value | AdtKind::Enum => {
                // Every field is computed, and owned by the statement, before
                // any is stored: a later one may fail, and unwinding then
                // releases what the earlier ones made.
                let mut vals = Vec::new();
                for (i, f) in fields.iter().enumerate() {
                    let v = self.expr(*f);
                    let fty = self.ty(*f);
                    let v = if i + 1 < fields.len() && self.l.managed(fty) { self.pin(v, fty) } else { v };
                    vals.push(v);
                }
                self.new_value(ty, vals)
            }
            AdtKind::Class => {
                let vals = fields.iter().map(|f| self.expr(*f)).collect();
                self.new_object(adt, ty, vals)
            }
        }
    }

    /// A new value of the type `ty`, its fields holding `vals`: owned
    /// temporaries move into it, anything else is retained.
    fn new_value(&mut self, ty: Ty, vals: Vec<Val>) -> Val {
        let layout = self.l.layout(ty);
        let t = self.temp(MTy::Agg(layout));
        for (i, v) in vals.into_iter().enumerate() {
            let fty = self.l.field_ty(ty, i);
            let v = self.take(v, fty);
            if let Some((off, mty)) = self.l.field(ty, i) {
                self.store(t.field(off, mty), v);
            }
        }
        self.own(Val::Mem(t), ty)
    }

    /// A new instance of the class `ty`, its fields holding `vals`: owned
    /// temporaries move into it, anything else is retained.
    fn new_object(&mut self, adt: hir::AdtId, ty: Ty, vals: Vec<Val>) -> Val {
        let _ = adt;
        let layout = self.l.layout(ty);
        {
            {
                let l = self.l.program.layout(layout).clone();
                let size = self.int((OBJECT_HEADER + l.size) as i64, MTy::Ptr);
                let align = self.int(l.align.max(8) as i64, MTy::Ptr);
                let ptr = self.temp(MTy::Ptr);
                self.push(Stmt::Call {
                    dest: Some(ptr),
                    callee: Callee::Runtime(RuntimeFn::Alloc),
                    args: vec![size, align],
                });
                let Base::Local(pl) = ptr.base else { unreachable!() };
                let obj = Place { base: Base::Deref(pl), offset: 0, ty: MTy::I64 };
                self.header(obj, ty);
                if self.l.locked(ty) {
                    for w in 0..crate::MONITOR / 8 {
                        self.assign(obj.field(OBJECT_HEADER + 8 * w, MTy::I64), Rvalue::Use(self.int(0, MTy::I64)));
                    }
                }
                for (i, v) in vals.into_iter().enumerate() {
                    if self.l.is_weak(ty, i) {
                        let o = self.op(v, MTy::Ptr);
                        let args = vec![o];
                        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::WeakRetain), args });
                        let off = self.l.field(ty, i).unwrap().0;
                        self.assign(obj.field(OBJECT_HEADER + off, MTy::Ptr), Rvalue::Use(o));
                        continue;
                    }
                    let fty = self.l.field_ty(ty, i);
                    let v = self.take(v, fty);
                    if let Some((off, mty)) = self.l.field(ty, i) {
                        self.l.know_field(&mut self.func, pl, OBJECT_HEADER + off, ty, i);
                        self.store(obj.field(OBJECT_HEADER + off, mty), v);
                    }
                }
                if let Some(off) = self.l.closed_flag(ty) {
                    self.zero(obj.field(OBJECT_HEADER + off, MTy::I8));
                }
                let object = self.own(Val::Op(Operand::Copy(ptr)), ty);
                if self.l.close_fn(ty).is_some() {
                    // The runtime counts the objects that `close()` must
                    // reach, and may run the `close()` of garbage cycles
                    // here: the new object already holds its fields.
                    self.push(Stmt::Call {
                        dest: None,
                        callee: Callee::Runtime(RuntimeFn::EffectNew),
                        args: Vec::new(),
                    });
                }
                object
            }
        }
    }

    // ------------------------------------------------------------ nullable

    /// `value?`: the value inside, or return the null or the `Err`.
    fn try_expr(&mut self, x: ExprId) -> Val {
        let vt = self.ty(x);
        let v = self.expr(x);
        let ok = self.some_flag(v, vt);
        let (fail, cont) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: cont, els: fail }, fail);
        if self.l.tys.inner(vt).is_none() {
            self.err_trace(RuntimeFn::ErrPass, x);
        }
        self.wait_tasks(0);
        if let Some(r) = self.func.ret_local {
            let rt = self.ret_ty;
            let out = if self.l.tys.inner(vt).is_some() {
                self.null_of(rt)
            } else {
                // Checked: the error types are the same, or the function
                // returns a trait type the error implements.
                let err = self.variant_payload(v, vt, 1);
                let (adt, args) = self.l.tys.adt_of(rt).unwrap();
                let (want, got) = (args[1], self.l.tys.adt_of(vt).unwrap().1[1]);
                let err = if self.l.tys.dyn_of(want).is_some() { self.box_val(err, got, want) } else { err };
                self.make_variant(adt, rt, 1, vec![(0, err)])
            };
            let _ = r;
            self.store_ret(out);
        }
        self.unwind(0, 0);
        self.term_to(Terminator::Return, cont);
        self.payload(v, vt)
    }

    /// The only field of variant `variant` of the `Result` `v`.
    fn variant_payload(&mut self, v: Val, ty: Ty, variant: usize) -> Val {
        let mty = self.l.mty(ty).unwrap();
        let p = self.mem(v, mty);
        match self.l.variant_field(ty, variant, 0) {
            Some((off, fty)) if fty.is_agg() => Val::Mem(p.field(off, fty)),
            Some((off, fty)) => Val::Op(Operand::Copy(p.field(off, fty))),
            None => Val::None,
        }
    }

    /// 1 when a `T?` holds a value (or a `Result` is `Ok`), 0 otherwise.
    fn some_flag(&mut self, v: Val, ty: Ty) -> Operand {
        if self.l.hir.result_of_in(&self.l.tys, ty).is_some() {
            let (adt, _) = self.l.tys.adt_of(ty).unwrap();
            let tag = self.l.tag_mty(adt);
            let mty = self.l.mty(ty).unwrap();
            let p = self.mem(v, mty);
            let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
            let zero = self.int(0, tag);
            let site = self.l.program.add_data(Vec::new());
            return self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(p.field(0, tag)), zero, site));
        }
        if self.l.niche(ty) {
            let p = self.op(v, MTy::Ptr);
            let zero = self.int(0, MTy::Ptr);
            let site = self.l.program.add_data(Vec::new());
            let num = self.l.ptr_num();
            return self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, num, p, zero, site));
        }
        let mty = self.l.mty(ty).unwrap();
        let p = self.mem(v, mty);
        Operand::Copy(p.field(0, MTy::I8))
    }

    /// The `T` inside a `T?` that holds one, or a `Result` that is `Ok`.
    fn payload(&mut self, v: Val, ty: Ty) -> Val {
        if self.l.hir.result_of_in(&self.l.tys, ty).is_some() {
            return self.variant_payload(v, ty, 0);
        }
        if self.l.niche(ty) {
            return v;
        }
        let inner = self.l.tys.inner(ty).unwrap();
        let Some(imty) = self.l.mty(inner) else { return Val::None };
        let (layout, off) = self.l.nullable_layout(ty);
        let p = self.mem(v, MTy::Agg(layout)).field(off, imty);
        if imty.is_agg() { Val::Mem(p) } else { Val::Op(Operand::Copy(p)) }
    }

    /// The place of the `T` inside the `T?` at `place`.
    fn payload_place(&mut self, place: Place, ty: Ty) -> Option<Place> {
        if self.l.niche(ty) {
            return Some(place);
        }
        let inner = self.l.tys.inner(ty).unwrap();
        let imty = self.l.mty(inner)?;
        let (_, off) = self.l.nullable_layout(ty);
        Some(place.field(off, imty))
    }

    /// A `T` as the `T?` `ty`.
    fn wrap(&mut self, v: Val, ty: Ty) -> Val {
        if self.l.niche(ty) {
            return v;
        }
        let (layout, off) = self.l.nullable_layout(ty);
        let t = self.temp(MTy::Agg(layout));
        let one = self.int(1, MTy::I8);
        self.assign(t.field(0, MTy::I8), Rvalue::Use(one));
        let inner = self.l.tys.inner(ty).unwrap();
        if let Some(imty) = self.l.mty(inner) {
            let v = self.take(v, inner);
            self.store(t.field(off, imty), v);
        }
        self.own(Val::Mem(t), ty)
    }

    pub(super) fn null_of(&mut self, ty: Ty) -> Val {
        if self.l.niche(ty) {
            return Val::Op(self.int(0, MTy::Ptr));
        }
        let (layout, _) = self.l.nullable_layout(ty);
        let t = self.temp(MTy::Agg(layout));
        let zero = self.int(0, MTy::I8);
        self.assign(t.field(0, MTy::I8), Rvalue::Use(zero));
        Val::Mem(t)
    }

    fn result_of(&self, r: Option<Place>) -> Val {
        match r {
            Some(r) if r.ty.is_agg() => Val::Mem(r),
            Some(r) => Val::Op(Operand::Copy(r)),
            None => Val::None,
        }
    }

    fn elvis(&mut self, ty: Ty, value: ExprId, default: ExprId) -> Val {
        let vt = self.ty(value);
        let result = self.l.mty(ty).map(|t| self.temp(t));
        let v = self.subject(value, default);
        let some = self.some_flag(v, vt);
        let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: some, then: yes, els: no }, yes);
        let inner = match self.l.hir.result_of_in(&self.l.tys, vt) {
            Some((t, _)) => t,
            None => self.l.tys.inner(vt).unwrap(),
        };
        self.branch_into(result, ty, |f| {
            if ty == vt {
                v
            } else if ty != inner {
                // `r.ok()`: the payload as a `T?`.
                let p = f.payload(v, vt);
                f.wrap(p, ty)
            } else {
                f.payload(v, vt)
            }
        });
        self.term_to(Terminator::Goto(join), no);
        self.branch_into(result, ty, |f| f.expr(default));
        self.term_to(Terminator::Goto(join), join);
        let v = self.result_of(result);
        self.own(v, ty)
    }

    /// The object that `m[key]` reads from a map, or null, not counted: for
    /// a read that comes next. Only for a key whose `hash` and `==` run no
    /// code of the program, which could change the map.
    fn entry(&mut self, e: ExprId) -> Option<Val> {
        let ExprKind::Call { func, receiver: Some(map), args, targs, .. } = &self.body.expr(e).kind else {
            return None;
        };
        let (map, targs) = (*map, targs.clone());
        let [(_, key)] = args[..] else { return None };
        let hir = self.l.hir;
        let def = hir.func(*func);
        let plain = |f: &Self, e: ExprId| matches!(f.body.expr(e).kind, ExprKind::Local(_) | ExprKind::Field { .. });
        if def.name != "Map.get" || def.span.file != hir.prelude_file || !plain(self, map) || self.may_write(key) {
            return None;
        }
        let (kt, mt) = (self.ty(key), self.ty(map));
        let object = self.l.tys.inner(self.ty(e))?;
        if !self.l.is_class(object) || (kt != Ty::Str && (self.l.managed(kt) || self.l.tys.adt_of(kt).is_some())) {
            return None;
        }
        let find = hir.funcs.iter().position(|f| f.name == "Map.find" && f.span.file == hir.prelude_file)?;
        let subst = self.subst.clone();
        let targs = targs.into_iter().map(|t| self.l.tys.subst(t, &subst)).collect();
        let (map_mty, key_mty) = (self.l.mty(mt)?, self.l.mty(kt)?);
        let pairs_ty = self.l.field_ty(mt, 0);
        let pair = self.l.list_elem(pairs_ty)?;
        let (pairs, _) = self.l.field(mt, 0)?;
        let (value, value_mty) = self.l.field(pair, 1)?;
        let map = self.expr(map);
        let map = self.mem(map, map_mty);
        let key = self.expr(key);
        let key = self.arg(key, key_mty);
        let at = self.temp(MTy::I64);
        let callee = Callee::Func(self.l.func_id(hir::FuncId(find as u32), targs));
        self.push(Stmt::Call { dest: Some(at), callee, args: vec![Operand::Addr(map), key] });
        let out = self.temp(MTy::Ptr);
        let null = self.int(0, MTy::Ptr);
        self.assign(out, Rvalue::Use(null));
        let num = Num::Int { bits: 64, signed: true };
        let site = self.l.program.add_data(Vec::new());
        let zero = self.int(0, MTy::I64);
        let found = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, num, Operand::Copy(at), zero, site));
        let (yes, join) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: found, then: yes, els: join }, yes);
        let list = Operand::Copy(map.field(pairs, MTy::Ptr));
        let place = self.elem_place(list, Operand::Copy(at), pair)?;
        self.assign(out, Rvalue::Use(Operand::Copy(place.field(value, value_mty))));
        self.term_to(Terminator::Goto(join), join);
        Some(Val::Op(Operand::Copy(out)))
    }

    /// The object that `e` reads from a weak field or from an entry of a
    /// map, or null, not counted: for a read that comes next, before any
    /// code that could let go of it. The target of a weak field only when
    /// no other fiber can reach it (chapter 10.12).
    fn peek(&mut self, e: ExprId) -> Option<Val> {
        if let Some(v) = self.entry(e) {
            return Some(v);
        }
        let ExprKind::Field { base, index } = self.body.expr(e).kind else { return None };
        let of = self.ty(base);
        let ty = self.ty(e);
        if !self.l.is_weak(of, index) || self.l.hir.shareable_with(&mut self.l.tys, ty) {
            return None;
        }
        let p = self.place(e)?;
        let out = self.temp(MTy::Ptr);
        let callee = Callee::Runtime(RuntimeFn::WeakPeek);
        self.push(Stmt::Call { dest: Some(out), callee, args: vec![Operand::Copy(p)] });
        Some(Val::Op(Operand::Copy(out)))
    }

    /// The object that `base` reads from a weak field or from an entry of a
    /// map, counted for the one method that `access` calls on it: a count
    /// that [`crate::lent`] takes out again where nothing can let go of the
    /// object meanwhile. What was made to reach the object is let go of
    /// before a method that may change it (chapter 25.5).
    fn peek_held(&mut self, base: ExprId, tmp: hir::LocalId, access: ExprId) -> Option<Val> {
        let body = self.body;
        let ExprKind::Call { func, receiver: Some(on), .. } = &body.expr(access).kind else { return None };
        let on = match body.expr(*on).kind {
            ExprKind::Upcast(x) => x,
            _ => *on,
        };
        let ty = self.ty(base);
        if !matches!(self.l.hir.func(*func).kind, FuncKind::Method { .. } | FuncKind::Extension { .. })
            || !matches!(body.expr(on).kind, ExprKind::Local(l) if l == tmp)
            || self.l.hir.shareable_with(&mut self.l.tys, ty)
        {
            return None;
        }
        self.open_temps();
        let Some(v) = self.peek(base) else {
            self.close_temps();
            return None;
        };
        if let Val::Op(Operand::Copy(Place { base: Base::Local(l), .. })) = v {
            self.func.marks.peeked.push(l);
        }
        self.note_origin(v, base);
        self.retain(v, ty);
        let v = self.own(v, ty);
        if self.may_write(access) {
            return Some(self.settle(v, ty));
        }
        // They stay, for the statement to let go of.
        self.temp_scopes.pop();
        Some(v)
    }

    fn safe_access(&mut self, ty: Ty, base: ExprId, tmp: hir::LocalId, access: ExprId) -> Val {
        let bt = self.ty(base);
        let result = self.l.mty(ty).map(|t| self.temp(t));
        // One field read through a weak reference or an entry of a map, and
        // nothing else.
        let one = matches!(self.body.expr(access).kind, ExprKind::Field { base: b, index }
            if matches!(self.body.expr(b).kind, ExprKind::Local(l) if l == tmp)
                && (self.l.is_weak(self.ty(b), index) || !self.l.managed(self.ty(access))));
        let v = match if one { self.peek(base) } else { self.peek_held(base, tmp, access) } {
            Some(v) => v,
            None => {
                // What the access runs may empty the place `base` was read
                // from: the value stays held, as the receiver of a call is.
                let v = self.subject(base, access);
                let writes = if in_heap(v) { self.may_write(access) } else { self.args_write(access) };
                if writes && self.loose(v, base, true) { self.hold(v, base) } else { v }
            }
        };
        let some = self.some_flag(v, bt);
        let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: some, then: yes, els: no }, yes);
        self.branch_into(result, ty, |f| {
            let inner = f.payload(v, bt);
            if let Some(l) = f.locals[tmp.0 as usize] {
                let lty = f.func.locals[l.0 as usize];
                f.store(Place::local(l, lty), inner);
            }
            let a = f.expr(access);
            if result.is_some() && f.ty(access) != ty { f.wrap(a, ty) } else { a }
        });
        self.term_to(Terminator::Goto(join), no);
        if let Some(r) = result {
            let n = self.null_of(ty);
            self.store(r, n);
        }
        self.term_to(Terminator::Goto(join), join);
        let v = self.result_of(result);
        self.own(v, ty)
    }

    fn variant(&mut self, e: ExprId, adt: hir::AdtId, ty: Ty, variant: usize, fields: &[(usize, ExprId)]) -> Val {
        let exprs: Vec<ExprId> = fields.iter().map(|(_, e)| *e).collect();
        let vals = self.eval_list(&exprs);
        let vals = fields.iter().map(|(i, _)| *i).zip(vals).collect();
        let v = self.make_variant(adt, ty, variant, vals);
        if variant == 1 && Some(adt) == self.l.hir.result {
            self.err_trace(RuntimeFn::ErrStart, e);
        }
        v
    }

    /// Error return traces (chapter 9.3): an `Err` made, or passed on by
    /// `?`, at `e`, as the name of the function, a tab and `file:line`.
    fn err_trace(&mut self, rt: RuntimeFn, e: ExprId) {
        let loc = self.l.loc(self.body.expr(e).span);
        let text = format!("{}\t{}:{}\0", self.func.name, self.l.program.files[loc.file as usize].display, loc.line);
        let site = Operand::Const(Const::Data(self.l.program.add_data(text.into_bytes())));
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(rt), args: vec![site] });
    }

    /// The place of field `index` of variant `variant` of the enum at `p`,
    /// holding a value of the field's declared type: inside its box for a
    /// boxed field (chapter 2.6).
    pub(super) fn variant_place(&mut self, p: Place, ty: Ty, variant: usize, index: usize) -> Option<Place> {
        let (off, mty) = self.l.variant_field(ty, variant, index)?;
        let fp = p.field(off, mty);
        let vty = self.l.variant_value_ty(ty, variant, index);
        let Some(bty) = self.l.boxed_ty(ty, variant, index, vty) else { return Some(fp) };
        let (voff, vm) = self.l.field(bty, 0)?;
        let t = self.temp(MTy::Ptr);
        self.assign(t, Rvalue::Use(Operand::Copy(fp)));
        let Base::Local(tl) = t.base else { unreachable!() };
        Some(Place { base: Base::Deref(tl), offset: OBJECT_HEADER + voff, ty: vm })
    }

    fn make_variant(&mut self, adt: hir::AdtId, ty: Ty, variant: usize, fields: Vec<(usize, Val)>) -> Val {
        let mty = MTy::Agg(self.l.layout(ty));
        let t = self.temp(mty);
        let tag = self.l.tag_mty(adt);
        let k = self.int(self.l.hir.tag_value(adt, variant), tag);
        self.assign(t.field(0, tag), Rvalue::Use(k));
        for (i, v) in fields {
            if let Some((off, fty)) = self.l.variant_field(ty, variant, i) {
                let vty = self.l.variant_value_ty(ty, variant, i);
                let v = match self.l.boxed_ty(ty, variant, i, vty) {
                    Some(bty) => {
                        let indirect = self.l.hir.indirect.unwrap();
                        let b = self.new_object(indirect, bty, vec![v]);
                        self.take(b, bty)
                    }
                    None => self.take(v, vty),
                };
                self.store(t.field(off, fty), v);
            }
        }
        self.own(Val::Mem(t), ty)
    }

    // --------------------------------------------------------------- match

    /// Arms are tried in order: each tests its pattern, binding as it
    /// goes, then its guard; a failed test moves on to the next arm.
    fn match_expr(&mut self, ty: Ty, scrutinee: Option<ExprId>, arms: &[hir::Arm]) -> Val {
        let subject = scrutinee.map(|s| {
            self.open_temps();
            let v = self.expr(s);
            // A guard may change the variable matched; later arms test the
            // value as it was.
            let guard_writes = arms.iter().any(|a| a.guard.is_some_and(|g| self.may_write(g)));
            // Bindings borrow from the value; an arm that could release it
            // gets it pinned.
            let sty = self.ty(s);
            let writes = guard_writes || arms.iter().any(|a| self.may_write(a.body));
            let v = if self.l.managed(sty) {
                match writes.then(|| self.kept_subject(s)) {
                    None | Some(Kept::Still) => v,
                    Some(Kept::Alive) => self.snapshot(v),
                    Some(Kept::No) => self.pin(v, sty),
                }
            } else if guard_writes {
                self.snapshot(v)
            } else {
                v
            };
            let v = if writes {
                self.settle(v, sty)
            } else {
                self.temp_scopes.pop();
                v
            };
            let p = match v {
                Val::Mem(p) | Val::Op(Operand::Copy(p)) => Some(p),
                Val::Op(o) => {
                    let mty = self.l.mty(self.ty(s)).unwrap();
                    let t = self.temp(mty);
                    self.assign(t, Rvalue::Use(o));
                    Some(t)
                }
                Val::None => None,
            };
            (p, self.ty(s))
        });
        let result = self.l.mty(ty).map(|t| self.temp(t));
        let join = self.new_block();
        for arm in arms.iter().filter(|a| !self.never_taken(a.pat)).collect::<Vec<_>>() {
            let next = self.new_block();
            if let (Some(p), Some((place, sty))) = (arm.pat, subject) {
                self.match_pat(p, place, sty, next);
            }
            if let Some(g) = arm.guard {
                let c = self.condition(g);
                let body = self.new_block();
                self.term_to(Terminator::Branch { cond: c, then: body, els: next }, body);
            }
            self.branch(result, ty, arm.body);
            self.term_to(Terminator::Goto(join), next);
        }
        // Checked: some arm always matches.
        self.term_to(Terminator::Unreachable, join);
        let v = self.result_of(result);
        self.own(v, ty)
    }

    /// What keeps the value a `match` reads from `e` while its arms run,
    /// whatever they call: the caller for a parameter that nothing
    /// reassigns, the list for the variable of a loop over it or for an
    /// element read where it is, the object for a path of its fields. A
    /// parameter that owns what it is given may move it before then.
    fn kept_subject(&mut self, e: ExprId) -> Kept {
        if !self.func.given.is_empty() {
            return Kept::No;
        }
        if let ExprKind::Local(l) = self.body.expr(e).kind {
            let held = self.params.contains(&l) || self.lent.contains(&l) || self.borrowed.contains(&l);
            let by_ref = self.body.local(l).is_self && self.self_by_ref;
            return if held && !by_ref && self.unchanging_local(e) { Kept::Still } else { Kept::No };
        }
        if self.fixed_element(e).is_some() {
            return Kept::Still;
        }
        if self.lent_path(e) { Kept::Alive } else { Kept::No }
    }

    /// Continue in a new block if `cond` holds; otherwise go to `fail`.
    fn guard_or(&mut self, cond: Operand, fail: BlockId) {
        let ok = self.new_block();
        self.term_to(Terminator::Branch { cond, then: ok, els: fail }, ok);
    }

    /// Test `place` (of type `ty`) against a pattern, binding its names;
    /// jump to `fail` when it does not match.
    fn match_pat(&mut self, id: hir::PatId, place: Option<Place>, ty: Ty, fail: BlockId) {
        let pat = self.body.pat(id);
        let value = |p: Option<Place>| match p {
            Some(p) if p.ty.is_agg() => Val::Mem(p),
            Some(p) => Val::Op(Operand::Copy(p)),
            None => Val::None,
        };
        match &pat.kind {
            hir::PatKind::Wild => {}
            hir::PatKind::Bind(l) => {
                if let Some(p) = self.var_place(*l) {
                    self.store(p, value(place));
                }
            }
            hir::PatKind::Lit(lit) => {
                let site = self.pat_site(id);
                let k = self.lit(lit, ty);
                let eq = self.binary(site, hir::BinOp::Eq, ty, value(place), k);
                let eq = self.op(eq, MTy::I8);
                self.guard_or(eq, fail);
            }
            hir::PatKind::Range { lo, hi, inclusive } => {
                let site = self.pat_site(id);
                let lo = self.lit(lo, ty);
                let ge = self.binary(site, hir::BinOp::Ge, ty, value(place), lo);
                let ge = self.op(ge, MTy::I8);
                self.guard_or(ge, fail);
                let hi = self.lit(hi, ty);
                let op = if *inclusive { hir::BinOp::Le } else { hir::BinOp::Lt };
                let le = self.binary(site, op, ty, value(place), hi);
                let le = self.op(le, MTy::I8);
                self.guard_or(le, fail);
            }
            hir::PatKind::Variant { adt, variant, fields } => {
                let (adt, variant) = (*adt, *variant);
                let place = place.expect("enums take space");
                let tag = self.l.tag_mty(adt);
                let site = self.pat_site(id);
                let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
                let k = self.int(self.l.hir.tag_value(adt, variant), tag);
                let eq =
                    self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(place.field(0, tag)), k, site));
                self.guard_or(eq, fail);
                for (i, sub) in fields {
                    let fty = self.l.variant_value_ty(ty, variant, *i);
                    let fp = self.variant_place(place, ty, variant, *i);
                    self.match_pat(*sub, fp, fty, fail);
                }
            }
            hir::PatKind::Fields { adt, fields } if self.l.hir.adt(*adt).kind == AdtKind::Class => {
                // The fields of a class are in its object, behind the
                // pointer the place holds.
                let place = place.expect("classes that are matched take space");
                let t = self.temp(MTy::Ptr);
                self.assign(t, Rvalue::Use(Operand::Copy(place)));
                let Base::Local(tl) = t.base else { unreachable!() };
                for (i, sub) in fields {
                    let fty = self.l.field_ty(ty, *i);
                    let fp = self.l.field(ty, *i).map(|(off, mty)| Place {
                        base: Base::Deref(tl),
                        offset: OBJECT_HEADER + off,
                        ty: mty,
                    });
                    if let Some(p) = fp {
                        self.l.know_field(&mut self.func, tl, p.offset, ty, *i);
                    }
                    self.match_pat(*sub, fp, fty, fail);
                }
            }
            hir::PatKind::Fields { fields, .. } => {
                let place = place.expect("values that are matched take space");
                for (i, sub) in fields {
                    let fty = self.l.field_ty(ty, *i);
                    let fp = self.l.field(ty, *i).map(|(off, mty)| place.field(off, mty));
                    self.match_pat(*sub, fp, fty, fail);
                }
            }
            hir::PatKind::Null => {
                let place = place.expect("nullable values take space");
                let some = self.some_flag(value(Some(place)), ty);
                let ok = self.new_block();
                self.term_to(Terminator::Branch { cond: some, then: fail, els: ok }, ok);
            }
            hir::PatKind::Some(sub) => {
                let place = place.expect("nullable values take space");
                let some = self.some_flag(value(Some(place)), ty);
                self.guard_or(some, fail);
                let inner = self.l.tys.inner(ty).unwrap();
                let p = self.payload_place(place, ty);
                self.match_pat(*sub, p, inner, fail);
            }
            hir::PatKind::Type { target, bind } => {
                let test = self.type_test(value(place), ty, *target);
                self.guard_or(test, fail);
                if let Some(l) = bind
                    && let Some(p) = self.var_place(*l)
                {
                    let d = self.downcast(value(place), ty, *target);
                    self.store(p, d);
                }
            }
            hir::PatKind::List { before, after, rest, whole } => {
                let Val::Op(list) = value(place) else { unreachable!("lists are pointers") };
                let elem = self.l.list_elem(ty).expect("list patterns match lists");
                let site = self.pat_site(id);
                let len = self.list_len(list);
                let want = self.int((before.len() + after.len()) as i64, MTy::I64);
                let op = if *rest { BinOp::Ge } else { BinOp::Eq };
                let num = Num::Int { bits: 64, signed: false };
                let ok = self.compute(MTy::I8, Rvalue::Bin(op, num, len, want, site));
                self.guard_or(ok, fail);
                for (i, sub) in before.iter().enumerate() {
                    let index = self.int(i as i64, MTy::Ptr);
                    let ep = self.elem_place(list, index, elem);
                    self.match_pat(*sub, ep, elem, fail);
                }
                for (j, sub) in after.iter().enumerate() {
                    let back = self.int((after.len() - j) as i64, MTy::I64);
                    let index = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, num, len, back, site));
                    let ep = self.elem_place(list, index, elem);
                    self.match_pat(*sub, ep, elem, fail);
                }
                if let Some(l) = whole
                    && let Some(p) = self.var_place(*l)
                {
                    self.store(p, Val::Op(list));
                }
            }
            hir::PatKind::Or(alts) => {
                let ok = self.new_block();
                for (i, alt) in alts.iter().enumerate() {
                    let last = i + 1 == alts.len();
                    let next = if last { fail } else { self.new_block() };
                    self.match_pat(*alt, place, ty, next);
                    self.term_to(Terminator::Goto(ok), if last { ok } else { next });
                }
            }
        }
    }

    fn pat_site(&mut self, id: hir::PatId) -> Site {
        let loc = self.l.loc(self.body.pat(id).span);
        let text = format!("{}:{}", self.l.program.files[loc.file as usize].display, loc.line);
        self.l.program.add_data(text.into_bytes())
    }

    fn builtin(&mut self, e: ExprId, b: hir::Builtin, args: &[ExprId]) -> Val {
        match b {
            hir::Builtin::Print => {
                let v = self.expr(args[0]);
                let v = self.held_for_text(v, args[0]);
                let s = self.show(v, self.ty(args[0]));
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::Print),
                    args: vec![Operand::Addr(s)],
                });
                Val::None
            }
            hir::Builtin::WaitUntil => self.wait_until(args[0], args[1]),
            hir::Builtin::Tag => {
                let ty = self.ty(args[0]);
                let v = self.expr(args[0]);
                let (adt, _) = self.l.tys.adt_of(ty).expect("checked: an enum");
                let mty = self.l.mty(ty).unwrap();
                let tag = self.l.tag_mty(adt);
                let p = self.mem(v, mty);
                let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
                let site = self.l.program.add_data(Vec::new());
                let to = Num::Int { bits: 64, signed: true };
                Val::Op(
                    self.compute(MTy::I64, Rvalue::Cast { from: num, to, value: Operand::Copy(p.field(0, tag)), site }),
                )
            }
            hir::Builtin::ToC => self.c_string(true, args[0]),
            hir::Builtin::FromC => self.c_string(false, args[0]),
            hir::Builtin::Address => {
                let ty = self.ty(args[0]);
                // A list's address is its block's, for the runtime's use
                // (huge pages under `Bytes.allocate`): 0 when empty.
                if !self.l.is_class(ty) && self.l.list_elem(ty).is_none() {
                    // Only a class instance has an identity: an identity
                    // collection of values fails when it is first used.
                    let shown = self.l.hir.show_with(&self.l.tys, ty);
                    let s = self.str_lit(&format!("`{shown}` is not a class: only class instances have an identity"));
                    let site = self.site(e);
                    self.term(Terminator::Fail { message: Operand::Addr(s), site });
                    return Val::None;
                }
                let v = self.expr(args[0]);
                let p = self.op(v, MTy::Ptr);
                // The keys of the identity collections, which decide when a
                // map with weak keys sweeps. Everywhere else in the library
                // it is where a block is, for the runtime's use.
                let named = self.l.is_class(ty) && self.in_package("std.collections");
                Val::Op(self.identity(p, named))
            }
            hir::Builtin::Identity => {
                let v = self.expr(args[0]);
                let p = self.op(v, MTy::Ptr);
                let x = self.identity(p, true);
                let out = self.temp(MTy::Agg(STRING));
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::FmtHex),
                    args: vec![Operand::Addr(out), x],
                });
                self.own(Val::Mem(out), Ty::Str)
            }
            hir::Builtin::Fail => {
                let v = self.expr(args[0]);
                let s = self.mem(v, MTy::Agg(STRING));
                let site = self.site(e);
                self.term(Terminator::Fail { message: Operand::Addr(s), site });
                Val::None
            }
            // A check of the compiler's own that every call proves.
            hir::Builtin::Require if self.proved(e) => Val::None,
            hir::Builtin::Require if self.always(args[0], true) => Val::None,
            hir::Builtin::Require | hir::Builtin::Assert => {
                let c = self.expr(args[0]);
                let c = self.op(c, MTy::I8);
                let (ok, bad) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: c, then: ok, els: bad }, bad);
                let site = self.site(e);
                match args.get(1) {
                    Some(m) => {
                        // The failure's handler releases the message; the
                        // code after the failure never does.
                        self.open_temps();
                        let v = self.expr(*m);
                        let s = self.mem(v, MTy::Agg(STRING));
                        self.term_to(Terminator::Fail { message: Operand::Addr(s), site }, ok);
                        self.forget_temps();
                    }
                    None => {
                        let kind = if b == hir::Builtin::Assert { TrapKind::Assertion } else { TrapKind::Requirement };
                        self.term_to(Terminator::Trap { kind, site }, ok);
                    }
                }
                Val::None
            }
            hir::Builtin::Convert => {
                let v = self.expr(args[0]);
                let (from, to) = (self.l.num(self.ty(args[0])), self.l.num(self.ty(e)));
                if from == to {
                    return v;
                }
                let value = self.op(v, from.mty());
                let site = self.site_of(e, e);
                let out = self.compute(to.mty(), Rvalue::Cast { from, to, value, site });
                if self.ty(e) == Ty::Char {
                    // A Unicode scalar value: at most 0x10FFFF, and not a
                    // surrogate, 0xD800 to 0xDFFF.
                    let u = Num::Int { bits: 32, signed: false };
                    let max = self.int(0x10FFFF, MTy::I32);
                    let low = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, u, out, max, site));
                    let first = self.int(0xD800, MTy::I32);
                    let below = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, u, out, first, site));
                    let last = self.int(0xDFFF, MTy::I32);
                    let above = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, u, out, last, site));
                    let byte = Num::Int { bits: 8, signed: false };
                    let not_sur = self.compute(MTy::I8, Rvalue::Bin(BinOp::Or, byte, below, above, site));
                    let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, low, not_sur, site));
                    let (good, bad) = (self.new_block(), self.new_block());
                    self.term_to(Terminator::Branch { cond: ok, then: good, els: bad }, bad);
                    self.term_to(Terminator::Trap { kind: TrapKind::LossyConversion, site }, good);
                }
                Val::Op(out)
            }
            hir::Builtin::ByteCount => {
                let v = self.expr(args[0]);
                let s = self.mem(v, MTy::Agg(STRING));
                let len = Operand::Copy(s.field(self.l.program.ptr_bytes, MTy::Ptr));
                let from = self.l.ptr_num();
                let to = Num::Int { bits: 64, signed: true };
                if from == (Num::Int { bits: 64, signed: false }) && self.l.program.ptr_bytes == 8 {
                    // Lengths never reach 2^63; the bits are the same.
                    return Val::Op(self.compute(MTy::I64, Rvalue::Use(len)));
                }
                let site = self.site(e);
                Val::Op(self.compute(MTy::I64, Rvalue::Cast { from, to, value: len, site }))
            }
            hir::Builtin::Intrinsic => unreachable!("an intrinsic is a whole body"),
            hir::Builtin::CharCount => {
                let v = self.expr(args[0]);
                let s = self.mem(v, MTy::Agg(STRING));
                let out = self.temp(MTy::I64);
                self.push(Stmt::Call {
                    dest: Some(out),
                    callee: Callee::Runtime(RuntimeFn::StrCount),
                    args: vec![Operand::Addr(s)],
                });
                Val::Op(Operand::Copy(out))
            }
        }
    }

    /// `x.sqrt()` on a float.
    /// The prelude's `__sameType<A, B>()`: whether the two type arguments
    /// of this instance are one type, a constant of the instance. A generic
    /// function uses it to take a faster path for one type (sorting `Int`s
    /// by radix); the other path is dead code in each instance.
    fn same_type_intrinsic(&mut self) {
        let same = self.targs.len() == 2 && self.targs[0] == self.targs[1];
        if let Some(ret) = self.func.ret_local {
            let v = self.int(i64::from(same), MTy::I8);
            self.assign(Place::local(ret, MTy::I8), Rvalue::Use(v));
        }
        self.term(Terminator::Return);
    }

    /// The prelude's `__shareable<T>()`: whether the type argument of this
    /// instance is safe to share between fibers, a constant of the instance.
    fn shareable_intrinsic(&mut self) {
        let safe = self.l.hir.shareable_with(&mut self.l.tys, self.targs[0]);
        if let Some(ret) = self.func.ret_local {
            let v = self.int(i64::from(safe), MTy::I8);
            self.assign(Place::local(ret, MTy::I8), Rvalue::Use(v));
        }
        self.term(Terminator::Return);
    }

    /// What the prelude's `__mayClose<T>()` and `__counted<T>()` answer for
    /// the type argument of this instance.
    fn type_intrinsic(&mut self, name: &str) {
        let yes = self.l.about_type(name, self.targs[0]).unwrap_or(false);
        if let Some(ret) = self.func.ret_local {
            let v = self.int(i64::from(yes), MTy::I8);
            self.assign(Place::local(ret, MTy::I8), Rvalue::Use(v));
        }
        self.term(Terminator::Return);
    }

    /// The prelude's `__typeKey<T>()`: a text naming the type argument of
    /// this instance, the same for one type and different for two.
    fn type_key_intrinsic(&mut self) {
        let ty = self.targs[0];
        let key = format!("{}#{ty:?}", self.l.show(ty));
        if let Some(ret) = self.func.ret_local {
            let s = self.str_lit(&key);
            let m = self.func.locals[ret.0 as usize];
            self.store(Place::local(ret, m), rc::at(s));
        }
        self.term(Terminator::Return);
    }

    /// The prelude's `__as<A, B>(x)`: `x` as a `B`, which it is when
    /// `__sameType<A, B>()` holds; only ever reached on that path.
    fn as_intrinsic(&mut self) {
        let p = self.body.params[0];
        let ty = self.local_tys[p.0 as usize];
        if let (Some(l), Some(r)) = (self.locals[p.0 as usize], self.func.ret_local) {
            let m = self.func.locals[l.0 as usize];
            let v = self.take(rc::at(Place::local(l, m)), ty);
            let rm = self.func.locals[r.0 as usize];
            self.store(Place::local(r, rm), v);
        }
        self.term(Terminator::Return);
    }

    /// The bits of a float as an `Int` and back (`__f64Bits`,
    /// `__f64FromBits` and the `f32` forms): stored through eight bytes of
    /// the stack in one type and read in the other, zeroed first so an
    /// `f32`'s bits read as a non-negative `Int` (every target is
    /// little-endian).
    fn bits_intrinsic(&mut self, name: &str) {
        let l = self.locals[self.body.params[0].0 as usize].expect("a number");
        let (from, to) = match name {
            "__f64Bits" => (MTy::F64, MTy::I64),
            "__f64FromBits" => (MTy::I64, MTy::F64),
            "__f32Bits" => (MTy::F32, MTy::I64),
            _ => (MTy::I64, MTy::F32),
        };
        let layout = self.l.bits_layout();
        let t = self.temp(MTy::Agg(layout));
        self.assign(t.field(0, MTy::I64), Rvalue::Use(self.int(0, MTy::I64)));
        self.assign(t.field(0, from), Rvalue::Use(Operand::Copy(Place::local(l, from))));
        let r = self.compute(to, Rvalue::Use(Operand::Copy(t.field(0, to))));
        if let Some(ret) = self.func.ret_local {
            self.assign(Place::local(ret, to), Rvalue::Use(r));
        }
        self.term(Terminator::Return);
    }

    /// `a.wrappingAdd(b)`, `wrappingSub` and `wrappingMul` on an integer
    /// type (2.2): the operation that wraps around instead of failing.
    fn wrapping_intrinsic(&mut self, name: &str) {
        let a = self.locals[self.body.params[0].0 as usize].expect("an integer");
        let b = self.locals[self.body.params[1].0 as usize].expect("an integer");
        let ty = self.local_tys[self.body.params[0].0 as usize];
        let num = self.l.num(ty);
        let op = match name.rsplit('.').next() {
            Some("wrappingAdd") => BinOp::AddWrap,
            Some("wrappingSub") => BinOp::SubWrap,
            _ => BinOp::MulWrap,
        };
        let x = Operand::Copy(Place::local(a, num.mty()));
        let y = Operand::Copy(Place::local(b, num.mty()));
        let site = self.l.program.add_data(Vec::new());
        let r = self.compute(num.mty(), Rvalue::Bin(op, num, x, y, site));
        if let Some(ret) = self.func.ret_local {
            self.assign(Place::local(ret, num.mty()), Rvalue::Use(r));
        }
        self.term(Terminator::Return);
    }

    fn sqrt_intrinsic(&mut self) {
        let l = self.locals[self.body.params[0].0 as usize].expect("a float");
        let ty = self.local_tys[self.body.params[0].0 as usize];
        let num = self.l.num(ty);
        let x = Operand::Copy(Place::local(l, num.mty()));
        let site = self.l.program.add_data(Vec::new());
        let r = self.compute(num.mty(), Rvalue::Un(UnOp::Sqrt, num, x, site));
        if let Some(ret) = self.func.ret_local {
            self.assign(Place::local(ret, num.mty()), Rvalue::Use(r));
        }
        self.term(Terminator::Return);
    }

    /// `a.add(b)` on a primitive `Self`, for a call through a bound.
    fn primitive_operator(
        &mut self,
        trait_: hir::TraitId,
        targs: &[Ty],
        receiver: Option<ExprId>,
        args: &[(usize, ExprId)],
    ) -> Option<Val> {
        let g = self.l.hir.trait_def(trait_).generics.len();
        let self_ty = targs[g];
        let tr = hir::TraitRef { trait_, args: targs[..g].to_vec() };
        let op = self.l.hir.primitive_operator(self_ty, &tr)?;
        let recv = receiver?;
        let a = self.expr(recv);
        let site = self.site(recv);
        Some(match op {
            hir::Operator::Bin(op) => {
                let a = if self.l.managed(self_ty) { self.pin(a, self_ty) } else { a };
                let b = self.expr(args[0].1);
                self.binary(site, op, self_ty, a, b)
            }
            hir::Operator::Un(op) => {
                let num = self.l.num(self_ty);
                let o = self.op(a, num.mty());
                let rv = match op {
                    hir::UnOp::Neg => Rvalue::Un(UnOp::Neg, num, o, site),
                    _ => Rvalue::Un(UnOp::Not, num, o, site),
                };
                Val::Op(self.compute(num.mty(), rv))
            }
        })
    }

    fn unary(&mut self, e: ExprId, op: hir::UnOp, a: ExprId) -> Val {
        let ty = self.ty(a);
        let num = self.l.num(ty);
        let v = self.expr(a);
        let o = self.op(v, num.mty());
        let site = self.site_of(e, e);
        let rv = match op {
            hir::UnOp::Not => Rvalue::Bin(BinOp::Xor, num, o, self.int(1, MTy::I8), site),
            hir::UnOp::Neg => Rvalue::Un(UnOp::Neg, num, o, site),
            hir::UnOp::BitNot => Rvalue::Un(UnOp::Not, num, o, site),
        };
        Val::Op(self.compute(num.mty(), rv))
    }

    /// `while cond { body }` as written.
    fn plain_while(&mut self, cond: ExprId, body: ExprId) {
        let restore = self.begin_in_place(&[cond, body], &[]);
        let (head, body_b, exit) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let c = self.condition(cond);
        self.term_to(Terminator::Branch { cond: c, then: body_b, els: exit }, body_b);
        self.loop_body(head, exit, body);
        self.term_to(Terminator::Goto(head), exit);
        self.end_in_place(restore);
    }

    fn binary(&mut self, site: Site, op: hir::BinOp, ty: Ty, a: Val, b: Val) -> Val {
        let structural = matches!(ty, Ty::Nullable(_))
            || self.l.list_elem(ty).is_some()
            || self.l.tys.adt_of(ty).is_some_and(|(adt, _)| {
                let def = self.l.hir.adt(adt);
                def.kind == AdtKind::Value
                    || def.variants.iter().any(|v| !v.fields.is_empty())
                    || self.l.hir.eq_methods.contains_key(&adt)
            });
        if structural && matches!(op, hir::BinOp::Eq | hir::BinOp::Ne) {
            let eq = self.equal(a, b, ty);
            if op == hir::BinOp::Eq {
                return Val::Op(eq);
            }
            let num = Num::Int { bits: 8, signed: false };
            let one = self.int(1, MTy::I8);
            return Val::Op(self.compute(MTy::I8, Rvalue::Bin(BinOp::Xor, num, eq, one, site)));
        }
        if let Some((adt, _)) = self.l.tys.adt_of(ty)
            && self.l.hir.adt(adt).kind == AdtKind::Enum
        {
            // Checked: `==` and `!=` on an enum without fields compare tags.
            let mty = self.l.mty(ty).unwrap();
            let tag = self.l.tag_mty(adt);
            let (pa, pb) = (self.mem(a, mty), self.mem(b, mty));
            let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
            let (ta, tb) = (Operand::Copy(pa.field(0, tag)), Operand::Copy(pb.field(0, tag)));
            return Val::Op(self.compute(MTy::I8, Rvalue::Bin(cmp_op(op), num, ta, tb, site)));
        }
        if ty == Ty::Str {
            let s = MTy::Agg(STRING);
            let (pa, pb) = (self.mem(a, s), self.mem(b, s));
            return match op {
                hir::BinOp::Add => Val::Mem(self.concat(pa, pb)),
                hir::BinOp::Eq | hir::BinOp::Ne => {
                    let eq = self.temp(MTy::I8);
                    self.push(Stmt::Call {
                        dest: Some(eq),
                        callee: Callee::Runtime(RuntimeFn::StrEq),
                        args: vec![Operand::Addr(pa), Operand::Addr(pb)],
                    });
                    if op == hir::BinOp::Eq {
                        return Val::Op(Operand::Copy(eq));
                    }
                    let num = Num::Int { bits: 8, signed: false };
                    let one = self.int(1, MTy::I8);
                    Val::Op(self.compute(MTy::I8, Rvalue::Bin(BinOp::Xor, num, Operand::Copy(eq), one, site)))
                }
                _ => {
                    let c = self.temp(MTy::I32);
                    self.push(Stmt::Call {
                        dest: Some(c),
                        callee: Callee::Runtime(RuntimeFn::StrCmp),
                        args: vec![Operand::Addr(pa), Operand::Addr(pb)],
                    });
                    let num = Num::Int { bits: 32, signed: true };
                    let zero = self.int(0, MTy::I32);
                    Val::Op(self.compute(MTy::I8, Rvalue::Bin(cmp_op(op), num, Operand::Copy(c), zero, site)))
                }
            };
        }
        // `a ** b` in generic code whose `T` is a float here: the
        // prelude's `pow`, as the checker makes of `**` on a float.
        if op == hir::BinOp::Pow
            && let Some(f) = self.l.hir.float_pow(ty)
        {
            let mty = self.l.mty(ty).expect("a float has a machine type");
            let args = vec![self.arg(a, mty), self.arg(b, mty)];
            let out = self.temp(mty);
            let callee = Callee::Func(self.l.func_id(f, Vec::new()));
            self.push(Stmt::Call { dest: Some(out), callee, args });
            return Val::Op(Operand::Copy(out));
        }
        let num = self.l.num(ty);
        let (oa, ob) = (self.op(a, num.mty()), self.op(b, num.mty()));
        let mop = match op {
            hir::BinOp::Pow => return Val::Op(self.pow(num, oa, ob, site)),
            hir::BinOp::Rem if matches!(num, Num::Float { .. }) => {
                let rt = if num == (Num::Float { bits: 32 }) { RuntimeFn::RemF32 } else { RuntimeFn::RemF64 };
                let out = self.temp(num.mty());
                self.push(Stmt::Call { dest: Some(out), callee: Callee::Runtime(rt), args: vec![oa, ob] });
                return Val::Op(Operand::Copy(out));
            }
            hir::BinOp::Add if self.unchecked(num) => BinOp::AddWrap,
            hir::BinOp::Sub if self.unchecked(num) => BinOp::SubWrap,
            hir::BinOp::Mul if self.unchecked(num) => BinOp::MulWrap,
            hir::BinOp::Add => BinOp::Add,
            hir::BinOp::Sub => BinOp::Sub,
            hir::BinOp::Mul => BinOp::Mul,
            hir::BinOp::Div => BinOp::Div,
            hir::BinOp::Rem => BinOp::Rem,
            hir::BinOp::BitAnd => BinOp::And,
            hir::BinOp::BitOr => BinOp::Or,
            hir::BinOp::BitXor => BinOp::Xor,
            hir::BinOp::Shl => BinOp::Shl,
            hir::BinOp::Shr => BinOp::Shr,
            hir::BinOp::Identical => BinOp::Eq,
            hir::BinOp::NotIdentical => BinOp::Ne,
            cmp => cmp_op(cmp),
        };
        let result = if mop.is_comparison() { MTy::I8 } else { num.mty() };
        let computes = matches!(mop, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem);
        let whole = num == Num::Int { bits: 64, signed: true };
        let site = if self.in_range && computes && whole { crate::PROVED } else { site };
        Val::Op(self.compute(result, Rvalue::Bin(mop, num, oa, ob, site)))
    }

    /// `base ** exp` by repeated squaring, with every product checked.
    fn pow(&mut self, num: Num, base: Operand, exp: Operand, site: Site) -> Operand {
        let ty = num.mty();
        let Num::Int { signed, .. } = num else { unreachable!("checked: integer power") };
        let r = self.temp(ty);
        let b = self.temp(ty);
        let x = self.temp(ty);
        let one = self.int(1, ty);
        let zero = self.int(0, ty);
        self.assign(r, Rvalue::Use(one));
        self.assign(b, Rvalue::Use(base));
        self.assign(x, Rvalue::Use(exp));
        if signed {
            let neg = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(x), zero, site));
            let (bad, ok) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: neg, then: bad, els: ok }, bad);
            self.term_to(Terminator::Trap { kind: TrapKind::NegativeExponent, site }, ok);
        }
        let (head, mul, step, square, done) =
            (self.new_block(), self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let bit = self.compute(ty, Rvalue::Bin(BinOp::And, num, Operand::Copy(x), one, site));
        let odd = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, num, bit, zero, site));
        self.term_to(Terminator::Branch { cond: odd, then: mul, els: step }, mul);
        self.assign(r, Rvalue::Bin(BinOp::Mul, num, Operand::Copy(r), Operand::Copy(b), site));
        self.term_to(Terminator::Goto(step), step);
        self.assign(x, Rvalue::Bin(BinOp::Shr, num, Operand::Copy(x), one, site));
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ne, num, Operand::Copy(x), zero, site));
        self.term_to(Terminator::Branch { cond: more, then: square, els: done }, square);
        self.assign(b, Rvalue::Bin(BinOp::Mul, num, Operand::Copy(b), Operand::Copy(b), site));
        self.term_to(Terminator::Goto(head), done);
        Operand::Copy(r)
    }

    fn logic(&mut self, op: hir::Logic, a: ExprId, b: ExprId) -> Val {
        // A side whose answer is known, and that does nothing else.
        let neutral = matches!(op, hir::Logic::And);
        if self.known_bool(b) == Some(neutral) {
            return self.expr(a);
        }
        let first = self.decided(a);
        if first == Some(!neutral) {
            return Val::Op(self.int(!neutral as i64, MTy::I8));
        }
        let result = self.temp(MTy::I8);
        if first.is_some() {
            self.branch_into(Some(result), Ty::Bool, |f| f.expr(b));
            return Val::Op(Operand::Copy(result));
        }
        let ca = self.condition(a);
        let (rhs, short, join) = (self.new_block(), self.new_block(), self.new_block());
        let (then, els) = match op {
            hir::Logic::And => (rhs, short),
            hir::Logic::Or => (short, rhs),
        };
        self.term_to(Terminator::Branch { cond: ca, then, els }, rhs);
        self.branch_into(Some(result), Ty::Bool, |f| f.expr(b));
        self.term_to(Terminator::Goto(join), short);
        let k = self.int(matches!(op, hir::Logic::Or) as i64, MTy::I8);
        self.assign(result, Rvalue::Use(k));
        self.term_to(Terminator::Goto(join), join);
        Val::Op(Operand::Copy(result))
    }

    /// Whether `e` holds, when that is known as this instance is lowered:
    /// a literal, a comparison of size parameters and numbers, the
    /// prelude's `__sameType`, a test the facts settle, and those joined
    /// by `and`, `or` and `not`.
    /// None of them does anything but give its value.
    fn known_bool(&mut self, e: ExprId) -> Option<bool> {
        if let Some(answer) = self.quiet_answer(e) {
            return Some(answer);
        }
        match &self.body.expr(e).kind {
            ExprKind::Lit(hir::Lit::Bool(b)) => Some(*b),
            ExprKind::Unary(hir::UnOp::Not, a) => {
                let a = *a;
                self.known_bool(a).map(|b| !b)
            }
            ExprKind::Logic(op, a, b) => {
                let (op, a, b) = (*op, *a, *b);
                let (x, y) = (self.known_bool(a), self.known_bool(b));
                match (op, x, y) {
                    (hir::Logic::And, Some(false), _) => Some(false),
                    (hir::Logic::And, Some(true), y) => y,
                    (hir::Logic::Or, Some(true), _) => Some(true),
                    (hir::Logic::Or, Some(false), y) => y,
                    _ => None,
                }
            }
            ExprKind::Binary(op, a, b) => {
                let (op, a, b) = (*op, *a, *b);
                let (x, y) = (self.known_int(a)?, self.known_int(b)?);
                match op {
                    hir::BinOp::Eq => Some(x == y),
                    hir::BinOp::Ne => Some(x != y),
                    hir::BinOp::Lt => Some(x < y),
                    hir::BinOp::Le => Some(x <= y),
                    hir::BinOp::Gt => Some(x > y),
                    hir::BinOp::Ge => Some(x >= y),
                    _ => None,
                }
            }
            ExprKind::Call { func, receiver: None, args, targs, .. } if args.is_empty() && targs.len() == 2 => {
                let def = self.l.hir.func(*func);
                if !matches!(def.kind, FuncKind::Free) || def.name != "__sameType" {
                    return None;
                }
                let (a, b) = (targs[0], targs[1]);
                let a = self.l.tys.subst(a, &self.subst);
                let b = self.l.tys.subst(b, &self.subst);
                Some(a == b)
            }
            ExprKind::Call { func, receiver: None, args, targs, .. } if args.is_empty() && targs.len() == 1 => {
                let def = self.l.hir.func(*func);
                if !matches!(def.kind, FuncKind::Free) {
                    return None;
                }
                let of = self.l.tys.subst(targs[0], &self.subst);
                self.l.about_type(&def.name, of)
            }
            // A constant, which the compiler worked out: its body is its
            // value.
            ExprKind::Call { func, receiver: None, args, targs, .. } if args.is_empty() && targs.is_empty() => {
                let body = self.l.hir.func(*func).body.as_ref()?;
                match &body.expr(body.root?).kind {
                    ExprKind::Lit(hir::Lit::Bool(b)) => Some(*b),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The number `e` is, when it is a literal or a size parameter.
    fn known_int(&mut self, e: ExprId) -> Option<i128> {
        match &self.body.expr(e).kind {
            ExprKind::Lit(hir::Lit::Int(n)) => Some(*n),
            ExprKind::SizeParam(p) => match self.l.tys.subst(Ty::Param(*p), &self.subst) {
                Ty::Size(n) => Some(i128::from(n)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The branch `e` of an `if` or a `match` of type `ty`, into `result`.
    fn branch(&mut self, result: Option<Place>, ty: Ty, e: ExprId) {
        self.branch_into(result, ty, |f| {
            if result.is_none() {
                f.unread(e);
            }
            f.expr(e)
        });
    }

    fn if_expr(&mut self, ty: Ty, cond: ExprId, then: ExprId, els: Option<ExprId>) -> Val {
        // A condition known for this instance: only the branch taken is
        // lowered, so that what the other one calls is not made an
        // instance of (a kernel for each size of a vector register, of
        // which a type uses one).
        if let Some(known) = self.decided(cond) {
            let result = self.l.mty(ty).map(|t| self.temp(t));
            if known {
                self.branch(result, ty, then);
            } else if let Some(e) = els {
                self.branch(result, ty, e);
            }
            let v = self.result_of(result);
            return self.own(v, ty);
        }
        let c = self.condition(cond);
        let result = self.l.mty(ty).map(|t| self.temp(t));
        let (tb, eb, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: c, then: tb, els: eb }, tb);
        self.branch(result, ty, then);
        self.term_to(Terminator::Goto(join), eb);
        if let Some(e) = els {
            self.branch(result, ty, e);
        }
        self.term_to(Terminator::Goto(join), join);
        let v = self.result_of(result);
        self.own(v, ty)
    }

    fn for_range(&mut self, var: hir::LocalId, start: ExprId, end: ExprId, inclusive: bool, body: ExprId) {
        if !inclusive && self.int_sum_range(var, start, end, body) {
            return;
        }
        if self.fill_loop(var, filled::Turns::Range(start, end, inclusive), body) {
            return;
        }
        let ty = self.ty(start);
        let num = self.l.num(ty);
        let mty = num.mty();
        let i = match self.locals[var.0 as usize] {
            Some(l) => Place::local(l, mty),
            None => self.temp(mty),
        };
        self.open_temps();
        let vals = self.eval_list(&[start, end]);
        let restore = self.begin_in_place(&[body], &[]);
        let s = self.op(vals[0], mty);
        self.assign(i, Rvalue::Use(s));
        let e = self.op(vals[1], mty);
        let last = self.temp(mty);
        self.assign(last, Rvalue::Use(e));
        self.close_temps();
        let site = self.site(start);
        let plan = self.affine_plan(var, Some(start), end, body, None, inclusive);
        if plan.is_empty() {
            let nest = if ty == Ty::INT { self.nest(var, body) } else { None };
            if let Some(nest) = nest {
                let first = self.compute(mty, Rvalue::Use(Operand::Copy(i)));
                let mut end = self.compute(mty, Rvalue::Use(Operand::Copy(last)));
                if !inclusive {
                    let none = self.l.program.add_data(Vec::new());
                    let one = self.int(1, mty);
                    end = self.compute(mty, Rvalue::Bin(BinOp::SubWrap, num, end, one, none));
                }
                let ok = self.nest_test(&nest, var, first, end);
                self.nest_twice(nest, ok, &mut |f| f.range_loop(i, last, num, site, inclusive, 1, body));
            } else {
                self.range_loop(i, last, num, site, inclusive, 1, body);
            }
        } else if self.trusts(&plan) {
            self.trusted_loop(
                &plan,
                var,
                i,
                last,
                &mut |f| f.range_loop(i, last, num, site, inclusive, 1, body),
                inclusive,
                Some((body, false)),
            );
        } else {
            // The loop twice: without the index checks a test before it
            // proves, and as written for when the test does not hold.
            let end_in = self.expr_span(end);
            let (ok, proven) = self.affine_begin(&plan, (var, i), (last, end_in), inclusive);
            let sums = self.row_sums((&plan, &proven), body, (var, i, last), (inclusive, false), ok);
            let (fast, slow, done) = (self.new_block(), self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: sums.unwrap_or(ok), then: fast, els: slow }, fast);
            let outer = std::mem::replace(&mut self.proven, proven);
            let sure = self.in_range;
            self.in_range |= sums.is_some();
            self.carry_start();
            self.range_loop(i, last, num, site, inclusive, 1, body);
            self.in_range = sure;
            self.proven = outer;
            self.term_to(Terminator::Goto(done), slow);
            self.range_loop(i, last, num, site, inclusive, 1, body);
            self.term_to(Terminator::Goto(done), done);
        }
        self.end_in_place(restore);
    }

    /// `while j < end { ..; j += 1 }` whose indices `plan` proves in range
    /// (`affine::counted_while`): the loop over `j..<end` on `j` itself,
    /// written twice as [`Self::for_range`] writes a `for`. `while
    /// j + width <= end { ..; j += step }` is the loop while `j` is below
    /// `end - (width - 1)`, when neither is near the ends of `Int`.
    fn counted_loop(&mut self, counted: &affine::Counted, cond: ExprId, body: ExprId) {
        let affine::Counted { var, end, wide, ref plan } = *counted;
        let num = Num::Int { bits: 64, signed: true };
        let Some(i) = self.var_place(var) else { unreachable!("checked by `counted_while`") };
        let e = self.expr(end);
        let restore = self.begin_in_place(&[body], &[]);
        let e = self.op(e, MTy::I64);
        let last = self.temp(MTy::I64);
        let mut last_in = self.expr_span(end);
        if let Some((width, _)) = wide {
            let site = self.l.program.add_data(Vec::new());
            let less = self.int(width - 1, MTy::I64);
            self.assign(last, Rvalue::Bin(BinOp::SubWrap, num, e, less, site));
            let less = i128::from(width - 1);
            last_in = (last_in.0 - less, last_in.1 - less);
        } else {
            self.assign(last, Rvalue::Use(e));
        }
        let site = self.site(cond);
        if self.trusts(plan) {
            let outer_skip = self.skip_last.replace(body);
            let by = wide.map_or(1, |w| w.1);
            let row = wide.is_none().then_some((body, true));
            self.trusted_loop(
                plan,
                var,
                i,
                last,
                &mut |f| f.range_loop(i, last, num, site, false, by, body),
                false,
                row,
            );
            self.skip_last = outer_skip;
            self.end_in_place(restore);
            return;
        }
        // Where `end` is so low that `last` wrapped, it is above every count,
        // and the tests, which ask of some index that follows `j` that
        // `last` is not, send it to the loop as written. Below `last`, `j`
        // is then far from the end of `Int` too.
        let none = self.if_a_turn(i, last);
        let (ok, proven) = self.affine_begin(plan, (var, i), (last, last_in), false);
        let sums = match wide {
            Some(_) => None,
            None => self.row_sums((plan, &proven), body, (var, i, last), (false, true), ok),
        };
        let (fast, other) = (self.new_block(), self.new_block());
        let (slow, done) = if wide.is_some() { (none, other) } else { (other, none) };
        self.term_to(Terminator::Branch { cond: sums.unwrap_or(ok), then: fast, els: slow }, fast);
        let outer_skip = self.skip_last.replace(body);
        let outer = std::mem::replace(&mut self.proven, proven);
        let sure = self.in_range;
        self.in_range |= sums.is_some();
        self.carry_start();
        self.range_loop(i, last, num, site, false, wide.map_or(1, |w| w.1), body);
        self.in_range = sure;
        self.proven = outer;
        self.term_to(Terminator::Goto(done), slow);
        if wide.is_some() {
            self.skip_last = outer_skip;
            self.plain_while(cond, body);
        } else {
            self.range_loop(i, last, num, site, false, 1, body);
            self.skip_last = outer_skip;
        }
        self.term_to(Terminator::Goto(done), done);
        self.end_in_place(restore);
    }

    /// The loop that `write` makes, its accesses proven in range before a
    /// loop around it (`nest`). `row`: its body, when it goes on by one, and
    /// whether that ends with the step, for what its sums are (`carried`).
    fn trusted_loop(
        &mut self,
        plan: &[affine::Access],
        var: hir::LocalId,
        i: Place,
        last: Place,
        write: &mut dyn FnMut(&mut Self),
        inclusive: bool,
        row: Option<(ExprId, bool)>,
    ) {
        let nowhere = (i128::from(i64::MIN), i128::from(i64::MAX));
        let (_, proven) = self.affine_begin(plan, (var, i), (last, nowhere), inclusive);
        // An element carried from turn to turn is read before the first,
        // which must then run.
        let carries = self.carries(&proven);
        let done = carries.then(|| {
            let num = Num::Int { bits: 64, signed: true };
            let site = self.l.program.add_data(Vec::new());
            let below = if inclusive { BinOp::Le } else { BinOp::Lt };
            let runs = self.compute(MTy::I8, Rvalue::Bin(below, num, Operand::Copy(i), Operand::Copy(last), site));
            let (start, done) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: runs, then: start, els: done }, start);
            done
        });
        let yes = self.int(1, MTy::I8);
        let sums =
            row.and_then(|(body, step)| self.row_sums((plan, &proven), body, (var, i, last), (inclusive, step), yes));
        let outer = std::mem::replace(&mut self.proven, proven);
        if let Some(ok) = sums {
            let (fast, slow, end) = (self.new_block(), self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: ok, then: fast, els: slow }, fast);
            let sure = std::mem::replace(&mut self.in_range, true);
            self.carry_start();
            write(self);
            self.in_range = sure;
            self.term_to(Terminator::Goto(end), slow);
            self.carry_start();
            write(self);
            self.term_to(Terminator::Goto(end), end);
        } else {
            self.carry_start();
            write(self);
        }
        self.proven = outer;
        if let Some(done) = done {
            self.term_to(Terminator::Goto(done), done);
        }
    }

    /// Before the tests of a counted `while` written twice: one without a
    /// turn goes to the block given back, past them. Such a loop often goes
    /// on from where another left its variable, a few turns or none, and
    /// the tests would take longer than it. (A `for` keeps the test of its
    /// first turn with the loop, where the optimizer proves more with it.)
    fn if_a_turn(&mut self, i: Place, last: Place) -> BlockId {
        let num = Num::Int { bits: 64, signed: true };
        let site = self.l.program.add_data(Vec::new());
        let runs = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(i), Operand::Copy(last), site));
        let (tests, none) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: runs, then: tests, els: none }, tests);
        none
    }

    /// The loop of `for i in ..`, with `i` at its first value and `last`
    /// its bound, which goes on by `by`; ends in the block after the loop.
    #[allow(clippy::too_many_arguments)]
    fn range_loop(&mut self, i: Place, last: Place, num: Num, site: Site, inclusive: bool, by: i64, body: ExprId) {
        let mty = num.mty();
        let (cond, body_b, latch, step, exit) =
            (self.new_block(), self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(cond), cond);
        let cmp = if inclusive { BinOp::Le } else { BinOp::Lt };
        let go = self.compute(MTy::I8, Rvalue::Bin(cmp, num, Operand::Copy(i), Operand::Copy(last), site));
        self.term_to(Terminator::Branch { cond: go, then: body_b, els: exit }, body_b);
        self.loop_body(latch, exit, body);
        self.term_to(Terminator::Goto(latch), latch);
        if inclusive {
            // Stop at the last value before stepping, so `..MAX` does not overflow.
            let at_end =
                self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(i), Operand::Copy(last), site));
            self.term_to(Terminator::Branch { cond: at_end, then: exit, els: step }, step);
        } else {
            self.term_to(Terminator::Goto(step), step);
        }
        let one = self.int(by, mty);
        // Past the test above, `i < last` in an inclusive range, so the
        // step cannot overflow (the loop's variable is a `let`).
        // By several at a time, `last` was found to be a list's count at most.
        let (add, site) = match (inclusive, by) {
            (true, _) => (BinOp::AddWrap, site),
            (false, 1) => (BinOp::Add, site),
            (false, _) => (BinOp::Add, crate::PROVED),
        };
        self.assign(i, Rvalue::Bin(add, num, Operand::Copy(i), one, site));
        // And `i <= last` holds after it: the next turn needs no test.
        self.term_to(Terminator::Goto(if inclusive { body_b } else { cond }), exit);
    }

    // ---------------------------------------------------------- statements

    /// Whether `stmts` begin with `let t = a; a = b; b = t`, two variables
    /// that trade what they refer to: each reference then only moves, and
    /// none is counted. Nothing else reads `t`.
    fn swaps(&mut self, stmts: &[hir::Stmt]) -> bool {
        let [
            hir::Stmt::Let { local: t, init: Some(first) },
            hir::Stmt::Assign { target: a, value: second },
            hir::Stmt::Assign { target: b, value: last },
            ..,
        ] = stmts
        else {
            return false;
        };
        let body = self.body;
        let local = |e: &ExprId| match body.expr(*e).kind {
            ExprKind::Local(l) => Some(l),
            _ => None,
        };
        let (Some(x), Some(y)) = (local(a), local(b)) else { return false };
        if x == y || local(first) != Some(x) || local(second) != Some(y) || local(last) != Some(*t) {
            return false;
        }
        let ty = self.local_tys[t.0 as usize];
        let plain = |l: hir::LocalId| {
            let i = l.0 as usize;
            self.local_tys[i] == ty
                && !body.local(l).boxed
                && !self.cells[i]
                && !self.borrowed.contains(&l)
                && self.locals[i].is_some()
        };
        if !plain(*t) || !plain(x) || !plain(y) || !self.l.managed(ty) || self.l.mty(ty) != Some(MTy::Ptr) {
            return false;
        }
        let mut read = 0;
        for e in &body.exprs {
            match &e.kind {
                ExprKind::Local(l) if l == t => read += 1,
                ExprKind::Lambda { captures, .. } if captures.contains(t) => return false,
                _ => {}
            }
        }
        read == 1
    }

    /// One of the three statements of a swap ([`Self::swaps`]).
    fn swap_step(&mut self, s: &hir::Stmt) {
        let (to, from, at_) = match s {
            hir::Stmt::Let { local, init: Some(e) } => {
                let l = self.locals[local.0 as usize].expect("a local");
                (Place::local(l, MTy::Ptr), *e, *e)
            }
            hir::Stmt::Assign { target, value } => (self.place(*target).expect("a variable"), *value, *target),
            _ => unreachable!("checked by `swaps`"),
        };
        let outer = std::mem::replace(&mut self.loc, self.l.loc(self.body.expr(at_).span));
        let v = self.expr(from);
        self.store(to, v);
        if let hir::Stmt::Let { local, .. } = s {
            self.start_text(*local);
        }
        self.loc = outer;
    }

    /// Notes that nothing reads the value of `e`, which is evaluated next: a
    /// method that returns `self` then counts nothing for it.
    fn unread(&mut self, e: ExprId) {
        match self.body.expr(e).kind {
            ExprKind::Call { receiver: Some(r), .. } => self.dropped = Some(r),
            ExprKind::Block { tail: Some(_), .. } | ExprKind::If { .. } | ExprKind::Match { .. } => {
                self.unread = Some(e);
            }
            _ => {}
        }
    }

    /// Whether nothing reads the value of `e`, as [`Self::unread`] noted.
    fn is_unread(&mut self, e: ExprId) -> bool {
        let yes = self.unread == Some(e);
        if yes {
            self.unread = None;
        }
        yes
    }

    fn stmt(&mut self, s: &hir::Stmt) {
        // The whole statement, its final store included, is at the position
        // of its first expression.
        let first = match s {
            hir::Stmt::Let { init, .. } => *init,
            hir::Stmt::Use { init, .. } => Some(*init),
            hir::Stmt::Expr(e) => Some(*e),
            hir::Stmt::Assign { target, .. } | hir::Stmt::CompoundAssign { target, .. } => Some(*target),
        };
        let outer = self.loc;
        if let Some(e) = first {
            self.loc = self.l.loc(self.body.expr(e).span);
        }
        self.open_temps();
        self.stmt_inner(s);
        self.close_temps();
        self.loc = outer;
    }

    fn stmt_inner(&mut self, s: &hir::Stmt) {
        match s {
            hir::Stmt::Let { local, init: Some(e) } if self.borrows_element(*local, *e) => {
                // An element of a list the function borrows: the list's
                // block is shared, so nothing changes it in place while the
                // function runs, and the element needs no count of its own.
                let ExprKind::Call { receiver: Some(r), ref args, .. } = self.body.expr(*e).kind else {
                    unreachable!()
                };
                let idx = args[0].1;
                let list = self.expr(r);
                let list = self.op(list, MTy::Ptr);
                let index = self.expr(idx);
                let index = self.op(index, MTy::I64);
                let root = match self.body.expr(r).kind {
                    ExprKind::Local(root) => self.list_counts.get(&root).cloned(),
                    _ => None,
                };
                match root {
                    _ if self.proved(*e) => {}
                    Some(n) => self.check_index_against(n, index),
                    None => self.check_index(list, index),
                }
                let elem = self.l.list_elem(self.ty(r)).expect("a list");
                if let (Some(place), Some(l)) = (self.elem_place(list, index, elem), self.locals[local.0 as usize]) {
                    let ty = self.func.locals[l.0 as usize];
                    self.store(Place::local(l, ty), at(place));
                    self.start_text(*local);
                }
            }
            // It borrows: no count of its own, nothing to release.
            hir::Stmt::Let { local, init } if self.borrowed.contains(local) => {
                let v = match init {
                    Some(e) => self.borrow_value(*e),
                    None => return,
                };
                if let Some(l) = self.locals[local.0 as usize] {
                    let ty = self.func.locals[l.0 as usize];
                    self.store(Place::local(l, ty), v);
                    self.start_text(*local);
                }
            }
            hir::Stmt::Assign { target, value } if matches!(self.body.expr(*target).kind, ExprKind::Local(l) if self.borrowed.contains(&l)) =>
            {
                let v = self.borrow_value(*value);
                if let Some(p) = self.place(*target) {
                    self.store(p, v);
                }
            }
            // `var n = kept.value` in a cell of a live session: the
            // variable an earlier cell kept, not a copy of it. The object
            // is laid out as the heap cell of a captured `var` is.
            hir::Stmt::Let { local, init: Some(e) }
                if self.l.session.is_some()
                    && self.cells[local.0 as usize]
                    && matches!(self.body.expr(*e).kind, ExprKind::Field { base, .. } if hir::live::is_kept(self.l.hir, self.ty(base))) =>
            {
                let ExprKind::Field { base, .. } = self.body.expr(*e).kind else { unreachable!() };
                let v = self.expr(base);
                let v = self.take(v, self.ty(base));
                let v = self.op(v, MTy::Ptr);
                self.share_cell(*local, v);
            }
            hir::Stmt::Let { local, init } => {
                let wrap = self.wrap;
                self.wrap |= self.proven_let(*local);
                let kept = match (init, self.locals[local.0 as usize]) {
                    (Some(e), Some(l)) => self.build_from_rooms(l, *e, self.local_tys[local.0 as usize]),
                    _ => None,
                };
                let v = match (kept, init) {
                    (Some(v), _) => v,
                    (None, Some(e)) => self.expr(*e),
                    (None, None) => Val::None,
                };
                self.wrap = wrap;
                if self.cells[local.0 as usize] {
                    let lty = self.local_tys[local.0 as usize];
                    let v = self.take(v, lty);
                    self.new_cell(*local, v);
                } else if let Some(l) = self.locals[local.0 as usize] {
                    let ty = self.func.locals[l.0 as usize];
                    let lty = self.local_tys[local.0 as usize];
                    let v = self.take(v, lty);
                    self.store(Place::local(l, ty), v);
                    self.add_var(l, lty);
                    if init.is_some() {
                        self.start_text(*local);
                    }
                }
            }
            hir::Stmt::Use { local, init, close } => self.use_binding(*local, *init, *close),
            // A task nobody names still belongs to the block.
            hir::Stmt::Expr(e) if matches!(self.body.expr(*e).kind, ExprKind::Async(_)) => {
                let v = self.expr(*e);
                let l = self.new_local(MTy::Ptr);
                let v = self.take(v, self.ty(*e));
                self.store(Place::local(l, MTy::Ptr), v);
                self.add_var(l, self.ty(*e));
            }
            hir::Stmt::Expr(e) => {
                self.unread(*e);
                self.expr(*e);
                self.dropped = None;
                self.unread = None;
            }
            hir::Stmt::Assign { target, value } => {
                let holding = self.may_write(*value).then_some(true);
                self.note_steps(*target, *value);
                let p = self.held_place(*target, holding);
                if let ExprKind::Binary(hir::BinOp::Add, a, _) = self.body.expr(*value).kind
                    && self.grows(*target)
                    && matches!((&self.body.expr(a).kind, &self.body.expr(*target).kind), (ExprKind::Local(x), ExprKind::Local(y)) if x == y)
                {
                    self.growing = Some(*value);
                }
                let v = self.expr(*value);
                self.growing = None;
                let weak = match self.body.expr(*target).kind {
                    ExprKind::Field { base, index } => self.l.is_weak(self.ty(base), index),
                    _ => false,
                };
                match p {
                    Some(p) if weak => self.replace_weak(p, v),
                    Some(p) => self.replace(p, v, self.ty(*target)),
                    None => {}
                }
            }
            hir::Stmt::CompoundAssign { target, op, value } => {
                let writes = self.may_write(*value);
                let Some(p) = self.held_place(*target, writes.then_some(true)) else { return };
                let current = if p.ty.is_agg() { Val::Mem(p) } else { Val::Op(Operand::Copy(p)) };
                let current = if writes && self.l.managed(self.ty(*target)) && !self.apart(*target, &[*value]) {
                    self.pin(current, self.ty(*target))
                } else if writes {
                    self.snapshot(current)
                } else {
                    current
                };
                // `s += "$x,$y"`: each part goes into the room of `s`, with
                // no string made of them first.
                if *op == hir::BinOp::Add
                    && self.grows(*target)
                    && let ExprKind::Interp(parts) = &self.body.expr(*value).kind
                    && matches!(parts.len(), 2 | 3)
                {
                    let current = self.mem(current, MTy::Agg(STRING));
                    let mut texts = self.texts_of(*value, parts);
                    if texts.len() == 2 {
                        texts.push(self.str_lit(""));
                    }
                    let out = self.temp(MTy::Agg(STRING));
                    let mut args = vec![Operand::Addr(out), Operand::Addr(current)];
                    args.extend(texts.into_iter().map(Operand::Addr));
                    self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::ConcatGrow4), args });
                    self.own(Val::Mem(out), Ty::Str);
                    self.replace(p, Val::Mem(out), Ty::Str);
                    return;
                }
                let v = self.expr(*value);
                let site = self.site_of(*target, *value);
                self.grow = *op == hir::BinOp::Add && self.grows(*target);
                let counted = matches!(self.body.expr(*target).kind, ExprKind::Local(l) if self.counters.contains(&l));
                let wrap = self.wrap;
                self.wrap |= counted;
                let r = self.binary(site, *op, self.ty(*target), current, v);
                self.wrap = wrap;
                self.grow = false;
                self.replace(p, r, self.ty(*target));
            }
        }
    }

    /// Read the count of each list parameter that is never reassigned.
    fn count_lists(&mut self) {
        for p in self.params.clone() {
            let d = self.body.local(p);
            if d.mutable || d.boxed || d.inout || d.is_self || self.cells[p.0 as usize] {
                continue;
            }
            if self.l.list_elem(self.local_tys[p.0 as usize]).is_none() {
                continue;
            }
            let Some(l) = self.locals[p.0 as usize] else { continue };
            let n = self.list_len(Operand::Copy(Place::local(l, MTy::Ptr)));
            self.list_counts.insert(p, n);
        }
    }

    /// `xs.count` read at entry, for a list parameter `count_lists` saw.
    fn known_count(&self, e: ExprId) -> Option<Operand> {
        let ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else { return None };
        let f = self.l.hir.func(func);
        let FuncKind::Method { adt, .. } = f.kind else { return None };
        if Some(adt) != self.l.hir.list || f.name.rsplit('.').next() != Some("count") || !args.is_empty() {
            return None;
        }
        let ExprKind::Local(root) = self.body.expr(r).kind else { return None };
        self.list_counts.get(&root).cloned()
    }

    /// For `xs[i]`, `xs` a list parameter whose count was read at entry and
    /// whose elements hold no references: that count.
    fn known_get(&mut self, e: ExprId) -> Option<Operand> {
        let ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else { return None };
        let f = self.l.hir.func(func);
        let FuncKind::Method { adt, .. } = f.kind else { return None };
        if Some(adt) != self.l.hir.list || f.name.rsplit('.').next() != Some("get") || args.len() != 1 {
            return None;
        }
        if !f.body.as_ref().is_some_and(|b| b.root.is_some_and(|root| is_intrinsic(b, root))) {
            return None;
        }
        // Elements that hold references go through the call, which hands
        // over a counted value; numbers are plain copies.
        let elem = self.l.list_elem(self.ty(r));
        if elem.is_none_or(|t| self.l.managed(t)) {
            return None;
        }
        let ExprKind::Local(root) = self.body.expr(r).kind else { return None };
        self.list_counts.get(&root).cloned()
    }

    /// Whether `let local = e` can borrow an element of a list instead of
    /// counting it: `e` is `xs[i]` (the list's own `get`), `xs` a list the
    /// function borrows and never reassigns, and `local` a `let`.
    fn borrows_element(&mut self, local: hir::LocalId, e: ExprId) -> bool {
        let def = self.body.local(local);
        if def.mutable || def.boxed || self.cells[local.0 as usize] || !self.l.managed(def.ty) {
            return false;
        }
        let ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else { return false };
        let f = self.l.hir.func(func);
        let FuncKind::Method { adt, .. } = f.kind else { return false };
        if Some(adt) != self.l.hir.list || f.name.rsplit('.').next() != Some("get") || args.len() != 1 {
            return false;
        }
        if !f.body.as_ref().is_some_and(|b| b.root.is_some_and(|root| is_intrinsic(b, root))) {
            return false;
        }
        self.stable_list(r)
    }

    /// Whether `e` reads a local that nothing can reassign while it is
    /// in scope: a `let` or a parameter, not captured by a lambda that
    /// could change it, and not `inout`.
    pub(super) fn unchanging_local(&self, e: ExprId) -> bool {
        let ExprKind::Local(root) = self.body.expr(e).kind else { return false };
        let rd = self.body.local(root);
        !rd.mutable && !rd.boxed && !rd.inout && !self.cells[root.0 as usize]
    }

    /// Whether `e` reads a list parameter (or a borrowed local) that the
    /// function never reassigns, or a field that is kept alive as long, so
    /// that its block outlives the function.
    pub(super) fn stable_list(&mut self, e: ExprId) -> bool {
        let ExprKind::Local(root) = self.body.expr(e).kind else {
            return matches!(self.body.expr(e).kind, ExprKind::Field { .. }) && self.lent_path(e);
        };
        let rd = self.body.local(root);
        let stable = !rd.mutable && !rd.boxed && !rd.inout && !self.cells[root.0 as usize];
        stable && (self.params.contains(&root) || self.borrowed.contains(&root))
    }

    /// Store `v` in a weak field, which takes a weak reference to it.
    fn replace_weak(&mut self, p: Place, v: Val) {
        let new = self.op(v, MTy::Ptr);
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::WeakRetain), args: vec![new] });
        let old = self.temp(MTy::Ptr);
        self.assign(old, Rvalue::Use(Operand::Copy(p)));
        self.assign(p, Rvalue::Use(new));
        let old = Operand::Copy(old);
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::WeakRelease), args: vec![old] });
    }

    /// Store `v` where a value of `ty` is, releasing that value.
    fn replace(&mut self, p: Place, v: Val, ty: Ty) {
        if !self.l.managed(ty) {
            self.store(p, v);
            return;
        }
        let mut v = self.take(v, ty);
        // A value of several words read from a block, such as another
        // field (`names = durable`), goes through a temporary that holds
        // the references just taken, so the store gives exactly those.
        if let Val::Mem(src) = v
            && !matches!(src.base, Base::Local(_))
        {
            let t = self.temp(src.ty);
            self.store(t, v);
            v = at(t);
        }
        let old = self.temp(p.ty);
        self.store(old, at(p));
        self.store(p, v);
        self.release(at(old), ty);
    }
}

/// Whether a body is `intrinsic()`, made by the compiler.
/// Whether `v` is read from an object, or from what a caller lent.
fn in_heap(v: Val) -> bool {
    matches!(v, Val::Mem(p) | Val::Op(Operand::Copy(p)) if matches!(p.base, Base::Deref(_)))
}

/// The values that `kind`, an interpolation or a `print`, makes the text of.
fn shown_by(kind: &ExprKind) -> Vec<ExprId> {
    match kind {
        ExprKind::Interp(parts) => {
            let of = |p: &hir::InterpPart| if let hir::InterpPart::Expr(e) = p { Some(*e) } else { None };
            parts.iter().filter_map(of).collect()
        }
        ExprKind::Builtin(hir::Builtin::Print, args) => args.clone(),
        _ => Vec::new(),
    }
}

fn is_intrinsic(body: &hir::Body, e: ExprId) -> bool {
    match &body.expr(e).kind {
        ExprKind::Builtin(hir::Builtin::Intrinsic, _) => true,
        ExprKind::Block { stmts, tail: Some(t) } if stmts.is_empty() => is_intrinsic(body, *t),
        ExprKind::Return(Some(v)) => is_intrinsic(body, *v),
        _ => false,
    }
}

fn cmp_op(op: hir::BinOp) -> BinOp {
    match op {
        hir::BinOp::Eq => BinOp::Eq,
        hir::BinOp::Ne => BinOp::Ne,
        hir::BinOp::Lt => BinOp::Lt,
        hir::BinOp::Le => BinOp::Le,
        hir::BinOp::Gt => BinOp::Gt,
        hir::BinOp::Ge => BinOp::Ge,
        other => unreachable!("{other:?} is not a comparison"),
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy build --size-report` (chapter 23.7): what the binary contains, by
//! package, by runtime component and by function, with what made each
//! one reachable.
//!
//! Sizes come from the linked binary's symbols, so they are what ships:
//! a function the linker dropped is not counted. Where the format gives
//! no symbol sizes (Mach-O), a symbol runs to the next one in its section.
//! Reachability comes from the program's MIR: the calls, function
//! addresses, method tables and type information reachable from the entry
//! points, and the runtime functions the code calls.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use dovy_mir::reach::{Reach, reach};
use dovy_mir::{FuncId, Program};
use object::{Object, ObjectSection, ObjectSymbol, SectionKind, SymbolKind};

/// The runtime component of each exported runtime function.
const COMPONENTS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/runtime_components.rs"));

/// What a component of the runtime is for, as the report names it.
fn component_name(c: &str) -> &'static str {
    match c {
        "fiber" => "runtime: scheduler and fibers",
        "cycles" => "runtime: cycle collector",
        "blocks" => "runtime: core (memory, strings, lists)",
        "io" => "runtime: I/O",
        "ffi" => "runtime: C calls",
        "unwind" => "runtime: failures and stack traces",
        "sys" => "runtime: system interface",
        _ => "runtime: core (memory, strings, lists)",
    }
}

/// One symbol of the binary.
struct Sym {
    name: String,
    size: u64,
    code: bool,
}

/// Where a symbol belongs, and why it is there.
struct Part {
    name: String,
    why: Option<String>,
}

/// The binary's symbols with their sizes: from its symbol table, or for
/// a Windows program linked by `link.exe`, which keeps none, from the map
/// the linker wrote beside it (`/MAP`).
fn symbols(exe: &Path, file: &object::File<'_>) -> Vec<Sym> {
    let syms = table_symbols(file);
    if !syms.is_empty() || file.format() != object::BinaryFormat::Pe {
        return syms;
    }
    match std::fs::read_to_string(exe.with_extension("map")) {
        Ok(map) => map_symbols(file, &map),
        Err(_) => syms,
    }
}

/// The public and static symbols of a `link.exe` map, lines such as
/// `0001:00000a40  dovy_rt_alloc  0000000140001a40 f  dovy_runtime.lib:lib.o`
/// (section and offset, name, address, `f` for a function), each as big
/// as the distance to the next one in its section.
fn map_symbols(file: &object::File<'_>, map: &str) -> Vec<Sym> {
    // The parts of sections that take room in the file, by address:
    // `link.exe` puts zeroed statics at the end of `.data`, past the
    // bytes the file holds, as `.bss` is elsewhere.
    let sections: Vec<(u64, u64, bool)> = file
        .sections()
        .filter(|s| !matches!(s.kind(), SectionKind::UninitializedData | SectionKind::UninitializedTls))
        .map(|s| {
            let stored = s.file_range().map_or(0, |(_, size)| size).min(s.size());
            (s.address(), s.address() + stored, s.kind() == SectionKind::Text)
        })
        .collect();
    // The map's own section table lists the zeroed parts
    // (`0003:00001a40 00000500H .bss DATA`), which `link.exe` may put in
    // `.data`; its symbol lines give each section's base address.
    let mut zeroed: Vec<(u64, u64, u64)> = Vec::new();
    let mut bases: HashMap<u64, u64> = HashMap::new();
    let mut symbols: Vec<(u64, u64, String, u64)> = Vec::new();
    for line in map.lines() {
        let mut words = line.split_whitespace();
        let (Some(at), Some(name), Some(third)) = (words.next(), words.next(), words.next()) else { continue };
        let Some((section, offset)) = at.split_once(':') else { continue };
        let (Ok(section), Ok(offset)) = (u64::from_str_radix(section, 16), u64::from_str_radix(offset, 16)) else {
            continue;
        };
        // Absolute symbols (section 0) take no room.
        if section == 0 {
            continue;
        }
        if let Some(length) = name.strip_suffix('H') {
            if third.starts_with(".bss")
                && let Ok(length) = u64::from_str_radix(length, 16)
            {
                zeroed.push((section, offset, offset + length));
            }
            continue;
        }
        let Ok(address) = u64::from_str_radix(third, 16) else { continue };
        bases.entry(section).or_insert(address.wrapping_sub(offset));
        symbols.push((section, offset, name.to_string(), address));
    }
    let mut by_section: BTreeMap<usize, Vec<(u64, Option<String>)>> = BTreeMap::new();
    for (section, offset, name, address) in symbols {
        if zeroed.iter().any(|&(s, lo, hi)| s == section && offset >= lo && offset < hi) {
            continue;
        }
        // The section holding it, by its address: a symbol outside all of
        // them (a linker-made marker past a section's end) takes no room.
        let Some(index) = sections.iter().position(|&(lo, hi, _)| address >= lo && address < hi) else { continue };
        by_section.entry(index).or_default().push((address, Some(name)));
    }
    // A zeroed part ends the symbol before it.
    for &(section, lo, _) in &zeroed {
        let Some(base) = bases.get(&section) else { continue };
        let address = base + lo;
        if let Some(index) = sections.iter().position(|&(l, h, _)| address >= l && address < h) {
            by_section.entry(index).or_default().push((address, None));
        }
    }
    let mut out = Vec::new();
    for (index, mut syms) in by_section {
        let (_, end, code) = sections[index];
        // Ends first, so that a symbol at the same address is dropped.
        syms.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.is_some().cmp(&b.1.is_some())).then(a.1.cmp(&b.1)));
        syms.dedup_by_key(|s| s.0);
        for i in 0..syms.len() {
            let Some(name) = &syms[i].1 else { continue };
            let size = syms.get(i + 1).map_or(end, |n| n.0).saturating_sub(syms[i].0);
            out.push(Sym { name: name.clone(), size, code });
        }
    }
    out
}

/// The symbols of the binary's symbol table.
fn table_symbols(file: &object::File<'_>) -> Vec<Sym> {
    let mut by_section: HashMap<object::SectionIndex, Vec<(u64, u64, String, bool)>> = HashMap::new();
    for s in file.symbols() {
        if !matches!(s.kind(), SymbolKind::Text | SymbolKind::Data) || s.is_undefined() {
            continue;
        }
        let Some(index) = s.section_index() else { continue };
        // Zeroed memory takes no room in the file.
        if file
            .section_by_index(index)
            .is_ok_and(|sec| matches!(sec.kind(), SectionKind::UninitializedData | SectionKind::UninitializedTls))
        {
            continue;
        }
        let Ok(name) = s.name() else { continue };
        if name.is_empty() {
            continue;
        }
        let code = file.section_by_index(index).is_ok_and(|sec| sec.kind() == SectionKind::Text);
        by_section.entry(index).or_default().push((s.address(), s.size(), name.to_string(), code));
    }
    let mut out = Vec::new();
    for (index, mut syms) in by_section {
        let end = file.section_by_index(index).map_or(0, |s| s.address() + s.size());
        syms.sort_by_key(|s| s.0);
        syms.dedup_by_key(|s| s.0);
        for i in 0..syms.len() {
            let (addr, size, ref name, code) = syms[i];
            let size = if size > 0 { size } else { syms.get(i + 1).map_or(end, |n| n.0).saturating_sub(addr) };
            out.push(Sym { name: name.clone(), size, code });
        }
    }
    out
}

/// The Rust module of a mangled runtime symbol: `fiber` in
/// `_RNvNtCs.._12dovy_runtime5fiber9hand_over`.
fn rust_module(name: &str) -> Option<String> {
    let at = name.find("12dovy_runtime")? + "12dovy_runtime".len();
    let rest = &name[at..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: usize = digits.parse().ok()?;
    rest.get(digits.len()..digits.len() + n).map(str::to_string)
}

/// `main` → `load` → `parse`: how `f` was reached, at most a few steps.
fn chain(program: &Program, reach: &Reach, f: FuncId) -> String {
    let mut path = vec![f];
    let mut at = f;
    while let Some(Some(p)) = reach.parent.get(&at) {
        if path.contains(p) || path.len() > 64 {
            break;
        }
        path.push(*p);
        at = *p;
    }
    path.reverse();
    let names: Vec<String> = path.iter().map(|g| format!("`{}`", program.functions[g.0 as usize].name)).collect();
    if names.len() > 4 {
        format!("{} → … → {}", names[..2].join(" → "), names[names.len() - 2..].join(" → "))
    } else {
        names.join(" → ")
    }
}

fn kb(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

/// Whether `bytes` are a WebAssembly module.
fn wasm(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\0asm")
}

/// The report for a page's program: what a visitor downloads, compressed
/// as servers send it, which is what its budget counts. A release has no
/// names to say what is in it.
fn web_report(bytes: &[u8], name: &str) -> Result<(String, u64), String> {
    use std::io::Write;
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    let packed = z.write_all(bytes).and_then(|()| z.finish()).map_err(|e| format!("cannot compress `{name}`: {e}"))?;
    let size = packed.len() as u64;
    Ok((format!("{name}.wasm: {size} bytes compressed with gzip, {} as built\n", bytes.len()), size))
}

/// The report for the binary at `exe`, built from `program`; `packages`
/// gives the package of each of the program's files (the standard
/// library's file comes after them). Also the binary's size on disk.
pub fn report(exe: &Path, program: &Program, program_name: &str, packages: &[String]) -> Result<(String, u64), String> {
    let bytes = std::fs::read(exe).map_err(|e| format!("cannot read {}: {e}", exe.display()))?;
    if wasm(&bytes) {
        return web_report(&bytes, program_name);
    }
    let file = object::File::parse(&*bytes).map_err(|e| format!("cannot read {}: {e}", exe.display()))?;
    let syms = symbols(exe, &file);
    let reach = reach(program);

    let mut funcs: HashMap<&str, FuncId> = HashMap::new();
    for (i, f) in program.functions.iter().enumerate() {
        funcs.insert(f.symbol.as_str(), FuncId(i as u32));
    }
    let components: HashMap<&str, &str> = COMPONENTS.iter().copied().collect();
    // The first runtime function reached in each component, and from where.
    let mut component_why: HashMap<&str, String> = HashMap::new();
    let mut reached: Vec<(&&str, &FuncId)> = reach.runtime.iter().collect();
    reached.sort_by_key(|(s, f)| (f.0, **s));
    for (sym, f) in reached {
        let c = components.get(*sym).copied().unwrap_or("lib");
        component_why.entry(c).or_insert_with(|| format!("{} calls `{sym}`", chain(program, &reach, *f)));
    }

    let part_of = |raw: &str| -> Part {
        let name = raw.strip_prefix('_').filter(|n| funcs.contains_key(n) || components.contains_key(n)).unwrap_or(raw);
        if let Some(&f) = funcs.get(name) {
            let func = &program.functions[f.0 as usize];
            let file = func.loc.file as usize;
            let part = match packages.get(file) {
                Some(p) if p.is_empty() => format!("program `{program_name}`"),
                Some(p) => format!("package `{p}`"),
                None => "standard library".to_string(),
            };
            let why = reach.parent.get(&f).map(|_| chain(program, &reach, f));
            return Part { name: part, why };
        }
        if let Some(c) = components.get(name) {
            return Part { name: component_name(c).to_string(), why: None };
        }
        if let Some(m) = rust_module(name) {
            let c = match m.as_str() {
                "fiber" | "cycles" | "io" | "ffi" | "unwind" | "sys" => m.as_str(),
                _ => "lib",
            };
            return Part { name: component_name(c).to_string(), why: None };
        }
        if name.contains("4core") || name.contains("5alloc") || name.starts_with("_ZN4core") {
            return Part { name: "runtime: Rust core library".to_string(), why: None };
        }
        if name.starts_with("dovy_trace_table") || name.starts_with("dovy$") || name.starts_with("_dovy$") {
            return Part { name: "program data (method tables, stack trace tables)".to_string(), why: None };
        }
        if name.starts_with("dovy_") || name.starts_with("_dovy_") {
            return Part { name: "program entry".to_string(), why: None };
        }
        Part { name: "C library and startup".to_string(), why: None }
    };

    // By part: bytes, functions.
    let mut parts: BTreeMap<String, (u64, usize)> = BTreeMap::new();
    let mut largest: Vec<(u64, String, Part)> = Vec::new();
    let (mut code, mut data) = (0u64, 0u64);
    for s in &syms {
        let p = part_of(&s.name);
        let e = parts.entry(p.name.clone()).or_default();
        e.0 += s.size;
        if s.code {
            e.1 += 1;
            code += s.size;
        } else {
            data += s.size;
        }
        largest.push((s.size, display_name(program, &funcs, &s.name), p));
    }
    largest.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));

    let on_disk = bytes.len() as u64;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Size of `{program_name}`: {} on disk, {} of code and {} of data (chapter 23.7)",
        kb(on_disk),
        kb(code),
        kb(data)
    );
    let _ = writeln!(out, "\nBy part:");
    let mut sorted: Vec<_> = parts.into_iter().collect();
    sorted.sort_by_key(|p| std::cmp::Reverse(p.1.0));
    let width = sorted.iter().map(|p| p.0.chars().count()).max().unwrap_or(0);
    for (part, (size, n)) in &sorted {
        let _ = write!(out, "  {part:width$}  {:>9}  {n:>4} functions", kb(*size));
        // Several source modules can make one part (`lib`, `half`): the
        // first of them reached says why.
        let mut modules =
            COMPONENTS.iter().map(|c| c.1).chain(["lib"]).filter(|c| component_name(c) == part).peekable();
        if modules.peek().is_some() {
            match modules.find_map(|c| component_why.get(c)) {
                Some(why) => {
                    let _ = write!(out, "  (reached: {why})");
                }
                None => {
                    let _ = write!(out, "  (reached through other parts of the runtime)");
                }
            }
        }
        out.push('\n');
    }
    let _ = writeln!(out, "\nLargest symbols:");
    for (size, shown, part) in largest.iter().take(20) {
        let _ = write!(out, "  {:>9}  {shown}  [{}]", kb(*size), part.name);
        if let Some(why) = &part.why {
            let _ = write!(out, "  reached: {why}");
        }
        out.push('\n');
    }
    Ok((out, on_disk))
}

/// A symbol as a reader knows it: a Dovy function's name, a runtime
/// function's own name, or a Rust path made readable.
fn display_name(program: &Program, funcs: &HashMap<&str, FuncId>, raw: &str) -> String {
    let name = raw.strip_prefix('_').filter(|n| funcs.contains_key(n)).unwrap_or(raw);
    if let Some(f) = funcs.get(name) {
        return format!("`{}`", program.functions[f.0 as usize].name);
    }
    if raw.starts_with("_R") || raw.starts_with("__R") || raw.starts_with("_ZN") || raw.starts_with("__ZN") {
        return demangle(raw);
    }
    raw.trim_start_matches('_').to_string()
}

/// The identifiers of a Rust v0 or legacy symbol, joined with `::`:
/// enough to read `dovy_runtime::fiber::hand_over`. Crate hashes
/// (`Cs<hash>_`) and disambiguators (`s<n>_`) are skipped.
fn demangle(raw: &str) -> String {
    let b = raw.as_bytes();
    let mut parts = Vec::new();
    let mut i = raw.find(|c: char| c.is_ascii_digit()).unwrap_or(b.len());
    // Before the first crate name, only hashes.
    if let Some(cs) = raw.find("Cs") {
        i = raw[cs..].find('_').map_or(i, |u| cs + u + 1);
    }
    while i < b.len() {
        let c = b[i];
        if raw[i..].starts_with("Cs") {
            i = raw[i..].find('_').map_or(b.len(), |u| i + u + 1);
            continue;
        }
        if c == b's' && i > 0 && b[i - 1].is_ascii_uppercase() {
            i = raw[i..].find('_').map_or(b.len(), |u| i + u + 1);
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let n: usize = raw[start..i].parse().unwrap_or(0);
            // `_` separates a length from an identifier that starts with a digit.
            if i < b.len() && b[i] == b'_' && n > 0 {
                i += 1;
            }
            if n > 0 && i + n <= b.len() {
                parts.push(raw[i..i + n].to_string());
                i += n;
            }
            continue;
        }
        i += 1;
    }
    if parts.is_empty() { raw.to_string() } else { parts.join("::") }
}

/// The components of the runtime linked into the binary at `exe`, read
/// from its symbols as the size report reads them: what the bill of
/// materials lists (chapter 18.12).
pub fn runtime_components(exe: &Path) -> Result<Vec<&'static str>, String> {
    let bytes = std::fs::read(exe).map_err(|e| format!("cannot read {}: {e}", exe.display()))?;
    // A page's runtime is one piece.
    if wasm(&bytes) {
        return Ok(vec!["web"]);
    }
    let file = object::File::parse(&*bytes).map_err(|e| format!("cannot read {}: {e}", exe.display()))?;
    let components: HashMap<&str, &str> = COMPONENTS.iter().copied().collect();
    let mut out: Vec<&'static str> = Vec::new();
    for s in symbols(exe, &file) {
        let name = s.name.strip_prefix('_').filter(|n| components.contains_key(n)).unwrap_or(&s.name);
        let c = match components.get(name) {
            Some(c) => *c,
            None => match rust_module(name) {
                Some(m) => match m.as_str() {
                    "fiber" => "fiber",
                    "cycles" => "cycles",
                    "io" => "io",
                    "ffi" => "ffi",
                    "unwind" => "unwind",
                    "sys" => "sys",
                    _ => "lib",
                },
                None => continue,
            },
        };
        let label = match c {
            "fiber" => "scheduler",
            "cycles" => "cycle-collector",
            "io" => "io",
            "ffi" => "c-calls",
            "unwind" => "stack-traces",
            "sys" => "system",
            _ => "core",
        };
        if !out.contains(&label) {
            out.push(label);
        }
    }
    if out.is_empty() {
        out.push("core");
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_runtime_modules_and_sizes() {
        assert_eq!(rust_module("_RNvNtCshMjbrDevs4X_12dovy_runtime5fiber9hand_over").as_deref(), Some("fiber"));
        assert_eq!(demangle("_RNvNtCshMjbrDevs4X_12dovy_runtime5fiber9hand_over"), "dovy_runtime::fiber::hand_over");
        assert!(COMPONENTS.iter().any(|c| c.0 == "dovy_rt_print"));
        assert_eq!(kb(1536), "1.5 KB");
    }
}

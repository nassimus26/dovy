// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Linking a program for a microcontroller (chapter 23.8): the memory of
//! the chip `--chip` names, and the script that lays the program out in it.

use dovy_pkg::manifest::Board;
use dovy_pkg::resolve::Graph;
use std::path::Path;
use std::sync::OnceLock;

/// A chip: the target of its processor, where its flash and its memory are and how large, the speed its
/// processor starts at, and how many interrupt lines the table of the program has room for: at least the
/// chip's, in sixteens.
struct Chip {
    name: &'static str,
    target: &'static str,
    flash: (u32, u32),
    ram: (u32, u32),
    hertz: u32,
    lines: u32,
}

const K: u32 = 1024;

/// The chips `dovy` knows, with the clock each starts on, or that of
/// a RISC-V's timer. `microbit`, `mps2-an385`, `mps2-an386`, `mps2-an505` and
/// `qemu-virt` are boards QEMU emulates for
/// tests. The clock of tasks needs the processor's SysTick timer, which the
/// chip of a real micro:bit leaves out.
const CHIPS: [Chip; 18] = [
    chip("stm32f072", "thumbv6m-none", (0x0800_0000, 128), (0x2000_0000, 16), 8_000_000, 32),
    chip("stm32g071", "thumbv6m-none", (0x0800_0000, 128), (0x2000_0000, 36), 16_000_000, 32),
    chip("stm32g0b1", "thumbv6m-none", (0x0800_0000, 512), (0x2000_0000, 144), 16_000_000, 32),
    chip("microbit", "thumbv6m-none", (0, 256), (0x2000_0000, 16), 16_000_000, 32),
    chip("stm32f103", "thumbv7m-none", (0x0800_0000, 64), (0x2000_0000, 20), 8_000_000, 64),
    chip("mps2-an385", "thumbv7m-none", (0, 4096), (0x2000_0000, 4096), 25_000_000, 240),
    chip("stm32f401", "thumbv7em-none", (0x0800_0000, 256), (0x2000_0000, 64), 16_000_000, 96),
    chip("stm32f405", "thumbv7em-none", (0x0800_0000, 1024), (0x2000_0000, 128), 16_000_000, 96),
    chip("stm32f407", "thumbv7em-none", (0x0800_0000, 1024), (0x2000_0000, 128), 16_000_000, 96),
    chip("stm32f411", "thumbv7em-none", (0x0800_0000, 512), (0x2000_0000, 128), 16_000_000, 96),
    chip("mps2-an386", "thumbv7em-none", (0, 4096), (0x2000_0000, 4096), 25_000_000, 240),
    chip("stm32l552", "thumbv8m-none", (0x0800_0000, 512), (0x2000_0000, 256), 4_000_000, 112),
    chip("stm32u575", "thumbv8m-none", (0x0800_0000, 2048), (0x2000_0000, 768), 4_000_000, 144),
    chip("stm32h563", "thumbv8m-none", (0x0800_0000, 2048), (0x2000_0000, 640), 32_000_000, 144),
    chip("mps2-an505", "thumbv8m-none", (0x1000_0000, 4096), (0x3800_0000, 4096), 20_000_000, 240),
    chip("fe310", "riscv32imac-none", (0x2001_0000, 4032), (0x8000_0000, 16), 32_768, 128),
    chip("qemu-virt", "riscv32imac-none", (0x8000_0000, 4096), (0x8040_0000, 4096), 10_000_000, 128),
    // The last 64 KB of its memory are those of the program in ROM that starts this one.
    chip("esp32c3", "riscv32imc-none", (0x4200_0000, 4096), (0x3fc8_0000, 320), 16_000_000, 64),
];

/// Where an ESP32-C3 reads as data what is in its flash, whose first byte
/// is also at `Chip::flash` for the instructions. The addresses of the
/// flash itself, for what writes it, start at 0.
const FLASH_AS_DATA: u32 = 0x3c00_0000;

/// The two words at the start of the flash that make the ESP32-C3's ROM
/// run what follows them, with no other program to load it.
const STARTS_DIRECTLY: &str = "LONG(0xaedb041d) LONG(0xaedb041d)";

/// The sizes are in KB.
const fn chip(
    name: &'static str,
    target: &'static str,
    flash: (u32, u32),
    ram: (u32, u32),
    hertz: u32,
    lines: u32,
) -> Chip {
    Chip { name, target, flash: (flash.0, flash.1 * K), ram: (ram.0, ram.1 * K), hertz, lines }
}

/// The chip to link for, the bytes of the stacks of `main` and of each task,
/// and those of the heap, or nothing for all the memory that is left.
struct Chosen {
    chip: &'static Chip,
    stack: u32,
    task_stack: u32,
    heap: Option<u32>,
    pools: Vec<(u32, u32)>,
}

static CHOSEN: OnceLock<Chosen> = OnceLock::new();

/// What `dovy.toml` says of the microcontroller `triple`, once the program
/// and its packages are known to run on what they are built for: the
/// `runtime` of `[profile]` and of each `[package]`.
pub fn of(graph: &Graph, triple: &str) -> Result<Board, String> {
    let root = &graph.packages[0].manifest;
    let small = crate::targets::board(triple);
    let name = crate::targets::name_of(triple);
    if small && root.runtime.as_deref() == Some("hosted") {
        return Err(format!(
            "`{}` is a program for an operating system (`[profile] runtime = \"hosted\"`), and {name} has none: \
             write `runtime = \"embedded\"`, or \"freestanding\" for one with no heap and no tasks",
            root.name
        ));
    }
    // A program for a microcontroller may be built for the computer too, to
    // test it: its packages are still those the microcontroller can have.
    let needs: &[&str] = match (small, root.runtime.as_deref()) {
        (true, Some("freestanding")) => &["freestanding"],
        (true, _) => &["embedded"],
        (false, Some("freestanding")) => &["freestanding", "hosted"],
        (false, Some("embedded")) => &["embedded", "hosted"],
        (false, _) => &["hosted"],
    };
    for p in &graph.packages {
        let Some(can) = &p.manifest.runtimes else { continue };
        if let Some(need) = needs.iter().find(|n| !can.iter().any(|c| c == *n)) {
            return Err(format!(
                "package `{}` does not run on what this program is built for: it needs `{need}`, and the `runtime` of \
                 the package's dovy.toml lists {}",
                p.manifest.name,
                can.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ")
            ));
        }
    }
    Ok(root.boards.iter().find(|(n, _)| n == name).map(|(_, b)| b.clone()).unwrap_or_default())
}

/// Take the chip of `--chip`, or else of `[target.NAME]`, for a build for
/// `triple`: needed by a microcontroller's target, refused by the others.
pub fn select(triple: &str, chip: Option<&str>, board: &Board) -> Result<(), String> {
    let target = crate::targets::name_of(triple);
    let names = || {
        let all = CHIPS.iter().filter(|c| c.target == target);
        all.map(|c| format!("`{}`", c.name)).collect::<Vec<_>>().join(", ")
    };
    match (crate::targets::board(triple), chip.or(board.chip.as_deref())) {
        (false, None) => Ok(()),
        (false, Some(_)) => Err("`--chip` goes with a target that has no operating system, such as \
             `--target thumbv7em-none`"
            .into()),
        (true, None) => Err(format!(
            "a program for {0} is laid out in the memory of one chip: name it with `--chip`, or in dovy.toml with \
             `chip` under `[target.{0}]`, one of {1}",
            target,
            names()
        )),
        (true, Some(name)) => {
            let chip = CHIPS
                .iter()
                .find(|c| c.name == name)
                .ok_or_else(|| format!("unknown chip `{name}`; the chips of {target} are {}", names()))?;
            if chip.target != target {
                return Err(format!(
                    "the processor of `{name}` is not that one: build with `--target {}`",
                    chip.target
                ));
            }
            let stack = board.stack.unwrap_or((chip.ram.1 / 8).clamp(4 * K, 64 * K));
            if stack > chip.ram.1 / 2 {
                return Err(format!(
                    "a `stack` of {} KB is more than half of the {} KB of memory of `{name}`",
                    stack / K,
                    chip.ram.1 / K
                ));
            }
            // Several tasks fit in the memory, however small.
            let task = match chip.ram.1 / K {
                0..32 => 2 * K,
                32..64 => 4 * K,
                _ => 8 * K,
            };
            let task_stack = board.task_stack.unwrap_or(task);
            let _ = CHOSEN.set(Chosen { chip, stack, task_stack, heap: board.heap, pools: board.pools.clone() });
            Ok(())
        }
    }
}

/// The program that starts what is built for the chip, with its arguments:
/// QEMU for a board it emulates, and otherwise `probe-rs`, which writes the
/// flash through a debug probe and shows what the program prints.
pub fn runner() -> Option<Vec<String>> {
    let chip = CHOSEN.get()?.chip;
    let machine = match chip.name {
        "qemu-virt" => "virt",
        n if n.starts_with("mps2") || n == "microbit" => n,
        // The program is the whole flash: no loader goes before it.
        "esp32c3" => {
            let words = ["probe-rs", "run", "--chip", "esp32c3", "--binary-format", "elf"];
            return Some(words.map(String::from).to_vec());
        }
        n => return Some(["probe-rs", "run", "--chip", n].map(String::from).to_vec()),
    };
    let (qemu, more) = match chip.target.starts_with("riscv32") {
        true => ("qemu-system-riscv32", &["-bios", "none"][..]),
        false => ("qemu-system-arm", &[][..]),
    };
    let mut words = vec![qemu, "-M", machine];
    words.extend(more);
    words.extend(["-display", "none", "-monitor", "none", "-serial", "null"]);
    words.extend(["-semihosting-config", "enable=on,target=native", "-kernel"]);
    Some(words.into_iter().map(String::from).collect())
}

/// What the linker says when the `heap` of `dovy.toml` has no room.
const HEAP_TOO_LARGE: &str = "the heap does not fit";

/// The same of its `pools`.
const POOLS_TOO_LARGE: &str = "the pools do not fit";

/// The linker's script. The stack is at the start of the memory, so that
/// one that overflows leaves it and faults.
fn script(chosen: &Chosen) -> String {
    let Chosen { chip, stack, task_stack, heap, pools } = chosen;
    // Checked by the linker, which alone knows what the data takes.
    let end = match heap {
        Some(n) => {
            format!("__heap_base + {n};\n  ASSERT(__heap_end <= ORIGIN(RAM) + LENGTH(RAM), \"{HEAP_TOO_LARGE}\")")
        }
        None => "ORIGIN(RAM) + LENGTH(RAM);".into(),
    };
    // The table of the interrupts (`cortex.rs`), as long as the chip needs it.
    let lines = chip.lines;
    let vectors: String = (0..lines / 16).map(|n| format!("KEEP(*(.vectors.{n})) ")).collect();
    // What `dovy_runtime_web` (`blocks.rs`) reads: sizes and counts, then zeros.
    let table: String = pools.iter().map(|(size, count)| format!("LONG({size}) LONG({count}) ")).collect();
    // Where each part is in the flash, and where the data is read from.
    let (start, text, rodata, data, load) = match chip.name {
        "esp32c3" => {
            let flash = chip.flash.0;
            (
                format!("ORIGIN(FLASH) : AT(0) {{ {STARTS_DIRECTLY}"),
                format!(": AT(ADDR(.text) - {flash:#x})"),
                format!(
                    "(ALIGN(ADDR(.text) + SIZEOF(.text), 8) - {flash:#x} + {FLASH_AS_DATA:#x}) : AT(ADDR(.rodata) - \
                     {FLASH_AS_DATA:#x})"
                ),
                format!("ORIGIN(RAM) : AT(ADDR(.rodata) + SIZEOF(.rodata) - {FLASH_AS_DATA:#x})"),
                "ADDR(.rodata) + SIZEOF(.rodata)",
            )
        }
        _ => ("ORIGIN(FLASH) : {".into(), ":".into(), ": ALIGN(8)".into(), ": ALIGN(8)".into(), "LOADADDR(.data)"),
    };
    // The parts of the ESP32-C3's flash are named one by one, or the linker
    // adds one of its own for the file's headers.
    let (parts, in_flash, in_data, from_flash) = match chip.name {
        "esp32c3" => ("PHDRS { code PT_LOAD; read PT_LOAD; data PT_LOAD; }\n", " :code", " :read", " :data"),
        _ => ("", " > FLASH", " > FLASH", " AT > FLASH"),
    };
    let pooled: u64 = pools.iter().map(|(size, count)| u64::from(*size) * u64::from(*count)).sum();
    format!(
        "ENTRY(dovy_board_reset)
EXTERN(dovy_board_reset)
MEMORY {{
  FLASH (rx) : ORIGIN = {:#x}, LENGTH = {:#x}
  RAM (rwx) : ORIGIN = {:#x}, LENGTH = {:#x}
}}
{parts}__dovy_clock = {};
__task_stack = {};
__dovy_start = {};
__ram_start = {:#x};
__flash_start = ORIGIN(FLASH);
__flash_end = ORIGIN(FLASH) + LENGTH(FLASH);
__stack_top = ORIGIN(RAM);
SECTIONS {{
  .vectors {start} KEEP(*(.vectors)) {vectors}}}{in_flash}
  __dovy_lines = {lines};
  .text {text} {{ *(.text .text.*) }}{in_flash}
  .rodata {rodata} {{ *(.rodata .rodata.* .srodata .srodata.*) . = ALIGN(8); __pools = .; {table}LONG(0) LONG(0) }}{in_data}
  .data {data} {{ __data_start = .; *(.data .data.* .sdata .sdata.*) . = ALIGN(8); __data_end = .; }} > RAM{from_flash}
  __data_load = {load};
  .bss (NOLOAD) : ALIGN(8) {{ __bss_start = .; *(.sbss .sbss.* .bss .bss.* COMMON) . = ALIGN(8); __bss_end = .; }} > RAM
  __pools_base = ALIGN(16);
  __heap_base = __pools_base + {pooled};
  __ram_end = ORIGIN(RAM) + LENGTH(RAM);
  ASSERT(__heap_base <= __ram_end, \"{POOLS_TOO_LARGE}\")
  __heap_end = {end}
  /DISCARD/ : {{ *(.vectors.*) *(.ARM.exidx .ARM.exidx.* .ARM.extab .ARM.extab.* .eh_frame) }}
}}
",
        chip.flash.0,
        chip.flash.1,
        chip.ram.0 + stack,
        chip.ram.1 - stack,
        chip.hertz,
        task_stack,
        if bare() { "dovy_board_bare" } else { "dovy_board_start" },
        chip.ram.0
    )
}

/// Whether the program has no heap and no tasks: that of a `freestanding`
/// project, and not its tests.
fn bare() -> bool {
    dovy_hir::facts::bare_main()
}

/// The runtime functions a `freestanding` program calls whose place others
/// take, called `__wrap_…` in `dovy_runtime_web` (`board.rs`, and `brief.rs`
/// for the text of a failure).
const BARE: [&str; 20] = [
    "dovy_rt_trap_value",
    "dovy_rt_fail_value",
    "dovy_rt_uncaught",
    "dovy_rt_callback_failed",
    "dovy_rt_preempt_poll",
    "dovy_rt_retain",
    "dovy_rt_release",
    "dovy_rt_retain_str",
    "dovy_rt_release_str",
    "dovy_rt_retain_dyn",
    "dovy_rt_release_dyn",
    "dovy_rt_concat",
    "dovy_rt_concat3",
    "dovy_rt_concat4",
    "dovy_rt_fmt_i64",
    "dovy_rt_fmt_u64",
    "dovy_rt_fmt_f64",
    "dovy_rt_fmt_f32",
    "dovy_rt_fmt_bool",
    "dovy_rt_fmt_char",
];

/// What the runtime takes the program's blocks with, whose place others take
/// (`blocks.rs`) in a program with an `@Allocate` function or `pools`.
const BLOCKS: [&str; 4] =
    ["dovy_board_block", "dovy_board_block_class", "dovy_board_block_room", "dovy_board_block_free"];

/// Why a program was not linked: what the linker said, and the functions
/// it did not find.
pub struct Unlinked {
    pub message: String,
    pub missing: Vec<String>,
}

impl From<String> for Unlinked {
    fn from(message: String) -> Self {
        Unlinked { message, missing: Vec::new() }
    }
}

/// The functions the linker's messages say it did not find.
fn missing(said: &str) -> Vec<String> {
    let mut out: Vec<String> = said
        .lines()
        .filter_map(|l| l.split_once("undefined symbol: "))
        .map(|(_, name)| name.trim().to_string())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Whether the object has the program's `@Allocate` function: its symbol
/// is named only where it is defined, since the runtime alone calls it.
fn gives_memory(object: &Path) -> bool {
    let name = b"dovy_board_allocate\0";
    std::fs::read(object).is_ok_and(|o| o.windows(name.len()).any(|w| w == name))
}

pub fn link(object: &Path, runtime: &Path, output: &Path, release: bool) -> Result<(), Unlinked> {
    let chosen = CHOSEN.get().ok_or_else(|| "no chip was named with `--chip`".to_string())?;
    let gives = gives_memory(object);
    if chosen.heap.is_none() && gives {
        return Err("a program with an `@Allocate` function says how much memory it leaves to the stacks of its \
             tasks: write `heap` in dovy.toml, under `[target.NAME]`, like `heap = \"16 KB\"`; `board.spare` is the rest"
            .to_string()
            .into());
    }
    let layout = object.with_extension("ld");
    std::fs::write(&layout, script(chosen)).map_err(|e| format!("cannot write {}: {e}", layout.display()))?;
    let mut cmd = crate::toolchain::board_ld()?;
    cmd.args(["--gc-sections", "--error-limit=0"]).arg("-T").arg(&layout);
    if release {
        cmd.arg("--strip-debug");
    }
    if bare() {
        // Nothing is ever counted or freed, and a failure stops the
        // program: the runtime's own versions of these stay out of it.
        cmd.args(BARE.map(|f| format!("--wrap={f}")));
    }
    if gives || !chosen.pools.is_empty() {
        cmd.args(BLOCKS.map(|f| format!("--wrap={f}")));
    }
    cmd.arg(object).arg(runtime).arg("-o").arg(output);
    let shown = format!("{cmd:?}");
    let out = cmd.output().map_err(|e| format!("cannot run the linker: {e}"))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        if let (Some(heap), true) = (chosen.heap, said.contains(HEAP_TOO_LARGE)) {
            return Err(format!(
                "a `heap` of {} KB does not fit in the {} KB of memory of `{}`, after the {} KB of the stack and the \
                 program's data",
                heap / K,
                chosen.chip.ram.1 / K,
                chosen.chip.name,
                chosen.stack / K
            )
            .into());
        }
        if said.contains(POOLS_TOO_LARGE) {
            return Err(format!(
                "the `pools` do not fit in the {} KB of memory of `{}`, after the {} KB of the stack and the program's \
                 data",
                chosen.chip.ram.1 / K,
                chosen.chip.name,
                chosen.stack / K
            )
            .into());
        }
        let message = format!("linking failed\n  command: {shown}\n{said}");
        return Err(Unlinked { message, missing: missing(&said) });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_started_by_the_emulator_of_its_board() {
        assert!(runner().is_none());
        select("thumbv7em-none-eabi", Some("mps2-an386"), &Board::default()).unwrap();
        let words = runner().unwrap();
        assert_eq!(words[..3], ["qemu-system-arm", "-M", "mps2-an386"]);
        assert_eq!(words.last().unwrap(), "-kernel");
    }

    #[test]
    fn the_linker_says_what_it_did_not_find() {
        let said = "ld.lld: error: undefined symbol: dovy_rt_b\n>>> referenced by a.o\nld.lld: error: undefined symbol: \
                    dovy_rt_a\nld.lld: error: undefined symbol: dovy_rt_b\n";
        assert_eq!(missing(said), ["dovy_rt_a", "dovy_rt_b"]);
        assert!(missing("ld.lld: error: section '.text' will not fit").is_empty());
    }

    #[test]
    fn a_chip_goes_with_a_microcontroller() {
        let none = Board::default();
        assert!(select("aarch64-apple-darwin", None, &none).is_ok());
        assert!(select("aarch64-apple-darwin", Some("stm32f405"), &none).unwrap_err().contains("no operating system"));
        assert!(select("thumbv7em-none-eabi", None, &none).unwrap_err().contains("`stm32f411`"));
        assert!(select("thumbv7em-none-eabi", Some("z80"), &none).unwrap_err().contains("unknown chip"));
        let other = select("thumbv6m-none-eabi", Some("stm32f405"), &none).unwrap_err();
        assert!(other.contains("--target thumbv7em-none"), "{other}");
        let large = Board { chip: Some("stm32f401".into()), stack: Some(48 * K), ..Board::default() };
        assert!(select("thumbv7em-none-eabi", None, &large).unwrap_err().contains("more than half of the 64 KB"));
        let chip = CHIPS.iter().find(|c| c.name == "stm32f405").unwrap();
        let chosen = Chosen { chip, stack: 16 * K, task_stack: 4 * K, heap: Some(32 * K), pools: vec![(32, 4)] };
        assert!(script(&chosen).contains("__task_stack = 4096;"));
        assert!(script(&chosen).contains("__heap_end = __heap_base + 32768;"));
        assert!(script(&chosen).contains("LONG(32) LONG(4) LONG(0) LONG(0)"));
        assert!(script(&chosen).contains("__heap_base = __pools_base + 128;"));
        assert!(script(&Chosen { heap: None, ..chosen }).contains("__heap_end = ORIGIN(RAM) + LENGTH(RAM);"));
        let chosen = Chosen { chip, stack: 16 * K, task_stack: 4 * K, heap: None, pools: Vec::new() };
        assert!(script(&chosen).contains("ORIGIN = 0x20004000, LENGTH = 0x1c000"));
    }
}

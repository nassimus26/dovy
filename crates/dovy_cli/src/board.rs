// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Linking a program for a microcontroller (chapter 23.8): the memory of
//! the chip `--chip` names, and the script that lays the program out in it.

use std::path::Path;
use std::sync::OnceLock;

/// A chip: where its flash and its memory are and how large, and the speed
/// its processor starts at.
struct Chip {
    name: &'static str,
    flash: (u32, u32),
    ram: (u32, u32),
    hertz: u32,
}

const K: u32 = 1024;

/// The chips `dovy` knows. `mps2-an386` is the board QEMU emulates for
/// tests; the others start on their internal 16 MHz oscillator.
const CHIPS: [Chip; 5] = [
    Chip { name: "stm32f401", flash: (0x0800_0000, 256 * K), ram: (0x2000_0000, 64 * K), hertz: 16_000_000 },
    Chip { name: "stm32f405", flash: (0x0800_0000, 1024 * K), ram: (0x2000_0000, 128 * K), hertz: 16_000_000 },
    Chip { name: "stm32f407", flash: (0x0800_0000, 1024 * K), ram: (0x2000_0000, 128 * K), hertz: 16_000_000 },
    Chip { name: "stm32f411", flash: (0x0800_0000, 512 * K), ram: (0x2000_0000, 128 * K), hertz: 16_000_000 },
    Chip { name: "mps2-an386", flash: (0, 4096 * K), ram: (0x2000_0000, 4096 * K), hertz: 25_000_000 },
];

static CHOSEN: OnceLock<&Chip> = OnceLock::new();

/// Take the chip of `--chip` for a build for `triple`: needed by a
/// microcontroller's target, refused by the others.
pub fn select(triple: &str, chip: Option<&str>) -> Result<(), String> {
    let names = || CHIPS.iter().map(|c| format!("`{}`", c.name)).collect::<Vec<_>>().join(", ");
    match (crate::targets::board(triple), chip) {
        (false, None) => Ok(()),
        (false, Some(_)) => Err("`--chip` goes with a target that has no operating system, such as \
             `--target thumbv7em-none`"
            .into()),
        (true, None) => Err(format!(
            "a program for {} is laid out in the memory of one chip: name it with `--chip`, one of {}",
            crate::targets::name_of(triple),
            names()
        )),
        (true, Some(name)) => {
            let chip = CHIPS
                .iter()
                .find(|c| c.name == name)
                .ok_or_else(|| format!("unknown chip `{name}`; the chips are {}", names()))?;
            let _ = CHOSEN.set(chip);
            Ok(())
        }
    }
}

/// The linker's script. The stack is at the start of the memory, so that
/// one that overflows leaves it and faults.
fn script(chip: &Chip) -> String {
    let stack = (chip.ram.1 / 8).clamp(4 * K, 64 * K);
    format!(
        "ENTRY(dovy_board_reset)
EXTERN(dovy_board_reset)
MEMORY {{
  FLASH (rx) : ORIGIN = {:#x}, LENGTH = {:#x}
  RAM (rwx) : ORIGIN = {:#x}, LENGTH = {:#x}
}}
__dovy_clock = {};
__ram_start = {:#x};
__stack_top = ORIGIN(RAM);
SECTIONS {{
  .vectors ORIGIN(FLASH) : {{ KEEP(*(.vectors)) }} > FLASH
  .text : {{ *(.text .text.*) }} > FLASH
  .rodata : ALIGN(8) {{ *(.rodata .rodata.*) . = ALIGN(8); }} > FLASH
  .data : ALIGN(8) {{ __data_start = .; *(.data .data.*) . = ALIGN(8); __data_end = .; }} > RAM AT > FLASH
  __data_load = LOADADDR(.data);
  .bss (NOLOAD) : ALIGN(8) {{ __bss_start = .; *(.bss .bss.* COMMON) . = ALIGN(8); __bss_end = .; }} > RAM
  __heap_base = .;
  __heap_end = ORIGIN(RAM) + LENGTH(RAM);
  /DISCARD/ : {{ *(.ARM.exidx .ARM.exidx.* .ARM.extab .ARM.extab.*) }}
}}
",
        chip.flash.0,
        chip.flash.1,
        chip.ram.0 + stack,
        chip.ram.1 - stack,
        chip.hertz,
        chip.ram.0
    )
}

pub fn link(object: &Path, runtime: &Path, output: &Path, release: bool) -> Result<(), String> {
    let chip = CHOSEN.get().ok_or("no chip was named with `--chip`")?;
    let layout = object.with_extension("ld");
    std::fs::write(&layout, script(chip)).map_err(|e| format!("cannot write {}: {e}", layout.display()))?;
    let mut cmd = crate::toolchain::board_ld()?;
    cmd.arg("--gc-sections").arg("-T").arg(&layout);
    if release {
        cmd.arg("--strip-debug");
    }
    cmd.arg(object).arg(runtime).arg("-o").arg(output);
    let shown = format!("{cmd:?}");
    let out = cmd.output().map_err(|e| format!("cannot run the linker: {e}"))?;
    if !out.status.success() {
        return Err(format!("linking failed\n  command: {shown}\n{}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chip_goes_with_a_microcontroller() {
        assert!(select("aarch64-apple-darwin", None).is_ok());
        assert!(select("aarch64-apple-darwin", Some("stm32f405")).unwrap_err().contains("no operating system"));
        assert!(select("thumbv7em-none-eabi", None).unwrap_err().contains("`stm32f411`"));
        assert!(select("thumbv7em-none-eabi", Some("z80")).unwrap_err().contains("unknown chip"));
        assert!(script(&CHIPS[1]).contains("ORIGIN = 0x20004000, LENGTH = 0x1c000"));
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Builds for a microcontroller (`thumbv7em-none`, chapter 23.8), run by
//! QEMU's `mps2-an386`, a Cortex-M4 with no operating system, and for some
//! by a board of each other Cortex-M: a program of
//! `tests/board/`, programs of the conformance suite compared with their
//! recorded output, and what a program that goes wrong says.
//!
//! The target is tested when this `dovy` carries its runtime
//! (`DOVY_RUNTIME_TARGETS=thumbv7em-none-eabi,...`) and `ld.lld` and
//! `qemu-system-arm` are installed; otherwise the test says what it
//! skipped, or fails when `DOVY_BOARD_REQUIRED` is set.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn build(source: &Path, out: &Path, chip: &str, release: bool) -> Output {
    build_for("thumbv7em-none", source, out, chip, release)
}

fn build_for(target: &str, source: &Path, out: &Path, chip: &str, release: bool) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.args(["build", "--target", target, "--chip", chip, "-o"]).arg(out);
    if release {
        c.arg("--release");
    }
    c.arg(source).env("NO_COLOR", "1").output().expect("dovy runs")
}

fn skipped(why: &str) {
    assert!(std::env::var_os("DOVY_BOARD_REQUIRED").is_none(), "DOVY_BOARD_REQUIRED is set, but: {why}");
    eprintln!("skipped: {why}");
}

/// A directory for the test `name`, or `None` when the target cannot be
/// built and run here.
fn ready(name: &str) -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("empty.dovy");
    std::fs::write(&source, "fun main() {}\n").unwrap();
    let o = build(&source, &dir.join("empty"), "mps2-an386", false);
    if !o.status.success() {
        let why = text(&o.stderr);
        assert!(why.contains("carries the runtime for") || why.contains("needs LLVM's"), "{why}");
        skipped(&why);
        return None;
    }
    if Command::new("qemu-system-arm").arg("--version").output().is_err() {
        skipped("qemu-system-arm is not installed");
        return None;
    }
    Some(dir)
}

/// Run `program` in the emulator, for a minute at most: its output, its
/// errors and its status, which is `None` when it did not end.
fn emulate(program: &Path) -> (String, String, Option<i32>) {
    emulate_on("mps2-an386", program)
}

fn emulate_on(machine: &str, program: &Path) -> (String, String, Option<i32>) {
    let file = |end: &str| program.with_extension(end);
    let riscv = machine == "virt" || machine.starts_with("sifive");
    let mut command = match esp_emulator() {
        // It starts from its ROM, with the program in its flash.
        Some(emulator) if machine == "esp32c3" => {
            std::fs::write(file("flash"), flash_image(program, 4 << 20)).unwrap();
            let mut c = Command::new(emulator);
            c.arg("-drive").arg(format!("file={},if=mtd,format=raw", file("flash").display()));
            c
        }
        _ => {
            let mut c = Command::new(if riscv { "qemu-system-riscv32" } else { "qemu-system-arm" });
            c.args(if riscv { ["-bios", "none"].as_slice() } else { &[] }).arg("-kernel").arg(program);
            c
        }
    };
    let mut child = command
        .args(["-M", machine, "-display", "none", "-monitor", "none", "-serial"])
        .arg(format!("file:{}", file("serial").display()))
        .args(["-semihosting-config", "enable=on,target=native"])
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(file("stdout")).unwrap())
        .stderr(std::fs::File::create(file("stderr")).unwrap())
        .spawn()
        .expect("the emulator runs");
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s.code();
        }
        if start.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            child.wait().unwrap();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let read = |end: &str| text(&std::fs::read(file(end)).unwrap());
    (read("stdout"), read("stderr"), status)
}

#[test]
fn a_program_runs_on_a_microcontroller() {
    let Some(dir) = ready("board-hello") else { return };
    let source = root().join("tests/board/hello.dovy");
    let want = std::fs::read_to_string(root().join("tests/board/hello.out")).unwrap();
    for release in [false, true] {
        let out = dir.join(if release { "hello-release" } else { "hello-dev" });
        let o = build(&source, &out, "mps2-an386", release);
        assert!(o.status.success(), "{}", text(&o.stderr));
        let (got, err, status) = emulate(&out);
        assert!(got == want && status == Some(0), "release {release}: {status:?}\n{got}{err}");
    }
    // The same program fits a chip one buys.
    let out = dir.join("hello-stm32");
    let o = build(&source, &out, "stm32f405", true);
    assert!(o.status.success(), "{}", text(&o.stderr));
}

#[test]
fn a_function_of_the_program_handles_an_interrupt() {
    let Some(dir) = ready("board-handler") else { return };
    let want = std::fs::read_to_string(root().join("tests/board/handler.out")).unwrap();
    for release in [false, true] {
        let out = dir.join(if release { "handler-release" } else { "handler-dev" });
        let o = build(&root().join("tests/board/handler.dovy"), &out, "mps2-an386", release);
        assert!(o.status.success(), "{}", text(&o.stderr));
        let (got, err, status) = emulate(&out);
        // It ends on a wait inside `critical`.
        let stopped = err.contains("a wait inside `critical`") && status == Some(70);
        assert!(got == want && stopped, "release {release}: {status:?}\n{got}{err}");
    }
}

/// The bytes of the flash the 32-bit ELF file `program` fills.
fn flash(program: &Path) -> usize {
    let b = std::fs::read(program).unwrap();
    let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let half = |at: usize| usize::from(u16::from_le_bytes(b[at..at + 2].try_into().unwrap()));
    (0..half(44)).map(|i| word(28) + i * half(42)).filter(|&h| word(h) == 1).map(|h| word(h + 16)).sum()
}

/// The emulator of the ESP32-C3, Espressif's own version of QEMU, which has
/// the same name as the other: `DOVY_ESP_QEMU` says where it is.
fn esp_emulator() -> Option<PathBuf> {
    std::env::var_os("DOVY_ESP_QEMU").map(PathBuf::from)
}

/// What a flash of `size` bytes holds once the 32-bit ELF file `program` is
/// written to it.
fn flash_image(program: &Path, size: usize) -> Vec<u8> {
    let b = std::fs::read(program).unwrap();
    let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let half = |at: usize| usize::from(u16::from_le_bytes(b[at..at + 2].try_into().unwrap()));
    let mut image = vec![0xff; size];
    for h in (0..half(44)).map(|i| word(28) + i * half(42)).filter(|&h| word(h) == 1) {
        let (from, to, len) = (word(h + 4), word(h + 12), word(h + 16));
        image[to..to + len].copy_from_slice(&b[from..from + len]);
    }
    image
}

/// The ESP32-C3, whose timer, interrupts and flash are not those of the
/// other RISC-V chips.
#[test]
fn a_program_runs_on_an_esp32c3() {
    let Some(dir) = ready("board-esp32c3") else { return };
    let target = "riscv32imc-none";
    let board = root().join("tests/board");
    let deep = "fun deep(n: Int): Int = if n == 0 then 0 else deep(n + 1) + n % 7\n\nfun main() {\n    BODY\n}\n";
    let main = dir.join("deep-main.dovy");
    std::fs::write(&main, deep.replace("BODY", "print(deep(1))")).unwrap();
    let task = dir.join("deep-task.dovy");
    std::fs::write(&task, deep.replace("BODY", "let t = async { deep(1) }\n    print(await t)")).unwrap();
    let mut wrong = Vec::new();
    for (source, says, ends) in [
        (board.join("esp32c3.dovy"), "division by zero", 70),
        (main, "stack overflow", 70),
        (task, "stack overflow", 70),
        (root().join("tests/conformance/run/maps.dovy"), "", 0),
        (root().join("tests/conformance/run/floats.dovy"), "", 0),
        (root().join("tests/conformance/run/channels.dovy"), "", 0),
    ] {
        let name = source.file_stem().unwrap().to_str().unwrap();
        // A release turns the calls of `deep` into a loop.
        let builds: &[bool] = if name.starts_with("deep") { &[false] } else { &[false, true] };
        for &release in builds {
            let out = dir.join(format!("{name}-{release}"));
            let o = build_for(target, &source, &out, "esp32c3", release);
            if !o.status.success() {
                wrong.push(format!("{name}: {}", text(&o.stderr)));
                continue;
            }
            if esp_emulator().is_none() {
                continue;
            }
            let want = std::fs::read_to_string(source.with_extension("out")).unwrap_or_default();
            let (got, err, status) = emulate_on("esp32c3", &out);
            if got != want || !err.contains(says) || status != Some(ends) {
                let serial = std::fs::read(out.with_extension("serial")).unwrap_or_default();
                wrong.push(format!("{name}, release {release}: {status:?}\n{got}{err}\n{}", text(&serial)));
            }
        }
    }
    let bytes = flash(&bare_for(target, &dir, "lamp", "esp32c3", true));
    eprintln!("lamp on esp32c3: {bytes} bytes");
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
    if esp_emulator().is_none() {
        eprintln!("skipped: DOVY_ESP_QEMU does not say where Espressif's qemu-system-riscv32 is: built, not run");
    }
}

#[test]
fn a_small_program_stays_small() {
    let Some(dir) = ready("board-size") else { return };
    let out = dir.join("blink");
    let o = build(&root().join("tests/board/blink.dovy"), &out, "stm32f405", true);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let bytes = flash(&out);
    eprintln!("blink: {bytes} bytes");
    assert!(bytes < 10 << 10, "tests/board/blink.dovy fills {bytes} bytes");
    // Tasks, the clock and a log on a serial port.
    let source = root().join("tests/board/serial.dovy");
    for (chip, release) in [("mps2-an386", false), ("mps2-an386", true), ("stm32f405", true)] {
        let out = dir.join(format!("serial-{chip}-{release}"));
        let o = build(&source, &out, chip, release);
        assert!(o.status.success(), "{}", text(&o.stderr));
        if chip == "stm32f405" {
            let bytes = flash(&out);
            eprintln!("serial: {bytes} bytes");
            assert!(bytes < 16 << 10, "tests/board/serial.dovy fills {bytes} bytes");
            continue;
        }
        let (got, err, status) = emulate(&out);
        assert!(got.is_empty() && status == Some(0), "release {release}: {status:?}\n{got}{err}");
        let sent = std::fs::read_to_string(out.with_extension("serial")).unwrap();
        assert_eq!(sent, "tick 1\ntick 2\ntick 3\ndone\n");
    }
}

#[test]
fn a_program_uses_registers_and_interrupts() {
    let Some(dir) = ready("board-registers") else { return };
    let want = std::fs::read_to_string(root().join("tests/board/registers.out")).unwrap();
    for release in [false, true] {
        let out = dir.join(if release { "registers-release" } else { "registers-dev" });
        let o = build(&root().join("tests/board/registers.dovy"), &out, "mps2-an386", release);
        assert!(o.status.success(), "{}", text(&o.stderr));
        let (got, err, status) = emulate(&out);
        assert!(got == want && status == Some(0), "release {release}: {status:?}\n{got}{err}");
        assert_eq!(std::fs::read_to_string(out.with_extension("serial")).unwrap(), "from the serial port\n");
    }
}

const PROGRAMS: [&str; 34] = [
    // Tasks that wait for each other, for a lock, for a time. Not
    // `fiber_stacks`, whose tasks need stacks larger than the 8 KB here.
    "lazy_let",
    "fibers",
    "channels",
    "cancellation",
    "wait_cancel",
    "locked",
    "timeout_cancelled_from_outside",
    "task_failure",
    "task_turns",
    "unawaited_failure",
    "deadlock",
    "par_map_race",
    "sync_concurrent_map_growth",
    "context_plain_values",
    // Everything else.
    "float_text",
    "append_parts",
    "string_append",
    "strings",
    "string_api",
    "string_builder",
    "sort_strings",
    "maps",
    "floats",
    "traits",
    "enums",
    "generics",
    "classes",
    "cycles",
    "collections_weak_cache",
    "close_failure",
    "cast_failure",
    "json",
    "regex",
    "sort_radix",
];

#[test]
fn conformance_programs_run_on_a_microcontroller() {
    let Some(dir) = ready("board-suite") else { return };
    let run = root().join("tests/conformance/run");
    let mut wrong = Vec::new();
    for name in PROGRAMS {
        let out = dir.join(name);
        let o = build(&run.join(format!("{name}.dovy")), &out, "mps2-an386", false);
        if !o.status.success() {
            wrong.push(format!("{name}: {}", text(&o.stderr)));
            continue;
        }
        let status = std::fs::read_to_string(run.join(format!("{name}.status"))).ok();
        let status: i32 = status.map_or(0, |s| s.trim().parse().unwrap());
        let failed = run.join(format!("{name}.fail")).exists();
        let want = std::fs::read_to_string(run.join(format!("{name}.out"))).unwrap();
        let (got, err, code) = emulate(&out);
        if got != want || (!failed && code != Some(status)) {
            wrong.push(format!("{name}: {code:?}\n{got}{err}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
}

#[test]
fn a_program_that_goes_wrong_says_so() {
    let Some(dir) = ready("board-wrong") else { return };
    for (name, body, says) in [
        ("index", "let xs = [1, 2, 3]\n    print(xs[xs.count + 4])", "failure: "),
        ("deep", "print(deep(1))", "stack overflow"),
        ("deep-task", "let t = async { deep(1) }\n    print(await t)", "stack overflow"),
        ("memory", "var all: List<Int> = []\n    while true {\n        all.add(1)\n    }", "out of memory"),
    ] {
        let source = dir.join(format!("{name}.dovy"));
        let deep = "fun deep(n: Int): Int = if n == 0 then 0 else deep(n + 1) + n % 7\n";
        std::fs::write(&source, format!("{deep}\nfun main() {{\n    {body}\n}}\n")).unwrap();
        let out = dir.join(name);
        let o = build(&source, &out, "mps2-an386", false);
        assert!(o.status.success(), "{}", text(&o.stderr));
        let (_, err, status) = emulate(&out);
        assert!(err.contains(says) && status == Some(70), "{name}: {status:?}\n{err}");
    }
}

/// A project names its chip and its stacks in `dovy.toml`, and a package
/// that needs an operating system is refused.
#[test]
fn a_project_describes_its_microcontroller() {
    let Some(dir) = ready("board-project") else { return };
    let toml = |extra: &str| {
        format!(
            "[package]\nname = \"deep\"\nversion = \"0.1.0\"\n\n[profile]\nruntime = \"embedded\"\n\n\
             [target.thumbv7em-none]\nchip = \"mps2-an386\"\n{extra}"
        )
    };
    let source = "fun deep(n: Int): Int = if n == 0 then 0 else deep(n - 1) + n % 7\n\n\
                  fun main() {\n    let t = async { deep(400) }\n    print(await t)\n}\n";
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.dovy"), source).unwrap();
    let make = |extra: &str| {
        std::fs::write(dir.join("dovy.toml"), toml(extra)).unwrap();
        let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
        c.args(["build", "--target", "thumbv7em-none", "-o"]).arg(dir.join("deep"));
        c.arg(&dir).env("NO_COLOR", "1").output().expect("dovy runs")
    };
    for (stack, ends) in [("2 KB", 70), ("64 KB", 0)] {
        let o = make(&format!("task-stack = \"{stack}\"\n"));
        assert!(o.status.success(), "{}", text(&o.stderr));
        let (got, err, status) = emulate(&dir.join("deep"));
        assert!(status == Some(ends), "{stack}: {status:?}\n{got}{err}");
        assert!(if ends == 0 { got == "1198\n" } else { err.contains("stack overflow") }, "{stack}: {got}{err}");
    }
    // The heap has the size the project says: `deep` needs 64 KB for the
    // stack of its task.
    for (heap, ends) in [("48 KB", 70), ("80 KB", 0)] {
        let o = make(&format!("task-stack = \"64 KB\"\nheap = \"{heap}\"\n"));
        assert!(o.status.success(), "{}", text(&o.stderr));
        let (got, err, status) = emulate(&dir.join("deep"));
        assert!(status == Some(ends), "{heap}: {status:?}\n{got}{err}");
        assert!(if ends == 0 { got == "1198\n" } else { err.contains("out of memory") }, "{heap}: {got}{err}");
    }
    let o = make("heap = \"4 MB\"\n");
    assert!(text(&o.stderr).contains("a `heap` of 4096 KB does not fit in the 4096 KB"), "{}", text(&o.stderr));
    let lib = dir.join("files");
    std::fs::create_dir_all(lib.join("src")).unwrap();
    std::fs::write(lib.join("src/lib.dovy"), "pub fun one(): Int = 1\n").unwrap();
    std::fs::write(lib.join("dovy.toml"), "[package]\nname = \"files\"\nversion = \"0.1.0\"\nruntime = [\"hosted\"]\n")
        .unwrap();
    let o = make("\n[dependencies]\nfiles = { path = \"files\" }\n");
    assert!(text(&o.stderr).contains("package `files` does not run on"), "{}", text(&o.stderr));
}

/// A program gives its own memory, or takes it from pools of blocks.
#[test]
fn a_program_chooses_where_its_memory_comes_from() {
    let Some(dir) = ready("board-memory") else { return };
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let make = |source: &str, keys: &str, release: bool| {
        let toml = format!(
            "[package]\nname = \"memory\"\nversion = \"0.1.0\"\n\n[profile]\nruntime = \"embedded\"\n\n\
             [target.thumbv7em-none]\nchip = \"mps2-an386\"\n{keys}"
        );
        std::fs::write(dir.join("dovy.toml"), toml).unwrap();
        std::fs::write(dir.join("src/main.dovy"), source).unwrap();
        let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
        c.args(["build", "--target", "thumbv7em-none", "-o"]).arg(dir.join("memory"));
        if release {
            c.arg("--release");
        }
        c.arg(&dir).env("NO_COLOR", "1").output().expect("dovy runs")
    };
    let own = std::fs::read_to_string(root().join("tests/board/allocator.dovy")).unwrap();
    let want = std::fs::read_to_string(root().join("tests/board/allocator.out")).unwrap();
    for release in [false, true] {
        let o = make(&own, "heap = \"64 KB\"\n", release);
        assert!(o.status.success(), "{}", text(&o.stderr));
        let (got, err, status) = emulate(&dir.join("memory"));
        // It ends when it has no block left to give.
        assert!(got == want && err.contains("out of memory") && status == Some(70), "{status:?}\n{got}{err}");
    }
    let o = make(&own, "", false);
    assert!(text(&o.stderr).contains("write `heap` in dovy.toml"), "{}", text(&o.stderr));
    // Lists of a hundred thousand numbers in all, one after the other, in a
    // heap that has room for the task's stack alone.
    let source = "fun main() {\n    var total = 0\n    for i in 0..<1000 {\n        let xs = (0..<100).toList()\n        \
                  total += xs.sum() + (await async { \"the number $i\".byteCount })\n    }\n    print(total)\n}\n";
    let pooled = "heap = \"24 KB\"\npools = { 32 = 32, 64 = 16, 256 = 8, 2048 = 4 }\n";
    for release in [false, true] {
        let o = make(source, pooled, release);
        assert!(o.status.success(), "{}", text(&o.stderr));
        let (got, err, status) = emulate(&dir.join("memory"));
        assert!(got == "4963890\n" && status == Some(0), "{status:?}\n{got}{err}");
    }
    let o = make(source, "pools = { 32768 = 200 }\n", false);
    assert!(text(&o.stderr).contains("the `pools` do not fit in the 4096 KB"), "{}", text(&o.stderr));
}

/// The registers `dovy bind svd` makes of an SVD file reach the devices.
#[test]
fn the_registers_of_an_svd_file_work() {
    let Some(dir) = ready("board-svd") else { return };
    let board = root().join("tests/board");
    let dovy = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).env("NO_COLOR", "1").output().expect("dovy runs");
        assert!(o.status.success(), "{}", text(&o.stderr));
    };
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::copy(board.join("bound.dovy"), dir.join("src/main.dovy")).unwrap();
    let toml = "[package]\nname = \"bound\"\nversion = \"0.1.0\"\n\n[target.thumbv7em-none]\nchip = \"mps2-an386\"\n";
    std::fs::write(dir.join("dovy.toml"), toml).unwrap();
    dovy(&["bind", "svd", board.join("chip.svd").to_str().unwrap(), "-o", dir.join("src/chip").to_str().unwrap()]);
    let want = std::fs::read_to_string(board.join("bound.out")).unwrap();
    for release in [false, true] {
        let out = dir.join(if release { "bound-release" } else { "bound-dev" });
        let mut args = vec!["build", "--target", "thumbv7em-none", "-o", out.to_str().unwrap()];
        args.extend(release.then_some("--release"));
        args.push(dir.to_str().unwrap());
        dovy(&args);
        let (got, err, status) = emulate(&out);
        assert!(got == want && status == Some(0), "release {release}: {status:?}\n{got}{err}");
    }
}

/// A project of `runtime = "freestanding"` whose program is
/// `tests/board/NAME.dovy`, built for `chip` in `dir`.
fn bare(dir: &Path, name: &str, chip: &str, release: bool) -> PathBuf {
    bare_for("thumbv7em-none", dir, name, chip, release)
}

fn bare_for(target: &str, dir: &Path, name: &str, chip: &str, release: bool) -> PathBuf {
    let at = dir.join(name);
    std::fs::create_dir_all(at.join("src")).unwrap();
    std::fs::copy(root().join(format!("tests/board/{name}.dovy")), at.join("src/main.dovy")).unwrap();
    let toml = format!(
        "[package]\nname = \"bare\"\nversion = \"0.1.0\"\n\n[profile]\nruntime = \"freestanding\"\n\n\
         [target.{target}]\nchip = \"{chip}\"\n"
    );
    std::fs::write(at.join("dovy.toml"), toml).unwrap();
    let out = at.join(if release { "release.elf" } else { "dev.elf" });
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.args(["build", "--target", target, "-o"]).arg(&out).args(release.then_some("--release")).arg(&at);
    let o = c.env("NO_COLOR", "1").output().expect("dovy runs");
    assert!(o.status.success(), "{}", text(&o.stderr));
    out
}

/// A program with no heap and no tasks runs, stops at a failure through its
/// `@PanicHandler`, and is small.
#[test]
fn a_program_needs_no_heap_and_no_tasks() {
    let Some(dir) = ready("board-bare") else { return };
    let want = std::fs::read_to_string(root().join("tests/board/bare.out")).unwrap();
    for release in [false, true] {
        let (got, err, status) = emulate(&bare(&dir, "bare", "mps2-an386", release));
        assert!(got == want && status == Some(70), "release {release}: {status:?}\n{got}{err}");
        let site = err.strip_prefix("failure: division by zero\n  at ").unwrap_or("");
        assert!(site.contains("main.dovy:"), "release {release}: {err}");
    }
    let bytes = flash(&bare(&dir, "lamp", "stm32f405", true));
    eprintln!("lamp: {bytes} bytes");
    assert!(bytes < 3 << 10, "tests/board/lamp.dovy fills {bytes} bytes");
}

/// The text of a failure needs no heap: a condition says what the values
/// were.
#[test]
fn a_condition_says_its_values_with_no_heap() {
    let Some(dir) = ready("board-condition") else { return };
    let want = std::fs::read_to_string(root().join("tests/board/condition.out")).unwrap();
    for release in [false, true] {
        let (got, err, status) = emulate(&bare(&dir, "condition", "mps2-an386", release));
        assert!(got == want && status == Some(70), "release {release}: {status:?}\n{got}{err}");
        let text = "failure: `half` requires `on and n > 0 and x < 1.0`: on is true, n is -70, x is 0.5\n  at ";
        assert!(err.starts_with(text), "release {release}: {err}");
    }
}

/// One program runs on every Cortex-M, and a stack that overflows is said.
#[test]
fn every_cortex_runs_the_same_program() {
    let Some(dir) = ready("board-every") else { return };
    let source = root().join("tests/board/any.dovy");
    let want = std::fs::read_to_string(root().join("tests/board/any.out")).unwrap();
    let deep = dir.join("deep.dovy");
    let body = "fun deep(n: Int): Int = if n == 0 then 0 else deep(n + 1) + n % 7\n\n\
                fun main() {\n    let t = async { deep(1) }\n    print(await t)\n}\n";
    std::fs::write(&deep, body).unwrap();
    let mut wrong = Vec::new();
    for (target, machine, sold) in [
        ("thumbv6m-none", "microbit", "stm32g071"),
        ("thumbv7m-none", "mps2-an385", "stm32f103"),
        ("thumbv7em-none", "mps2-an386", "stm32f405"),
        ("thumbv8m-none", "mps2-an505", "stm32u575"),
    ] {
        for release in [false, true] {
            let out = dir.join(format!("{machine}-{release}"));
            let o = build_for(target, &source, &out, machine, release);
            if !o.status.success() {
                wrong.push(format!("{machine}: {}", text(&o.stderr)));
                continue;
            }
            let (got, err, status) = emulate_on(machine, &out);
            let ended = err.contains("division by zero") && status == Some(70);
            if got != want || !ended {
                wrong.push(format!("{machine}, release {release}: {status:?}\n{got}{err}"));
            }
        }
        // The Cortex-M0 has nothing that watches the stack of a task, which
        // stops where the memory does.
        let out = dir.join(format!("{machine}-deep"));
        let o = build_for(target, &deep, &out, machine, false);
        assert!(o.status.success(), "{}", text(&o.stderr));
        let (_, err, status) = emulate_on(machine, &out);
        if !err.contains("stack overflow") || status != Some(70) {
            wrong.push(format!("{machine}, a stack that overflows: {status:?}\n{err}"));
        }
        let bytes = flash(&bare_for(target, &dir, "lamp", sold, true));
        eprintln!("lamp on {sold}: {bytes} bytes");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
}

/// Tasks, the clock and interrupts on a RISC-V: the board of QEMU's own,
/// and a chip with 16 KB of memory.
#[test]
fn a_program_runs_on_a_riscv() {
    let Some(dir) = ready("board-riscv") else { return };
    let target = "riscv32imac-none";
    let board = root().join("tests/board");
    let deep = "fun deep(n: Int): Int = if n == 0 then 0 else deep(n + 1) + n % 7\n\nfun main() {\n    BODY\n}\n";
    let main = dir.join("deep-main.dovy");
    std::fs::write(&main, deep.replace("BODY", "print(deep(1))")).unwrap();
    let task = dir.join("deep-task.dovy");
    std::fs::write(&task, deep.replace("BODY", "let t = async { deep(1) }\n    print(await t)")).unwrap();
    let mut wrong = Vec::new();
    for (source, chip, machine, says, ends) in [
        (board.join("riscv.dovy"), "qemu-virt", "virt", "division by zero", 70),
        (board.join("fe310.dovy"), "fe310", "sifive_e,revb=on", "", 0),
        (main.clone(), "qemu-virt", "virt", "stack overflow", 70),
        (main, "fe310", "sifive_e,revb=on", "stack overflow", 70),
        (task, "qemu-virt", "virt", "stack overflow", 70),
    ] {
        let name = source.file_stem().unwrap().to_str().unwrap();
        // A release turns the calls of `deep` into a loop.
        let builds: &[bool] = if name.starts_with("deep") { &[false] } else { &[false, true] };
        for &release in builds {
            let out = dir.join(format!("{name}-{chip}-{release}"));
            let o = build_for(target, &source, &out, chip, release);
            if !o.status.success() {
                wrong.push(format!("{name}: {}", text(&o.stderr)));
                continue;
            }
            let want = std::fs::read_to_string(source.with_extension("out")).unwrap_or_default();
            let (got, err, status) = emulate_on(machine, &out);
            if got != want || !err.contains(says) || status != Some(ends) {
                wrong.push(format!("{name} on {chip}, release {release}: {status:?}\n{got}{err}"));
            }
        }
    }
    let bytes = flash(&bare_for(target, &dir, "lamp", "fe310", true));
    eprintln!("lamp on fe310: {bytes} bytes");
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
}

/// `dovy run` and `dovy test` start a board's programs in its emulator, and
/// say what is missing for a chip.
#[test]
fn a_board_runs_and_tests_a_project() {
    let Some(dir) = ready("board-tests") else { return };
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    let dovy = |args: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
        let o = c.args(args).current_dir(&dir).env("NO_COLOR", "1").output().expect("dovy runs");
        (text(&o.stdout), text(&o.stderr), o.status.code())
    };
    let half = "pub fun half(n: Int): Int = n / 2\n\n";
    write(
        "src/half_test.dovy",
        "const OS: String = Target.os()\n\ntest \"halves\" {\n    assert half(8) == 4\n    let t = async { half(6) }\n    assert await t == 3\n}\n\n\
           test \"the target\" {\n    assert OS == \"none\"\n}\n",
    );
    for (runtime, target, chip) in [
        ("embedded", "thumbv7em-none", "mps2-an386"),
        ("freestanding", "thumbv7em-none", "mps2-an386"),
        ("embedded", "riscv32imac-none", "qemu-virt"),
    ] {
        let toml = format!(
            "[package]\nname = \"half\"\nversion = \"0.1.0\"\n\n[profile]\nruntime = \"{runtime}\"\n\n\
             [target.{target}]\nchip = \"{chip}\"\n"
        );
        write("dovy.toml", &toml);
        write(
            "src/main.dovy",
            &format!(
                "{half}fun main() {{\n    print(\"on\")\n    print(if half(4) == 2 then \"two\" else \"no\")\n}}\n"
            ),
        );
        let (out, err, status) = dovy(&["run", "--target", target]);
        assert!(out == "on\ntwo\n" && status == Some(0), "{runtime} {chip}: {status:?}\n{out}{err}");
        let (out, err, status) = dovy(&["test", "--target", target]);
        assert!(
            err.contains("ok. 2 passed, 0 failed") && status == Some(0),
            "{runtime} {chip}: {status:?}\n{out}{err}"
        );
    }
    write("src/main.dovy", &format!("{}fun main() {{}}\n", half.replace("/ 2", "/ 3")));
    let (_, err, status) = dovy(&["test", "--target", "riscv32imac-none"]);
    assert!(err.contains("FAIL test \"halves\"") && status == Some(1), "{status:?}\n{err}");
    // A chip needs a probe, which this machine has not.
    let (_, err, status) = dovy(&["run", "--target", "riscv32imac-none", "--chip", "fe310"]);
    assert!(err.contains("`probe-rs` starts programs on this chip") && status == Some(1), "{status:?}\n{err}");
}

/// A program that needs a part of the runtime a chip has not is refused,
/// with the way to it from the project's own function.
#[test]
fn what_a_board_lacks_is_named() {
    let Some(dir) = ready("board-lacks") else { return };
    let source = dir.join("lacks.dovy");
    let program = "import fs\nimport net\n\nfun load(path: String): String = fs.readText(path).ok() ?? \"\"\n\n\
                   fun reaches(): Bool = net.TcpStream.connect(\"example.com\", 80).ok() != null\n\n\
                   fun main() {\n    print(load(\"a.txt\"))\n    print(reaches())\n}\n";
    std::fs::write(&source, program).unwrap();
    let o = build(&source, &dir.join("lacks"), "mps2-an386", false);
    let err = text(&o.stderr);
    assert!(!o.status.success() && !err.contains("linking failed"), "{err}");
    assert!(err.contains("`load` needs files, which a microcontroller does not have: load → "), "{err}");
    assert!(err.contains("`reaches` needs the network, which a microcontroller does not have: reaches → "), "{err}");
    assert!(err.contains("lacks.dovy:4:5") && err.contains("could not compile `lacks`: 2 errors"), "{err}");
}

/// `log` writes to the errors' output there too.
#[test]
fn a_board_logs() {
    let Some(dir) = ready("board-log") else { return };
    let source = dir.join("logs.dovy");
    std::fs::write(&source, "import log\n\nfun main() {\n    log.warn(\"too hot\")\n    print(\"on\")\n}\n").unwrap();
    let o = build(&source, &dir.join("logs"), "mps2-an386", false);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let (got, err, status) = emulate(&dir.join("logs"));
    assert!(got == "on\n" && err.contains("too hot") && status == Some(0), "{status:?}\n{got}{err}");
}

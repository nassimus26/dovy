// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! AWS-LC compiled for WebAssembly (chapter 17.8): its portable C, with the
//! few functions of C's library that it calls (`dovy_runtime_web/crypto`),
//! for the runtime of programs that use `crypto` or `tls`. It needs a
//! clang that writes WebAssembly, which Apple's does not; without one the
//! `dovy` tool is built all the same, and refuses those programs.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The version whose names `crypto.rs` calls.
const VERSION: &str = "0.47.0";
const PREFIX: &str = "aws_lc_0_47_0";

pub struct AwsLc {
    archiver: PathBuf,
    objects: Vec<PathBuf>,
}

impl AwsLc {
    /// `runtime`'s members and AWS-LC's in the archive `out`.
    pub fn add_to(&self, runtime: &Path, out: &Path) -> bool {
        std::fs::copy(runtime, out).unwrap();
        // Windows takes at most 32,767 characters: a part at a time.
        self.objects.chunks(64).all(|part| {
            Command::new(&self.archiver).arg("rs").arg(out).args(part).output().is_ok_and(|o| o.status.success())
        })
    }
}

pub fn aws_lc(cargo: &str, manifest_dir: &Path, out: &Path) -> Option<AwsLc> {
    let made = compile(cargo, manifest_dir, out);
    if let Err(why) = &made {
        println!("cargo:warning=no cryptography for programs for WebAssembly: {why}");
    }
    made.ok()
}

fn compile(cargo: &str, manifest_dir: &Path, out: &Path) -> Result<AwsLc, String> {
    let (clang, archiver) = tools()?;
    let source = source(cargo, manifest_dir)?;
    let own = manifest_dir.join("../dovy_runtime_web/crypto");
    let aws = source.join("aws-lc");
    let list = std::fs::read_to_string(source.join("builder/cc_builder/universal.rs")).map_err(|e| e.to_string())?;
    let mut files: Vec<PathBuf> =
        list.split('"').filter(|f| f.ends_with(".c") && !f.contains("jitterentropy")).map(|f| aws.join(f)).collect();
    if files.len() < 200 {
        return Err(format!("AWS-LC's list of files has only {}", files.len()));
    }
    files.push(own.join("shim.c"));
    files.push(own.join("stack.S"));
    let to = out.join("aws-lc-wasm");
    let object = |i: usize| to.join(format!("aws{i}.o"));
    let objects: Vec<PathBuf> = (0..files.len()).map(object).collect();
    // Half a minute of work, kept while nothing it reads changed.
    let mut read = format!("{}\n{list}{}", clang.display(), include_str!("wasm.rs"));
    let mut own_files: Vec<PathBuf> = Vec::new();
    for dir in [own.clone(), own.join("include"), own.join("include/sys")] {
        own_files
            .extend(std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()));
    }
    own_files.sort();
    for f in &own_files {
        read.push_str(&std::fs::read_to_string(f).map_err(|e| e.to_string())?);
    }
    let kept = to.join("made-from");
    if std::fs::read_to_string(&kept).is_ok_and(|k| k == read) && objects.iter().all(|o| o.is_file()) {
        return Ok(AwsLc { archiver, objects });
    }
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    let bignum = aws.join("third_party/s2n-bignum");
    let includes = [
        source.join("generated-include"),
        source.join("include"),
        aws.join("include"),
        bignum.join("include"),
        bignum.join("s2n-bignum-imported/include"),
    ];
    let one = |i: usize| -> Result<(), String> {
        let mut c = Command::new(&clang);
        c.args(["--target=wasm32-wasi", "-nostdlibinc", "-Os", "-w", "-ffunction-sections", "-fdata-sections"]);
        // Output to a file that is not there is not turned into other calls.
        c.args(["-fno-builtin-printf", "-fno-builtin-fprintf", "-fno-builtin-fputs"]);
        c.args(["-DNDEBUG", "-DOPENSSL_NO_ASM", "-DDISABLE_CPU_JITTER_ENTROPY=1", "-DBORINGSSL_IMPLEMENTATION=1"]);
        c.arg(format!("-DBORINGSSL_PREFIX={PREFIX}"));
        for dir in &includes {
            c.arg("-I").arg(dir);
        }
        c.arg("-isystem").arg(own.join("include")).arg("-c").arg(&files[i]).arg("-o").arg(&objects[i]);
        let done = c.output().map_err(|e| e.to_string())?;
        if done.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&done.stderr);
        let first = said.lines().find(|l| l.contains("error")).unwrap_or("clang failed");
        Err(format!("{}: {first}", files[i].display()))
    };
    let next = AtomicUsize::new(0);
    let threads = std::env::var("NUM_JOBS").ok().and_then(|n| n.parse().ok()).unwrap_or(1).max(1);
    let work = || -> Result<(), String> {
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= files.len() {
                return Ok(());
            }
            one(i)?;
        }
    };
    std::thread::scope(|s| {
        let all: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        all.into_iter().try_for_each(|t| t.join().unwrap())
    })?;
    std::fs::write(&kept, read).map_err(|e| e.to_string())?;
    Ok(AwsLc { archiver, objects })
}

/// A clang that writes WebAssembly, and the `llvm-ar` that comes with it.
fn tools() -> Result<(PathBuf, PathBuf), String> {
    let mut found: Vec<PathBuf> = std::env::var_os("DOVY_CLANG").map(PathBuf::from).into_iter().collect();
    found.push("clang".into());
    for dir in ["/opt/homebrew/opt", "/usr/local/opt", "/usr/lib"] {
        let mut inside: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("llvm"))
            .map(|e| e.path().join("bin/clang"))
            .filter(|p| p.is_file())
            .collect();
        inside.sort();
        found.extend(inside.into_iter().rev());
    }
    found.push("C:/Program Files/LLVM/bin/clang.exe".into());
    let said = |c: &mut Command| {
        c.output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    for clang in found {
        if !said(Command::new(&clang).arg("--print-targets")).is_some_and(|t| t.contains("wasm32")) {
            continue;
        }
        let archiver = said(Command::new(&clang).arg("-print-prog-name=llvm-ar")).unwrap_or_else(|| "llvm-ar".into());
        if said(Command::new(&archiver).arg("--version")).is_some() {
            return Ok((clang, archiver.into()));
        }
    }
    Err("no clang that writes WebAssembly, with its llvm-ar (DOVY_CLANG names one)".into())
}

/// Where Cargo keeps the source of the AWS-LC that the host's runtime links.
fn source(cargo: &str, manifest_dir: &Path) -> Result<PathBuf, String> {
    let out = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--offline", "--locked", "--filter-platform"])
        .arg(std::env::var("TARGET").unwrap())
        .arg("--manifest-path")
        .arg(manifest_dir.join("Cargo.toml"))
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).replace("\\\\", "/");
    let name = format!("aws-lc-sys-{VERSION}/Cargo.toml\"");
    let end = text.find(&name).ok_or("Cargo does not name the source of AWS-LC")?;
    let start = text[..end].rfind('"').ok_or("Cargo names no path")? + 1;
    Ok(PathBuf::from(format!("{}aws-lc-sys-{VERSION}", &text[start..end])))
}

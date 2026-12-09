// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Embedded CPython (chapter 15.3): the `python` package and `import py`
//! link the interpreter's shared library, found with `python3-config`, into
//! the programs that use them and no others.

use crate::project::Unit;

/// Whether the unit holds the `python` package, which every use of Python
/// imports.
pub fn used(unit: &Unit) -> bool {
    unit.files.iter().any(|f| f.package == "std.python" || f.package.ends_with(".std.python"))
}

/// The `python3-config` to ask: `DOVY_PYTHON_CONFIG`, else the one beside
/// `DOVY_PYTHON` (an interpreter's path), else `python3-config` on the PATH.
fn config() -> String {
    if let Ok(c) = std::env::var("DOVY_PYTHON_CONFIG") {
        return c;
    }
    if let Ok(p) = std::env::var("DOVY_PYTHON") {
        return format!("{p}-config");
    }
    "python3-config".to_string()
}

/// The linker flags of the embedding interpreter.
pub fn link_flags() -> Result<Vec<String>, String> {
    let tool = config();
    let out = std::process::Command::new(&tool).args(["--ldflags", "--embed"]).output().map_err(|e| {
        format!(
            "this program uses Python, and `{tool}` could not be run ({e}); install Python 3.12 or newer with its \
             development files (`brew install python` on macOS, `sudo apt install python3-dev` on Debian and Ubuntu), \
             or set DOVY_PYTHON_CONFIG to its `python3-config`"
        )
    })?;
    if !out.status.success() {
        return Err(format!(
            "`{tool} --ldflags --embed` failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut flags = Vec::new();
    let mut words = text.split_whitespace();
    while let Some(w) = words.next() {
        // `-framework CoreFoundation` is two words.
        if w == "-framework" {
            if let Some(name) = words.next() {
                flags.push(w.to_string());
                flags.push(name.to_string());
            }
            continue;
        }
        flags.push(w.to_string());
    }
    // The shared library sits in `<prefix>/lib`; on macOS `--ldflags` names
    // the static `config` directory first, whose library is a link to the
    // same framework binary, so either works.
    if let Some(dir) = flags.iter().find_map(|f| f.strip_prefix("-L")).map(str::to_string)
        && !cfg!(target_os = "macos")
        && !cfg!(windows)
    {
        flags.push(format!("-Wl,-rpath,{dir}"));
    }
    Ok(flags)
}

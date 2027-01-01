// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A file with a `#!` line runs as a script (18.1): `#!/usr/bin/env dovy`
//! and `#!/usr/bin/env -S dovy run` both pass the words after the file to
//! the program, without `--`.

#[cfg(unix)]
#[test]
fn a_script_takes_the_words_after_it() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;
    let dovy = std::path::Path::new(env!("CARGO_BIN_EXE_dovy"));
    let path = format!("{}:{}", dovy.parent().unwrap().display(), std::env::var("PATH").unwrap_or_default());
    let dir = std::env::temp_dir().join(format!("dovy-shebang-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (i, line) in ["#!/usr/bin/env dovy", "#!/usr/bin/env -S dovy run"].iter().enumerate() {
        let file = dir.join(format!("hi{i}.dovy"));
        std::fs::write(
            &file,
            format!("{line}\nfun main(args: List<String>) {{\n    print(\"hello ${{args.join(\", \")}}\")\n}}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        for (words, want) in [(vec!["Dana"], "hello Dana\n"), (vec!["--", "Dana", "--x"], "hello Dana, --x\n")] {
            let out = Command::new(&file)
                .args(&words)
                .current_dir(&dir)
                .env("PATH", &path)
                .env("NO_COLOR", "1")
                .output()
                .unwrap();
            assert!(out.status.success(), "{line} {words:?}: {}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{line} {words:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

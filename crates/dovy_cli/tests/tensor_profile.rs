// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `DOVY_TENSOR_PROFILE`: what each tensor operation took, written at the
//! end of the program; nothing without it, and the same output either way.

use std::process::{Command, Output};

const PROGRAM: &str = "import tensor.{Tensor, randn}

fun main() {
    let a: Tensor<f32> = randn([64, 48], seed = 1)
    let b: Tensor<f32> = randn([32, 48], seed = 2)
    var last = a @ b.t
    for _ in 0..<4 {
        last = a @ b.t
    }
    let s = (last + last).softmax(-1)
    print(\"${s.shape} ${s.sum().item() > f32(63.99)}\")
}
";

#[test]
fn tensor_operations_are_timed_when_asked() {
    let dir = std::env::temp_dir().join(format!("dovy-tensor-profile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, exe) = (dir.join("p.dovy"), dir.join(format!("p{}", std::env::consts::EXE_SUFFIX)));
    std::fs::write(&file, PROGRAM).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").arg(&file).arg("-o").arg(&exe).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let run = |value: Option<&str>| -> Output {
        let mut c = Command::new(&exe);
        c.env_remove("DOVY_TENSOR_PROFILE");
        if let Some(v) = value {
            c.env("DOVY_TENSOR_PROFILE", v);
        }
        let out = c.output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"), "[64, 32] true\n");
        out
    };
    // Five products of one shape are one row, its calls and rate in it.
    let check = |report: &str| {
        assert!(report.starts_with("tensor profile: "), "{report}");
        let row = report.lines().find(|l| l.starts_with("a @ b.t ")).unwrap_or_else(|| panic!("no product: {report}"));
        let cells: Vec<&str> = row["a @ b.t".len()..].split_whitespace().collect();
        assert_eq!(cells[..4], ["64x48", "by", "32", "5"], "{row}");
        assert_eq!(cells.len(), 9, "{row}");
        for name in ["a + b ", "softmax "] {
            assert!(
                report.lines().any(|l| l.starts_with(name) && l.contains("2048 in rows of 32, rank 2")),
                "{report}"
            );
        }
    };
    check(&String::from_utf8_lossy(&run(Some("1")).stderr));
    let to = dir.join("profile.txt");
    let out = run(Some(to.to_str().unwrap()));
    assert!(out.stderr.is_empty());
    check(&std::fs::read_to_string(&to).unwrap());
    for off in [None, Some(""), Some("0")] {
        assert!(run(off).stderr.is_empty());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

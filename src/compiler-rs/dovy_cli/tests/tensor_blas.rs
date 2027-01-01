// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `DOVY_BLAS`: large products through a CBLAS library of the system's,
//! here one written for the test; a library that is missing, lacks the
//! function or gives a wrong product is refused, and the program runs its
//! own kernels.
#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROGRAM: &str = "import tensor.{Tensor, randn, __blasInUse}

fun near(x: Tensor<f32>, y: Tensor<f64>): Bool = x.shape == y.shape and (x.toF64() - y).abs().max().item() < 1e-3

fun main() {
    print(\"library ${__blasInUse()}\")
    // Past the smallest product that goes to it, each way the operands
    // may lie; views of larger ones; a long `k`, which the kernels split.
    let shapes: List<List<Int>> = [[130, 70, 160], [97, 111, 101], [40, 1100, 60]]
    for s in shapes {
        let (m, k, n) = (s[0], s[1], s[2])
        let a = randn<f32>([m + 3, k + 5], seed = 1).slice(0, 2, m + 2).slice(1, 4, k + 4)
        let b = randn<f32>([k + 1, n + 2], seed = 2).slice(0, 1, k + 1).slice(1, 1, n + 1)
        let (at, bt) = (a.t.contiguous().t, b.t.contiguous().t)
        let exact = a.toF64().contiguous() @ b.toF64().contiguous()
        let bias = randn<f32>([n], seed = 3)
        print(\"${m}x${k}x${n}: ${near(a @ b, exact)} ${near(at @ b, exact)} ${near(a @ bt, exact)} ${near(at @ bt, exact)}\")
        print(\"bias: ${near(a.matmulAdd(b, bias), exact + bias.toF64())}\")
        var held = randn<f32>([m, n], seed = 4)
        let before = held.toF64()
        held.accumulateProduct(a, b)
        print(\"added: ${near(held, before + exact)}\")
    }
    // Not for it: small products, other numbers.
    let c = randn<f32>([20, 30], seed = 5)
    print(\"small: ${near(c @ c.t, c.toF64() @ c.toF64().t.contiguous())}\")
    let d = randn<f64>([150, 150], seed = 6)
    print(\"f64: ${((d @ d) - (d.t.contiguous() @ d.t.contiguous()).t).abs().max().item() < 1e-9}\")
}
";

const LIBRARY: &str = "
#include <stdio.h>
#include <stdlib.h>
static long calls;
static void done(void) { fprintf(stderr, \"calls %ld\\n\", calls); }
void NAME(int order, int ta, int tb, int m, int n, int k, float alpha, const float *a, int lda, const float *b, int ldb, float beta, float *c, int ldc) {
    if (!calls++) atexit(done);
    if (order != 101 || lda < (ta == 111 ? k : m) || ldb < (tb == 111 ? n : k) || ldc < n) abort();
    for (int i = 0; i < m; i++)
        for (int j = 0; j < n; j++) {
            double s = 0;
            for (int p = 0; p < k; p++)
                s += (double)(ta == 111 ? a[i * lda + p] : a[p * lda + i]) * (tb == 111 ? b[p * ldb + j] : b[j * ldb + p]);
            c[i * ldc + j] = (float)(alpha * s + (beta == 0 ? 0 : (double)beta * c[i * ldc + j]) + WRONG);
        }
}
";

fn library(dir: &Path, name: &str, function: &str, wrong: &str) -> PathBuf {
    let (source, out) = (dir.join(format!("{name}.c")), dir.join(format!("lib{name}.so")));
    std::fs::write(&source, LIBRARY.replace("NAME", function).replace("WRONG", wrong)).unwrap();
    let built = Command::new("clang").args(["-O1", "-shared", "-fPIC"]).arg(&source).arg("-o").arg(&out).status();
    assert!(built.unwrap().success());
    out
}

#[test]
fn large_products_go_to_the_library_asked_for() {
    let dir = std::env::temp_dir().join(format!("dovy-tensor-blas-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, exe) = (dir.join("p.dovy"), dir.join("p"));
    std::fs::write(&file, PROGRAM).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release"])
        .arg(&file)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let run = |value: Option<&Path>| -> Output {
        let mut c = Command::new(&exe);
        c.env_remove("DOVY_BLAS");
        if let Some(v) = value {
            c.env("DOVY_BLAS", v);
        }
        let out = c.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        out
    };
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let own = run(None);
    assert!(own.stderr.is_empty());
    let own = text(&own.stdout);
    assert!(own.starts_with("library false\n") && own.lines().count() == 12 && !own[14..].contains("false"), "{own}");
    assert_eq!(text(&run(Some(Path::new("off"))).stdout), own);

    // The first call is the product it is tried on, then six for each of
    // the three shapes.
    let good = run(Some(&library(&dir, "good", "cblas_sgemm", "0")));
    assert_eq!(text(&good.stdout), own.replacen("library false", "library true", 1));
    assert_eq!(text(&good.stderr), "calls 19\n");

    for (library, why) in [
        (dir.join("none.so"), "it cannot be loaded"),
        (library(&dir, "other", "cblas_other", "0"), "it has no cblas_sgemm"),
        (library(&dir, "wrong", "cblas_sgemm", "1"), "its cblas_sgemm gives a wrong product"),
    ] {
        let out = run(Some(&library));
        assert_eq!(text(&out.stdout), own);
        let said = format!("DOVY_BLAS={} is not used: {why}\n", library.display());
        assert!(text(&out.stderr).starts_with(&said), "{}", text(&out.stderr));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

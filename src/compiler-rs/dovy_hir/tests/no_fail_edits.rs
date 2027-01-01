// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A session that only checks leaves out the proofs that an operation
//! cannot fail, until an edit writes `@NoFail` (chapter 32.10). Alone in its
//! file: what is left out is said for the whole process.

use dovy_hir::incremental::Session;

// A body with a test, and one of a private function, are followed for what
// they say; this one is neither.
const BODY: &str = "internal fun first(n: Int): Int {
    let by = 7
    return n / by
}

fun main() {
    print(first(4))
}
";

#[test]
fn a_mark_written_later_is_proved_with_bodies_checked_again() {
    let session = || {
        let mut s = Session::new();
        s.only_checks = true;
        s
    };
    let mut s = session();
    let proofs = |s: &mut Session, text: &str| {
        let (hir, diags) = s.check(&[text]);
        assert!(diags.is_empty(), "{diags:?}");
        let f = hir.funcs.iter().find(|f| f.name == "first").unwrap();
        f.body.as_ref().unwrap().proved.len()
    };
    assert_eq!(proofs(&mut s, BODY), 0);
    // Its name in a comment asks for nothing.
    assert_eq!(proofs(&mut s, &format!("// @NoFail\n{BODY}")), 0);
    assert!(proofs(&mut s, &format!("@NoFail\n{BODY}")) > 0);
    // Written inside another body, it needs the proofs of this one too.
    let mut s = session();
    assert_eq!(proofs(&mut s, BODY), 0);
    let inside = BODY.replace("fun main() {\n", "fun main() {\n    let f: @NoFail (Int) -> Int = first\n");
    assert!(proofs(&mut s, &inside) > 0);
}

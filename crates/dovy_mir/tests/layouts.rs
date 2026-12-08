// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Layout` and `@Align` (chapter 10.5): the sizes and alignments that
//! lowering gives value types.

fn layout_of(text: &str, name: &str) -> (u32, u32) {
    let parse = dovy_syntax::parse(text);
    let (hir, diags) = dovy_hir::check_package(std::slice::from_ref(&parse));
    assert!(diags.is_empty(), "{:?}", diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let files = vec![dovy_mir::SourceFile { display: "t.dovy".into(), path: "t.dovy".into() }];
    let locate = |_: dovy_hir::Span| dovy_mir::Loc { file: 0, line: 1, col: 1 };
    let program = dovy_mir::lower::lower(&hir, &["t"], 8, files, &locate);
    let l = program.layouts.iter().find(|l| l.name == name).unwrap_or_else(|| panic!("no layout {name}"));
    (l.size, l.align)
}

#[test]
fn packed_and_aligned_values() {
    let text = "@Layout(Packed)\nvalue Header(tag: u8, length: u32)\n\n@Align(16)\nvalue Lane(v: i32)\n\n@Layout(C)\nvalue Plain(tag: u8, length: u32)\n\nfun main() {\n    let h = Header(1, 2)\n    let l = Lane(3)\n    let p = Plain(4, 5)\n    print(\"${h.length} ${l.v} ${p.length}\")\n}\n";
    assert_eq!(layout_of(text, "Header"), (5, 1));
    assert_eq!(layout_of(text, "Lane"), (16, 16));
    assert_eq!(layout_of(text, "Plain"), (8, 4));
}

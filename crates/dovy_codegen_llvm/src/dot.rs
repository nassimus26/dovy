// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dotAccumulate` (27.5) with the target's own instructions: the function
//! written here stands under the method's name, and calls the method's
//! body, its lanes one by one, only when a sum could leave `i32`.

use std::fmt::Write as _;

/// The instructions the products are computed with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Way {
    /// x86 `vpdpbusd`, 128, 256 or 512 bits.
    Vnni,
    /// Arm `sdot`, on each 128 bits.
    Sdot,
    /// x86 `pmaddwd` on vectors of so many bytes, 16 or 32.
    Pairs(u32),
    /// Plain vector arithmetic, for any target.
    Any,
}

/// The function `symbol` for `n` lanes of `i32`, which calls `body` when a
/// lane of the accumulator is within 65536 of an end of `i32`, and the
/// declarations it needs, by name. `likely` is the module's branch weight
/// for a branch nearly always taken, `attrs` its attribute group and
/// subprogram. With the name of `body` comes the place of that call, so
/// that a failure's trace, which finds each frame by its lines, goes on to
/// the callers.
pub(crate) fn wrapper(
    symbol: &str,
    attrs: &str,
    (body, at): (&str, &str),
    linkage: &str,
    n: u32,
    way: Way,
    likely: usize,
) -> (String, Vec<(String, String)>) {
    let bytes = 4 * n;
    let mut declares: Vec<(String, String)> = Vec::new();
    let (wide, narrow) = (format!("<{n} x i32>"), format!("<{bytes} x i8>"));
    let all = |t: &str, v: i64, count: u32| {
        format!("<{}>", (0..count).map(|_| format!("{t} {v}")).collect::<Vec<_>>().join(", "))
    };
    let pick = |start: u32, step: u32, count: u32| {
        format!("<{}>", (0..count).map(|i| format!("i32 {}", start + step * i)).collect::<Vec<_>>().join(", "))
    };
    let mut o = String::new();
    let _ = writeln!(o, "define {linkage}ptr {}(ptr %out, ptr %accp, ptr %ap, ptr %bp) {attrs} {{", symbol);
    let _ = writeln!(o, "entry:");
    for name in ["out", "acc", "a", "b"] {
        let _ = writeln!(o, "  %{name}.m = alloca {narrow}, align 8");
    }
    let _ = writeln!(o, "  %acc = load {wide}, ptr %accp, align 4");
    let _ = writeln!(o, "  %a = load {narrow}, ptr %ap, align 1");
    let _ = writeln!(o, "  %b = load {narrow}, ptr %bp, align 1");
    // Every lane at least 65536 from both ends of `i32`: four products
    // of bytes add at most that.
    let _ = writeln!(o, "  %moved = add {wide} %acc, {}", all("i32", 2147418112, n));
    let _ = writeln!(o, "  %inside = icmp ult {wide} %moved, {}", all("i32", 4294836224, n));
    let reduce = format!("@llvm.vector.reduce.and.v{n}i1");
    declares.push((reduce.clone(), format!("declare i1 {reduce}(<{n} x i1>)")));
    let _ = writeln!(o, "  %safe = call i1 {reduce}(<{n} x i1> %inside)");
    let _ = writeln!(o, "  br i1 %safe, label %fast, label %slow, !prof !{}", likely);
    let _ = writeln!(o, "slow:");
    // The body gets copies, so that the caller's own vectors are
    // handed to nothing and can live in registers once this is inlined.
    let _ = writeln!(o, "  store {wide} %acc, ptr %acc.m, align 4");
    let _ = writeln!(o, "  store {narrow} %a, ptr %a.m, align 1");
    let _ = writeln!(o, "  store {narrow} %b, ptr %b.m, align 1");
    let _ = writeln!(o, "  %f = call ptr {}(ptr %out.m, ptr %acc.m, ptr %a.m, ptr %b.m){at}", body);
    let _ = writeln!(o, "  %slowly = load {wide}, ptr %out.m, align 4");
    let _ = writeln!(o, "  store {wide} %slowly, ptr %out, align 4");
    let _ = writeln!(o, "  ret ptr %f");
    let _ = writeln!(o, "fast:");
    if way == Way::Vnni {
        // `vpdpbusd` multiplies unsigned bytes by signed ones. With 128
        // added to each byte of `a` it is unsigned, and what that adds
        // to each lane, 128 times the sum of its bytes of `b`, is
        // taken off again.
        let dp = format!("@llvm.x86.avx512.vpdpbusd.{}", bytes * 8);
        declares.push((dp.clone(), format!("declare {wide} {dp}({wide}, {wide}, {wide})")));
        let _ = writeln!(o, "  %au = xor {narrow} %a, {}", all("i8", -128, bytes));
        let _ = writeln!(o, "  %au32 = bitcast {narrow} %au to {wide}");
        let _ = writeln!(o, "  %b32 = bitcast {narrow} %b to {wide}");
        let _ = writeln!(o, "  %d1 = call {wide} {dp}({wide} %acc, {wide} %au32, {wide} %b32)");
        let _ = writeln!(o, "  %ones = bitcast {narrow} {} to {wide}", all("i8", 1, bytes));
        let _ = writeln!(o, "  %d2 = call {wide} {dp}({wide} zeroinitializer, {wide} %ones, {wide} %b32)");
        let _ = writeln!(o, "  %over = shl {wide} %d2, {}", all("i32", 7, n));
        let _ = writeln!(o, "  %r = sub {wide} %d1, %over");
    } else if way != Way::Any {
        // On parts of one vector each: `sdot`, or `pmaddwd`, which
        // multiplies 16-bit numbers and adds the products two by two.
        let size = if let Way::Pairs(size) = way { size } else { 16 };
        let (each, words) = (size / 4, size / 2);
        let dp = match way {
            Way::Pairs(16) => "@llvm.x86.sse2.pmadd.wd",
            Way::Pairs(_) => "@llvm.x86.avx2.pmadd.wd",
            _ => "@llvm.aarch64.neon.sdot.v4i32.v16i8",
        };
        let takes = match way {
            Way::Pairs(_) => format!("<{words} x i16>, <{words} x i16>"),
            _ => "<4 x i32>, <16 x i8>, <16 x i8>".to_string(),
        };
        declares.push((dp.to_string(), format!("declare <{each} x i32> {dp}({takes})")));
        let parts = bytes / size;
        for i in 0..parts {
            for (name, from, count) in [("acc", &wide, each), ("a", &narrow, size), ("b", &narrow, size)] {
                let _ = writeln!(
                    o,
                    "  %{name}{i} = shufflevector {from} %{name}, {from} poison, <{count} x i32> {}",
                    pick(count * i, 1, count)
                );
            }
            if way == Way::Sdot {
                let _ =
                    writeln!(o, "  %r{i}w1 = call <4 x i32> {dp}(<4 x i32> %acc{i}, <16 x i8> %a{i}, <16 x i8> %b{i})");
                continue;
            }
            // Each 16 bits hold two bytes: the even one moved up and down
            // again, and the odd one moved down, are both with their sign.
            let (eight, h) = (all("i16", 8, words), format!("<{words} x i16>"));
            for name in ["a", "b"] {
                let _ = writeln!(o, "  %{name}h{i} = bitcast <{size} x i8> %{name}{i} to {h}");
                let _ = writeln!(o, "  %{name}l{i} = shl {h} %{name}h{i}, {eight}");
                let _ = writeln!(o, "  %{name}e{i} = ashr {h} %{name}l{i}, {eight}");
                let _ = writeln!(o, "  %{name}o{i} = ashr {h} %{name}h{i}, {eight}");
            }
            let _ = writeln!(o, "  %pe{i} = call <{each} x i32> {dp}({h} %ae{i}, {h} %be{i})");
            let _ = writeln!(o, "  %po{i} = call <{each} x i32> {dp}({h} %ao{i}, {h} %bo{i})");
            let _ = writeln!(o, "  %s{i} = add <{each} x i32> %pe{i}, %po{i}");
            let _ = writeln!(o, "  %r{i}w1 = add <{each} x i32> %acc{i}, %s{i}");
        }
        // Joined two by two, back to one vector.
        let (mut width, mut count) = (1u32, parts);
        while count > 1 {
            let lanes = each * width;
            for i in 0..count / 2 {
                let _ = writeln!(
                    o,
                    "  %r{i}w{} = shufflevector <{lanes} x i32> %r{}w{width}, <{lanes} x i32> %r{}w{width}, <{} x i32> {}",
                    2 * width,
                    2 * i,
                    2 * i + 1,
                    2 * lanes,
                    pick(0, 1, 2 * lanes)
                );
            }
            width *= 2;
            count /= 2;
        }
        let _ = writeln!(o, "  %r = add {wide} %r0w{width}, zeroinitializer");
    } else {
        // Any target: the products in 16 bits, which hold them, then
        // the four of each lane added in 32.
        let (half, n2) = (format!("<{} x i32>", 2 * n), 2 * n);
        let h16 = format!("<{n2} x i16>");
        let _ = writeln!(o, "  %a16 = sext {narrow} %a to <{bytes} x i16>");
        let _ = writeln!(o, "  %b16 = sext {narrow} %b to <{bytes} x i16>");
        for (name, from, start) in [("ae", "a16", 0), ("ao", "a16", 1), ("be", "b16", 0), ("bo", "b16", 1)] {
            let _ = writeln!(
                o,
                "  %{name} = shufflevector <{bytes} x i16> %{from}, <{bytes} x i16> poison, <{n2} x i32> {}",
                pick(start, 2, n2)
            );
            let _ = writeln!(o, "  %{name}32 = sext {h16} %{name} to {half}");
        }
        let _ = writeln!(o, "  %pe = mul nsw {half} %ae32, %be32");
        let _ = writeln!(o, "  %po = mul nsw {half} %ao32, %bo32");
        let _ = writeln!(o, "  %pm = add nsw {half} %pe, %po");
        let _ = writeln!(o, "  %se = shufflevector {half} %pm, {half} poison, {wide} {}", pick(0, 2, n));
        let _ = writeln!(o, "  %so = shufflevector {half} %pm, {half} poison, {wide} {}", pick(1, 2, n));
        let _ = writeln!(o, "  %s = add nsw {wide} %se, %so");
        let _ = writeln!(o, "  %r = add {wide} %acc, %s");
    }
    let _ = writeln!(o, "  store {wide} %r, ptr %out, align 4");
    let _ = writeln!(o, "  ret ptr null\n}}\n");
    (o, declares)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every way at every width is IR that clang takes for its target.
    #[test]
    fn every_width_compiles_for_its_target() {
        let Ok(clang) = crate::asm::find_clang() else { return };
        let dir = std::env::temp_dir().join(format!("dovy-dot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cases: [(Way, &str, &[&str], &[u32]); 6] = [
            (Way::Vnni, "x86_64-unknown-linux-gnu", &["-mavx512vnni", "-mavx512vl"], &[4, 8, 16]),
            (Way::Sdot, "aarch64-unknown-linux-gnu", &["-march=armv8.2-a+dotprod"], &[4, 8, 16]),
            (Way::Pairs(16), "x86_64-unknown-linux-gnu", &[], &[4, 8, 16, 32]),
            (Way::Pairs(32), "x86_64-unknown-linux-gnu", &["-mavx2"], &[8, 16, 32]),
            (Way::Any, "x86_64-unknown-linux-gnu", &[], &[1, 2, 4, 8, 16]),
            (Way::Any, "aarch64-unknown-linux-gnu", &[], &[1, 2, 4, 8, 16]),
        ];
        for (way, target, flags, widths) in cases {
            for &n in widths {
                let (text, declares) = wrapper("@dot", "#0", ("@dot.lanes", ""), "", n, way, 0);
                let mut ir = String::from("declare ptr @dot.lanes(ptr, ptr, ptr, ptr)\n");
                for (_, line) in &declares {
                    ir += line;
                    ir.push('\n');
                }
                ir += &text;
                ir += "attributes #0 = { nounwind }\n!0 = !{!\"branch_weights\", i32 2000, i32 1}\n";
                let file = dir.join(format!("{way:?}-{n}.ll"));
                std::fs::write(&file, ir).unwrap();
                let out = std::process::Command::new(&clang)
                    .args(["-target", target, "-O2", "-c", "-o"])
                    .arg(dir.join("out.o"))
                    .args(flags)
                    .arg(&file)
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&out.stderr);
                // A clang built without the other architecture.
                if said.contains("No available targets") || said.contains("unable to create target") {
                    continue;
                }
                assert!(out.status.success(), "{way:?} {n} for {target}: {said}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The C math library's functions the prelude declares (chapter 14.4),
//! computed here where no C call can be made: at compile time and in the
//! reference interpreter. Rust's float methods call the same C library,
//! so the results are those of a compiled program on the same system.

/// The C function `symbol` of the math library on `args`: `exp` and the
/// others on `f64`, `expf` and the others on `f32` (computed in `f32`).
/// `None` for any other function.
pub fn call(symbol: &str, args: &[f64]) -> Option<f64> {
    if let Some(r) = special(symbol, args) {
        return Some(r);
    }
    if let Some(r) = f64_fn(symbol, args) {
        return Some(r);
    }
    let base = symbol.strip_suffix('f')?;
    let args32: Vec<f32> = args.iter().map(|a| *a as f32).collect();
    f32_fn(base, &args32).map(f64::from)
}

macro_rules! math {
    ($name:ident, $t:ty) => {
        fn $name(symbol: &str, args: &[$t]) -> Option<$t> {
            Some(match (symbol, args) {
                ("exp", [x]) => x.exp(),
                ("exp2", [x]) => x.exp2(),
                ("expm1", [x]) => x.exp_m1(),
                ("log", [x]) => x.ln(),
                ("log2", [x]) => x.log2(),
                ("log10", [x]) => x.log10(),
                ("log1p", [x]) => x.ln_1p(),
                ("sin", [x]) => x.sin(),
                ("cos", [x]) => x.cos(),
                ("tan", [x]) => x.tan(),
                ("asin", [x]) => x.asin(),
                ("acos", [x]) => x.acos(),
                ("atan", [x]) => x.atan(),
                ("sinh", [x]) => x.sinh(),
                ("cosh", [x]) => x.cosh(),
                ("tanh", [x]) => x.tanh(),
                ("asinh", [x]) => x.asinh(),
                ("acosh", [x]) => x.acosh(),
                ("atanh", [x]) => x.atanh(),
                ("cbrt", [x]) => x.cbrt(),
                ("floor", [x]) => x.floor(),
                ("ceil", [x]) => x.ceil(),
                ("round", [x]) => x.round(),
                ("trunc", [x]) => x.trunc(),
                ("fabs", [x]) => x.abs(),
                ("pow", [x, y]) => x.powf(*y),
                ("atan2", [y, x]) => y.atan2(*x),
                ("hypot", [x, y]) => x.hypot(*y),
                _ => return None,
            })
        }
    };
}

math!(f64_fn, f64);
math!(f32_fn, f32);

unsafe extern "C" {
    fn tgamma(x: f64) -> f64;
    fn lgamma(x: f64) -> f64;
    fn erf(x: f64) -> f64;
    fn erfc(x: f64) -> f64;
    fn tgammaf(x: f32) -> f32;
    fn lgammaf(x: f32) -> f32;
    fn erff(x: f32) -> f32;
    fn erfcf(x: f32) -> f32;
}

/// The functions Rust's floats do not have, from the C library itself.
fn special(symbol: &str, args: &[f64]) -> Option<f64> {
    let &[x] = args else { return None };
    let y = x as f32;
    // SAFETY: the C math library's functions of one number, which read
    // nothing but their argument (`lgamma` also sets `signgam`, which
    // nothing here reads).
    unsafe {
        Some(match symbol {
            "tgamma" => tgamma(x),
            "lgamma" => lgamma(x),
            "erf" => erf(x),
            "erfc" => erfc(x),
            "tgammaf" => f64::from(tgammaf(y)),
            "lgammaf" => f64::from(lgammaf(y)),
            "erff" => f64::from(erff(y)),
            "erfcf" => f64::from(erfcf(y)),
            _ => return None,
        })
    }
}

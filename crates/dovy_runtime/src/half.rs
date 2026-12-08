// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `f16` and `bf16` at run time (25.9): compiled code holds them as 16
//! bits and computes in `f32`, calling these to widen and to round back.
//! The same functions as the compiler's `dovy_hir::half`, which folds
//! constants with them.

use crate::Str;

/// The bits of the half-precision value nearest to `x`, ties to even:
/// `f16` when `brain` is false, `bf16` when it is true.
pub fn round(x: f64, brain: bool) -> u16 {
    // Exponent and fraction widths.
    let (ebits, fbits): (i32, i32) = if brain { (8, 7) } else { (5, 10) };
    let bias = (1 << (ebits - 1)) - 1;
    let sign: u16 = if x.is_sign_negative() { 1 << 15 } else { 0 };
    let emax: u16 = ((1u16 << ebits) - 1) << fbits;
    if x.is_nan() {
        return sign | emax | (1 << (fbits - 1));
    }
    let a = x.abs();
    if a.is_infinite() {
        return sign | emax;
    }
    if a == 0.0 {
        return sign;
    }
    // a = m * 2^e with m in [1, 2).
    let bits = a.to_bits();
    let raw_e = ((bits >> 52) & 0x7FF) as i32;
    let (mut e, m) = if raw_e == 0 {
        // A subnormal double: far below every half's range.
        return sign;
    } else {
        (raw_e - 1023, (bits & ((1u64 << 52) - 1)) | (1u64 << 52))
    };
    // The number of fraction bits kept: fewer below the normal range.
    let min_e = 1 - bias;
    let keep = if e < min_e { fbits - (min_e - e) } else { fbits };
    if keep < -1 {
        return sign;
    }
    // Round m (53 significant bits) to keep + 1 significant bits.
    let drop = (52 - keep) as u32;
    let (mut q, rem) = if drop >= 64 { (0u64, m) } else { (m >> drop, m & ((1u64 << drop) - 1)) };
    let half = 1u64 << (drop - 1);
    if rem > half || (rem == half && q & 1 == 1) {
        q += 1;
    }
    if e < min_e {
        // Subnormal (or rounded up into the smallest normal, which the
        // encoding below gives by carrying into the exponent field).
        return sign | q as u16;
    }
    if q >> (keep + 1) != 0 {
        // Rounding carried into a new power of two.
        q >>= 1;
        e += 1;
    }
    if e > bias {
        return sign | emax;
    }
    let field = (e + bias) as u16;
    sign | (field << fbits) | (q as u16 & ((1u16 << fbits) - 1))
}

/// The value of the half-precision bits `h`, exactly.
pub fn widen(h: u16, brain: bool) -> f32 {
    if brain {
        return f32::from_bits(u32::from(h) << 16);
    }
    let sign = u32::from(h >> 15) << 31;
    let e = u32::from((h >> 10) & 0x1F);
    let f = u32::from(h & 0x3FF);
    let bits = match (e, f) {
        (0, 0) => sign,
        (0, _) => {
            // Subnormal: f * 2^-24, normalized for f32.
            let x = f as f32 * f32::from_bits(0x3380_0000);
            return if h >> 15 == 1 { -x } else { x };
        }
        (0x1F, 0) => sign | 0x7F80_0000,
        (0x1F, _) => sign | 0x7FC0_0000 | (f << 13),
        _ => sign | ((e + 127 - 15) << 23) | (f << 13),
    };
    f32::from_bits(bits)
}

/// The shortest decimal that reads back as the half `h`, as a double.
fn shortest(h: u16, brain: bool) -> f64 {
    let x = f64::from(widen(h, brain));
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    for digits in 1..=9 {
        let mut buf = Buf([0; 40], 0);
        let _ = core::fmt::write(&mut buf, format_args!("{:.*e}", digits - 1, x));
        if let Ok(text) = core::str::from_utf8(&buf.0[..buf.1])
            && let Ok(v) = text.parse::<f64>()
            && round(v, brain) == h
        {
            return v;
        }
    }
    x
}

struct Buf([u8; 40], usize);

impl core::fmt::Write for Buf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let end = self.1 + s.len();
        if end > self.0.len() {
            return Err(core::fmt::Error);
        }
        self.0[self.1..end].copy_from_slice(s.as_bytes());
        self.1 = end;
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_f16_to_f32(h: u16) -> f32 {
    widen(h, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_bf16_to_f32(h: u16) -> f32 {
    widen(h, true)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_f32_to_f16(x: f32) -> u16 {
    round(f64::from(x), false)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_f32_to_bf16(x: f32) -> u16 {
    round(f64::from(x), true)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_f64_to_f16(x: f64) -> u16 {
    round(x, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_f64_to_bf16(x: f64) -> u16 {
    round(x, true)
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_f16(out: *mut Str, h: u16) {
    crate::format(out, &shortest(h, false))
}

#[unsafe(no_mangle)]
pub extern "C" fn dovy_rt_fmt_bf16(out: *mut Str, h: u16) {
    crate::format(out, &shortest(h, true))
}

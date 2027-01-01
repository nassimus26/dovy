// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The half-precision types `f16` (IEEE 754 binary16) and `bf16`
//! (bfloat16): rounding to them and widening from them, for the checker's
//! constants, the compile-time interpreter and lowering. The runtime has
//! the same functions for values computed at run time (25.9).

/// The bits of the half-precision value nearest to `x`, ties to even:
/// `f16` when `brain` is false, `bf16` when it is true. Overflow gives an
/// infinity; NaN stays a quiet NaN with its sign.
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

/// The shortest decimal text that reads back as the same half value, as a
/// double (whose own shortest text is that decimal).
pub fn shortest(h: u16, brain: bool) -> f64 {
    let x = f64::from(widen(h, brain));
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    for digits in 1..=9 {
        let text = format!("{:.*e}", digits - 1, x);
        if let Ok(v) = text.parse::<f64>()
            && round(v, brain) == h
        {
            return v;
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_half_widens_and_rounds_back() {
        for brain in [false, true] {
            for h in 0..=u16::MAX {
                let x = widen(h, brain);
                if x.is_nan() {
                    assert!(f64::from(widen(round(f64::from(x), brain), brain)).is_nan());
                    continue;
                }
                assert_eq!(round(f64::from(x), brain), h, "{h:#06x} brain={brain} x={x}");
                let s = shortest(h, brain);
                assert_eq!(round(s, brain), h, "{h:#06x} brain={brain}");
            }
        }
    }

    #[test]
    fn midpoints_round_to_even_and_others_to_nearest() {
        for brain in [false, true] {
            for h in 0..0x7Bu16 << 8 {
                let (a, b) = (f64::from(widen(h, brain)), f64::from(widen(h + 1, brain)));
                if !b.is_finite() {
                    continue;
                }
                let mid = (a + b) / 2.0;
                let even = if h & 1 == 0 { h } else { h + 1 };
                assert_eq!(round(mid, brain), even, "{h:#06x} brain={brain}");
                assert_eq!(round(a + (b - a) * 0.25, brain), h);
                assert_eq!(round(a + (b - a) * 0.75, brain), h + 1);
            }
        }
    }

    #[test]
    fn rounding_is_to_nearest_even() {
        assert_eq!(round(1.0, false), 0x3C00);
        assert_eq!(round(65504.0, false), 0x7BFF);
        assert_eq!(round(65520.0, false), 0x7C00);
        assert_eq!(round(0.1, false), 0x2E66);
        assert_eq!(shortest(0x2E66, false), 0.1);
        // Halfway between 1 and the next f16: ties to even, down.
        assert_eq!(round(1.0 + 2f64.powi(-11), false), 0x3C00);
        assert_eq!(round(1.0 + 3.0 * 2f64.powi(-11), false), 0x3C02);
        // The smallest subnormal and half of it.
        assert_eq!(round(2f64.powi(-24), false), 1);
        assert_eq!(round(2f64.powi(-25), false), 0);
        assert_eq!(round(1.5 * 2f64.powi(-25), false), 1);
        assert_eq!(round(1.0, true), 0x3F80);
        assert_eq!(round(3.0e38, true), 0x7F62);
        assert_eq!(widen(0x3F80, true), 1.0);
    }
}

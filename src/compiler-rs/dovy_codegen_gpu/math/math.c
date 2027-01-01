// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The mathematical functions a `@Kernel` may call (chapter 27.7), for
// GPUs, which have no C library: plain arithmetic on doubles, compiled
// once to LLVM IR (`math.ll`, written by `generate.py`) that the PTX
// writer puts in every kernel that calls one. Of the `float` functions
// of Dovy's `f32`, those a training step is made of (`exp`, `log`, `tanh`,
// `erf` and the roundings) compute in `float`, which a GPU does 2 to 64
// times faster than `double`; the others call the `double` ones and round.
// Both types stay within an ulp or two of the C library the CPU calls
// (the tolerances are in
// spec/27-performance.md and checked by src/compiler-rs/dovy_cli/tests/gpu.rs).
//
// The algorithms and their coefficients are those of FreeBSD's msun and
// musl, which come from Sun's fdlibm:
//
//   Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//   Developed at SunPro, a Sun Microsystems, Inc. business.
//   Permission to use, copy, modify, and distribute this software is
//   freely granted, provided that this notice is preserved.
//
// Nothing here may call the C library or a builtin that becomes a call:
// only `+ - * /`, comparisons, conversions, bit casts, `sqrt` and `fma`.

typedef unsigned long long u64;
typedef long long i64;
typedef unsigned int u32;

static double from_bits(u64 b) {
    double d;
    __builtin_memcpy(&d, &b, 8);
    return d;
}

static u64 to_bits(double d) {
    u64 b;
    __builtin_memcpy(&b, &d, 8);
    return b;
}

static u32 high(double d) { return (u32)(to_bits(d) >> 32); }

static double with_high(double d, u32 h) { return from_bits(((u64)h << 32) | (to_bits(d) & 0xffffffffULL)); }

static double nan_of(void) { return from_bits(0x7ff8000000000000ULL); }

static double inf_of(void) { return from_bits(0x7ff0000000000000ULL); }

static int is_nan(double x) { return x != x; }

double dovy_gpu_fabs(double x) { return from_bits(to_bits(x) & 0x7fffffffffffffffULL); }

static double copy_sign(double x, double s) {
    return from_bits((to_bits(x) & 0x7fffffffffffffffULL) | (to_bits(s) & 0x8000000000000000ULL));
}

static int sign_bit(double x) { return (int)(to_bits(x) >> 63); }

// The nearest integer, ties to even, for |x| < 2^51.
static double nearest(double x) {
    double big = 0x1.8p52;
    return (x + big) - big;
}

double dovy_gpu_trunc(double x) {
    if (!(dovy_gpu_fabs(x) < 0x1p52)) {
        return x;
    }
    return copy_sign((double)(i64)x, x);
}

double dovy_gpu_floor(double x) {
    double t = dovy_gpu_trunc(x);
    if (t > x) {
        t = t - 1.0;
    }
    return t;
}

double dovy_gpu_ceil(double x) {
    double t = dovy_gpu_trunc(x);
    if (t < x) {
        t = t + 1.0;
    }
    return t;
}

// Halfway cases away from zero, as C's `round`.
double dovy_gpu_round(double x) {
    if (!(dovy_gpu_fabs(x) < 0x1p52)) {
        return x;
    }
    double t = dovy_gpu_trunc(x);
    if (dovy_gpu_fabs(x - t) >= 0.5) {
        t = t + copy_sign(1.0, x);
    }
    return copy_sign(t, x);
}

static double scale2(double y, int k) {
    if (k > 1023) {
        y = y * 0x1p1023;
        k = k - 1023;
        if (k > 1023) {
            y = y * 0x1p1023;
            k = k - 1023;
            if (k > 1023) {
                k = 1023;
            }
        }
    } else if (k < -1022) {
        y = y * (0x1p-1022 * 0x1p53);
        k = k + 1022 - 53;
        if (k < -1022) {
            y = y * (0x1p-1022 * 0x1p53);
            k = k + 1022 - 53;
            if (k < -1022) {
                k = -1022;
            }
        }
    }
    return y * from_bits((u64)(0x3ff + k) << 52);
}

static const double ln2_hi = 6.93147180369123816490e-01;
static const double ln2_lo = 1.90821492927058770002e-10;

double dovy_gpu_exp(double x) {
    if (is_nan(x)) {
        return x;
    }
    if (x > 709.782712893383973096) {
        return inf_of();
    }
    if (x < -745.13321910194110842) {
        return 0.0;
    }
    if (dovy_gpu_fabs(x) < 0x1p-54) {
        return 1.0 + x;
    }
    double kd = nearest(x * 1.44269504088896338700e+00);
    int k = (int)kd;
    double hi = x - kd * ln2_hi;
    double lo = kd * ln2_lo;
    double r = hi - lo;
    double t = r * r;
    double c = r - t * (1.66666666666666019037e-01 +
                        t * (-2.77777777770155933842e-03 +
                             t * (6.61375632143793436117e-05 +
                                  t * (-1.65339022054652515390e-06 + t * 4.13813679705723846039e-08))));
    double y = 1.0 - ((lo - (r * c) / (2.0 - c)) - hi);
    return scale2(y, k);
}

double dovy_gpu_exp2(double x) {
    if (is_nan(x)) {
        return x;
    }
    if (x >= 1024.0) {
        return inf_of();
    }
    if (x < -1080.0) {
        return 0.0;
    }
    double kd = nearest(x);
    double f = x - kd;
    return scale2(dovy_gpu_exp(f * 6.93147180559945286227e-01), (int)kd);
}

double dovy_gpu_log(double x) {
    static const double Lg1 = 6.666666666666735130e-01, Lg2 = 3.999999999940941908e-01,
                        Lg3 = 2.857142874366239149e-01, Lg4 = 2.222219843214978396e-01,
                        Lg5 = 1.818357216161805012e-01, Lg6 = 1.531383769920937332e-01,
                        Lg7 = 1.479819860511658591e-01;
    u64 bits = to_bits(x);
    u32 hx = (u32)(bits >> 32);
    int k = 0;
    if (is_nan(x)) {
        return x;
    }
    if (x == 0.0) {
        return -inf_of();
    }
    if (bits >> 63) {
        return nan_of();
    }
    if (x == inf_of()) {
        return x;
    }
    if (hx < 0x00100000) {
        k = k - 54;
        x = x * 0x1p54;
        hx = high(x);
    }
    k = k + (int)(hx >> 20) - 1023;
    hx = hx & 0x000fffff;
    u32 i = (hx + 0x95f64) & 0x100000;
    x = with_high(x, hx | (i ^ 0x3ff00000));
    k = k + (int)(i >> 20);
    double f = x - 1.0;
    double dk = (double)k;
    if ((0x000fffff & (2 + hx)) < 3) {
        if (f == 0.0) {
            return k == 0 ? 0.0 : dk * ln2_hi + dk * ln2_lo;
        }
        double R = f * f * (0.5 - 0.33333333333333333 * f);
        return k == 0 ? f - R : dk * ln2_hi - ((R - dk * ln2_lo) - f);
    }
    double s = f / (2.0 + f);
    double z = s * s;
    int ii = (int)hx - 0x6147a;
    double w = z * z;
    int j = 0x6b851 - (int)hx;
    double t1 = w * (Lg2 + w * (Lg4 + w * Lg6));
    double t2 = z * (Lg1 + w * (Lg3 + w * (Lg5 + w * Lg7)));
    ii = ii | j;
    double R = t2 + t1;
    if (ii > 0) {
        double hfsq = 0.5 * f * f;
        return k == 0 ? f - (hfsq - s * (hfsq + R)) : dk * ln2_hi - ((hfsq - (s * (hfsq + R) + dk * ln2_lo)) - f);
    }
    return k == 0 ? f - s * (f - R) : dk * ln2_hi - ((s * (f - R) - dk * ln2_lo) - f);
}

// x as m * 2^k with m in [sqrt(1/2), sqrt(2)), for a finite x > 0.
static double split2(double x, int *k) {
    int e = 0;
    if (x < 0x1p-1022) {
        x = x * 0x1p54;
        e = -54;
    }
    u64 b = to_bits(x);
    e = e + (int)((b >> 52) & 0x7ff) - 1023;
    double m = from_bits((b & 0x000fffffffffffffULL) | 0x3ff0000000000000ULL);
    if (m > 1.41421356237309504880) {
        m = m * 0.5;
        e = e + 1;
    }
    *k = e;
    return m;
}

double dovy_gpu_log2(double x) {
    if (is_nan(x) || x <= 0.0 || x == inf_of()) {
        return dovy_gpu_log(x);
    }
    int k;
    double m = split2(x, &k);
    return (double)k + dovy_gpu_log(m) * 1.44269504088896338700e+00;
}

double dovy_gpu_log10(double x) {
    if (is_nan(x) || x <= 0.0 || x == inf_of()) {
        return dovy_gpu_log(x);
    }
    int k;
    double m = split2(x, &k);
    double dk = (double)k;
    return dk * 3.69423907715893078616e-13 + dovy_gpu_log(m) * 4.34294481903251816668e-01 +
           dk * 3.01029995663611771306e-01;
}

double dovy_gpu_log1p(double x) {
    if (is_nan(x)) {
        return x;
    }
    if (x == -1.0) {
        return -inf_of();
    }
    if (x < -1.0) {
        return nan_of();
    }
    if (x == inf_of()) {
        return x;
    }
    double u = 1.0 + x;
    if (u == 1.0) {
        return x;
    }
    return dovy_gpu_log(u) * (x / (u - 1.0));
}

double dovy_gpu_expm1(double x) {
    if (is_nan(x)) {
        return x;
    }
    if (x > 709.782712893383973096) {
        return inf_of();
    }
    if (x < -40.0) {
        return -1.0;
    }
    double u = dovy_gpu_exp(x);
    if (u == 1.0) {
        return x;
    }
    double um1 = u - 1.0;
    if (um1 == -1.0) {
        return -1.0;
    }
    if (dovy_gpu_fabs(x) > 0.5) {
        return um1;
    }
    return um1 * (x / dovy_gpu_log(u));
}

// x reduced by pi/2: x = n * pi/2 + y0 + y1, with |y0 + y1| <= pi/4.
static int rem_pio2(double x, double *y0, double *y1) {
    static const double pio2_1 = 1.57079632673412561417e+00, pio2_2 = 6.07710050630396597660e-11, pio2_2t = 2.02226624879595063154e-21,
                        pio2_3 = 2.02226624871116645580e-21, pio2_3t = 8.47842766036889956997e-32;
    if (dovy_gpu_fabs(x) <= 7.85398163397448278999e-01) {
        *y0 = x;
        *y1 = 0.0;
        return 0;
    }
    // fdlibm's three rounds: each takes off the next part of pi/2.
    double fn = nearest(x * 6.36619772367581382433e-01);
    double r = x - fn * pio2_1;
    double t = r;
    double w = fn * pio2_2;
    r = t - w;
    w = fn * pio2_2t - ((t - r) - w);
    t = r;
    w = fn * pio2_3;
    r = t - w;
    w = fn * pio2_3t - ((t - r) - w);
    *y0 = r - w;
    *y1 = (r - *y0) - w;
    return (int)(i64)fn;
}

static double k_sin(double x, double y) {
    static const double S1 = -1.66666666666666324348e-01, S2 = 8.33333333332248946124e-03,
                        S3 = -1.98412698298579493134e-04, S4 = 2.75573137070700676789e-06,
                        S5 = -2.50507602534068634195e-08, S6 = 1.58969099521155010221e-10;
    double z = x * x;
    double w = z * z;
    double r = S2 + z * (S3 + z * S4) + z * w * (S5 + z * S6);
    double v = z * x;
    return x - ((z * (0.5 * y - v * r) - y) - v * S1);
}

static double k_cos(double x, double y) {
    static const double C1 = 4.16666666666666019037e-02, C2 = -1.38888888888741095749e-03,
                        C3 = 2.48015872894767294178e-05, C4 = -2.75573143513906633035e-07,
                        C5 = 2.08757232129817482790e-09, C6 = -1.13596475577881948265e-11;
    double z = x * x;
    double w = z * z;
    double r = z * (C1 + z * (C2 + z * C3)) + w * w * (C4 + z * (C5 + z * C6));
    double hz = 0.5 * z;
    w = 1.0 - hz;
    return w + (((1.0 - w) - hz) + (z * r - x * y));
}

double dovy_gpu_sin(double x) {
    if (is_nan(x) || dovy_gpu_fabs(x) == inf_of()) {
        return nan_of();
    }
    if (dovy_gpu_fabs(x) < 0x1p-27) {
        return x;
    }
    double y0, y1;
    int n = rem_pio2(x, &y0, &y1);
    switch (n & 3) {
    case 0:
        return k_sin(y0, y1);
    case 1:
        return k_cos(y0, y1);
    case 2:
        return -k_sin(y0, y1);
    default:
        return -k_cos(y0, y1);
    }
}

double dovy_gpu_cos(double x) {
    if (is_nan(x) || dovy_gpu_fabs(x) == inf_of()) {
        return nan_of();
    }
    if (dovy_gpu_fabs(x) < 0x1p-27) {
        return 1.0;
    }
    double y0, y1;
    int n = rem_pio2(x, &y0, &y1);
    switch (n & 3) {
    case 0:
        return k_cos(y0, y1);
    case 1:
        return -k_sin(y0, y1);
    case 2:
        return -k_cos(y0, y1);
    default:
        return k_sin(y0, y1);
    }
}

double dovy_gpu_tan(double x) {
    if (is_nan(x) || dovy_gpu_fabs(x) == inf_of()) {
        return nan_of();
    }
    if (dovy_gpu_fabs(x) < 0x1p-27) {
        return x;
    }
    double y0, y1;
    int n = rem_pio2(x, &y0, &y1);
    double s = k_sin(y0, y1);
    double c = k_cos(y0, y1);
    return (n & 1) ? -c / s : s / c;
}

double dovy_gpu_atan(double x) {
    static const double atanhi[] = {4.63647609000806093515e-01, 7.85398163397448278999e-01,
                                    9.82793723247329054082e-01, 1.57079632679489655800e+00};
    static const double atanlo[] = {2.26987774529616870924e-17, 3.06161699786838301793e-17,
                                    1.39033110312309984516e-17, 6.12323399573676603587e-17};
    static const double aT[] = {3.33333333333329318027e-01,  -1.99999999998764832476e-01,
                                1.42857142725034663711e-01,  -1.11111104054623557880e-01,
                                9.09088713343650656196e-02,  -7.69187620504482999495e-02,
                                6.66107313738753120669e-02,  -5.83357013379057348645e-02,
                                4.97687799461593236017e-02,  -3.65315727442169155270e-02,
                                1.62858201153657823623e-02};
    if (is_nan(x)) {
        return x;
    }
    int negative = sign_bit(x);
    double a = dovy_gpu_fabs(x);
    int id;
    if (a >= 0x1p66) {
        double z = atanhi[3] + 0x1p-120;
        return negative ? -z : z;
    }
    if (a < 0.4375) {
        if (a < 0x1p-27) {
            return x;
        }
        id = -1;
    } else if (a < 1.1875) {
        if (a < 0.6875) {
            id = 0;
            x = (2.0 * a - 1.0) / (2.0 + a);
        } else {
            id = 1;
            x = (a - 1.0) / (a + 1.0);
        }
    } else if (a < 2.4375) {
        id = 2;
        x = (a - 1.5) / (1.0 + 1.5 * a);
    } else {
        id = 3;
        x = -1.0 / a;
    }
    double z = x * x;
    double w = z * z;
    double s1 = z * (aT[0] + w * (aT[2] + w * (aT[4] + w * (aT[6] + w * (aT[8] + w * aT[10])))));
    double s2 = w * (aT[1] + w * (aT[3] + w * (aT[5] + w * (aT[7] + w * aT[9]))));
    if (id < 0) {
        return x - x * (s1 + s2);
    }
    z = atanhi[id] - ((x * (s1 + s2) - atanlo[id]) - x);
    return negative ? -z : z;
}

static const double pi = 3.1415926535897931160E+00;
static const double pi_lo = 1.2246467991473531772E-16;

double dovy_gpu_atan2(double y, double x) {
    if (is_nan(x) || is_nan(y)) {
        return x + y;
    }
    if (x == 1.0) {
        return dovy_gpu_atan(y);
    }
    double inf = inf_of();
    if (y == 0.0) {
        if (sign_bit(x)) {
            return copy_sign(pi, y);
        }
        return y;
    }
    if (x == 0.0) {
        return copy_sign(1.57079632679489655800e+00, y);
    }
    if (dovy_gpu_fabs(x) == inf) {
        if (dovy_gpu_fabs(y) == inf) {
            return copy_sign(sign_bit(x) ? 3.0 * 7.85398163397448278999e-01 : 7.85398163397448278999e-01, y);
        }
        return copy_sign(sign_bit(x) ? pi : 0.0, y);
    }
    if (dovy_gpu_fabs(y) == inf) {
        return copy_sign(1.57079632679489655800e+00, y);
    }
    double z = dovy_gpu_atan(dovy_gpu_fabs(y / x));
    if (sign_bit(x)) {
        z = pi - (z - pi_lo);
    }
    return copy_sign(z, y);
}

double dovy_gpu_asin(double x) {
    if (is_nan(x)) {
        return x;
    }
    if (dovy_gpu_fabs(x) > 1.0) {
        return nan_of();
    }
    return dovy_gpu_atan2(x, __builtin_sqrt((1.0 - x) * (1.0 + x)));
}

double dovy_gpu_acos(double x) {
    if (is_nan(x)) {
        return x;
    }
    if (dovy_gpu_fabs(x) > 1.0) {
        return nan_of();
    }
    return dovy_gpu_atan2(__builtin_sqrt((1.0 - x) * (1.0 + x)), x);
}

double dovy_gpu_sinh(double x) {
    if (is_nan(x)) {
        return x;
    }
    double a = dovy_gpu_fabs(x);
    double h = copy_sign(0.5, x);
    if (a < 0x1p-28) {
        return x;
    }
    if (a < 709.0) {
        double t = dovy_gpu_expm1(a);
        if (a < 1.0) {
            return h * (2.0 * t - t * t / (t + 1.0));
        }
        return h * (t + t / (t + 1.0));
    }
    double w = dovy_gpu_exp(0.5 * a);
    return (h * w) * w;
}

double dovy_gpu_cosh(double x) {
    if (is_nan(x)) {
        return x;
    }
    double a = dovy_gpu_fabs(x);
    if (a < 0x1p-28) {
        return 1.0;
    }
    if (a < 0.5) {
        double t = dovy_gpu_expm1(a);
        return 1.0 + (t * t) / (2.0 * (1.0 + t));
    }
    if (a < 709.0) {
        double t = dovy_gpu_exp(a);
        return 0.5 * t + 0.5 / t;
    }
    double w = dovy_gpu_exp(0.5 * a);
    return (0.5 * w) * w;
}

double dovy_gpu_tanh(double x) {
    if (is_nan(x)) {
        return x;
    }
    double a = dovy_gpu_fabs(x);
    double r;
    if (a > 22.0) {
        r = 1.0;
    } else if (a >= 0.55) {
        double t = dovy_gpu_expm1(2.0 * a);
        r = 1.0 - 2.0 / (t + 2.0);
    } else if (a >= 0x1p-28) {
        double t = dovy_gpu_expm1(-2.0 * a);
        r = -t / (t + 2.0);
    } else {
        return x;
    }
    return copy_sign(r, x);
}

double dovy_gpu_asinh(double x) {
    if (is_nan(x) || dovy_gpu_fabs(x) == inf_of()) {
        return x;
    }
    double a = dovy_gpu_fabs(x);
    double r;
    if (a < 0x1p-28) {
        return x;
    }
    if (a > 0x1p28) {
        r = dovy_gpu_log(a) + 6.93147180559945286227e-01;
    } else if (a > 2.0) {
        r = dovy_gpu_log(2.0 * a + 1.0 / (__builtin_sqrt(a * a + 1.0) + a));
    } else {
        double t = a * a;
        r = dovy_gpu_log1p(a + t / (1.0 + __builtin_sqrt(1.0 + t)));
    }
    return copy_sign(r, x);
}

double dovy_gpu_acosh(double x) {
    if (is_nan(x)) {
        return x;
    }
    if (x < 1.0) {
        return nan_of();
    }
    if (x == inf_of()) {
        return x;
    }
    if (x > 0x1p28) {
        return dovy_gpu_log(x) + 6.93147180559945286227e-01;
    }
    if (x > 2.0) {
        return dovy_gpu_log(2.0 * x - 1.0 / (x + __builtin_sqrt(x * x - 1.0)));
    }
    double t = x - 1.0;
    return dovy_gpu_log1p(t + __builtin_sqrt(2.0 * t + t * t));
}

double dovy_gpu_atanh(double x) {
    if (is_nan(x)) {
        return x;
    }
    double a = dovy_gpu_fabs(x);
    if (a > 1.0) {
        return nan_of();
    }
    if (a == 1.0) {
        return copy_sign(inf_of(), x);
    }
    if (a < 0x1p-28) {
        return x;
    }
    double r;
    if (a < 0.5) {
        double t = a + a;
        r = 0.5 * dovy_gpu_log1p(t + t * a / (1.0 - a));
    } else {
        r = 0.5 * dovy_gpu_log1p((a + a) / (1.0 - a));
    }
    return copy_sign(r, x);
}

double dovy_gpu_cbrt(double x) {
    if (is_nan(x) || x == 0.0 || dovy_gpu_fabs(x) == inf_of()) {
        return x;
    }
    double a = dovy_gpu_fabs(x);
    double scale = 1.0;
    if (a < 0x1p-1000) {
        a = a * 0x1p300;
        scale = 0x1p-100;
    }
    double t = from_bits((u64)(high(a) / 3 + 715094163u) << 32);
    for (int i = 0; i < 5; i++) {
        t = t - (t * t * t - a) / (3.0 * t * t);
    }
    // One last step on the error, which the cube's rounding hides.
    double r = t * t * t;
    t = t - (r - a) / (3.0 * t * t);
    return copy_sign(t * scale, x);
}

double dovy_gpu_hypot(double x, double y) {
    double a = dovy_gpu_fabs(x);
    double b = dovy_gpu_fabs(y);
    double inf = inf_of();
    if (a == inf || b == inf) {
        return inf;
    }
    if (is_nan(a) || is_nan(b)) {
        return a + b;
    }
    if (a < b) {
        double t = a;
        a = b;
        b = t;
    }
    if (b == 0.0) {
        return a;
    }
    double s = 1.0;
    if (a > 0x1p500) {
        a = a * 0x1p-600;
        b = b * 0x1p-600;
        s = 0x1p600;
    } else if (b < 0x1p-500) {
        a = a * 0x1p600;
        b = b * 0x1p600;
        s = 0x1p-600;
    }
    double r = b / a;
    return s * (a * __builtin_sqrt(1.0 + r * r));
}

// erf and erfc, fdlibm's rational approximations on five intervals.
static const double erx = 8.45062911510467529297e-01;
static const double pp[] = {1.28379167095512558561e-01, -3.25042107247001499370e-01, -2.84817495755985104766e-02,
                            -5.77027029648944159157e-03, -2.37630166566501626084e-05};
static const double qq[] = {1.0, 3.97917223959155352819e-01, 6.50222499887672944485e-02, 5.08130628187576562776e-03,
                            1.32494738004321644526e-04, -3.96022827877536812320e-06};
static const double pa[] = {-2.36211856075265944077e-03, 4.14856118683748331666e-01, -3.72207876035701323847e-01,
                            3.18346619901161753674e-01,  -1.10894694282396677476e-01, 3.54783043256182359371e-02,
                            -2.16637559486879084300e-03};
static const double qa[] = {1.0, 1.06420880400844228286e-01, 5.40397917702171048937e-01, 7.18286544141962662868e-02,
                            1.26171219808761642112e-01, 1.36370839120290507362e-02, 1.19844998467991074170e-02};
static const double ra[] = {-9.86494403484714822705e-03, -6.93858572707181764372e-01, -1.05586262253232909814e+01,
                            -6.23753324503260060396e+01, -1.62396669462573470355e+02, -1.84605092906711035994e+02,
                            -8.12874355063065934246e+01, -9.81432934416914548592e+00};
static const double sa[] = {1.0, 1.96512716674392571292e+01, 1.37657754143519042600e+02, 4.34565877475229228821e+02,
                            6.45387271733267880336e+02, 4.29008140027567833386e+02, 1.08635005541779435134e+02,
                            6.57024977031928170135e+00, -6.04244152148580987438e-02};
static const double rb[] = {-9.86494292470009928597e-03, -7.99283237680523006574e-01, -1.77579549177547519889e+01,
                            -1.60636384855821916062e+02, -6.37566443368389627722e+02, -1.02509513161107724954e+03,
                            -4.83519191608651397019e+02};
static const double sb[] = {1.0, 3.03380607434824582924e+01, 3.25792512996573918826e+02, 1.53672958608443695994e+03,
                            3.19985821950859553908e+03, 2.55305040643316442583e+03, 4.74528541206955367215e+02,
                            -2.24409524465858183362e+01};

static double poly(const double *c, int n, double x) {
    double r = c[n - 1];
    for (int i = n - 2; i >= 0; i--) {
        r = r * x + c[i];
    }
    return r;
}

// r / x = erfc(x) for 1.25 <= x < 28, x > 0.
static double erfc_tail(double x) {
    double s = 1.0 / (x * x);
    double R, S;
    if (x < 1.0 / 0.35) {
        R = poly(ra, 8, s);
        S = poly(sa, 9, s);
    } else {
        R = poly(rb, 7, s);
        S = poly(sb, 8, s);
    }
    double z = from_bits(to_bits(x) & 0xffffffff00000000ULL);
    return dovy_gpu_exp(-z * z - 0.5625) * dovy_gpu_exp((z - x) * (z + x) + R / S) / x;
}

double dovy_gpu_erf(double x) {
    if (is_nan(x)) {
        return x;
    }
    double a = dovy_gpu_fabs(x);
    if (a < 0.84375) {
        if (a < 0x1p-28) {
            return x + 1.28379167095512586316e-01 * x;
        }
        double z = x * x;
        return x + x * (poly(pp, 5, z) / poly(qq, 6, z));
    }
    if (a < 1.25) {
        double s = a - 1.0;
        double r = erx + poly(pa, 7, s) / poly(qa, 7, s);
        return copy_sign(r, x);
    }
    if (a >= 6.0) {
        return copy_sign(1.0, x);
    }
    return copy_sign(1.0 - erfc_tail(a), x);
}

double dovy_gpu_erfc(double x) {
    if (is_nan(x)) {
        return x;
    }
    double a = dovy_gpu_fabs(x);
    if (a < 0.84375) {
        if (a < 0x1p-56) {
            return 1.0 - x;
        }
        double z = x * x;
        double y = poly(pp, 5, z) / poly(qq, 6, z);
        if (x < 0.25) {
            return 1.0 - (x + x * y);
        }
        return 0.5 - (x * y + (x - 0.5));
    }
    if (a < 1.25) {
        double s = a - 1.0;
        double p = poly(pa, 7, s) / poly(qa, 7, s);
        return x >= 0.0 ? (1.0 - erx) - p : 1.0 + (erx + p);
    }
    if (a < 28.0) {
        if (x < -6.0) {
            return 2.0;
        }
        double r = erfc_tail(a);
        return x > 0.0 ? r : 2.0 - r;
    }
    return x > 0.0 ? 0.0 : 2.0;
}

static int is_integer(double y) { return dovy_gpu_trunc(y) == y; }

static int is_odd_integer(double y) {
    if (!is_integer(y) || dovy_gpu_fabs(y) >= 0x1p53) {
        return 0;
    }
    double h = y * 0.5;
    return dovy_gpu_trunc(h) != h;
}

double dovy_gpu_pow(double x, double y) {
    double inf = inf_of();
    if (y == 0.0 || x == 1.0) {
        return 1.0;
    }
    if (is_nan(x) || is_nan(y)) {
        return x + y;
    }
    double ay = dovy_gpu_fabs(y);
    double ax = dovy_gpu_fabs(x);
    if (ay == inf) {
        if (ax == 1.0) {
            return 1.0;
        }
        return (ax > 1.0) == (y > 0.0) ? inf : 0.0;
    }
    int odd = is_odd_integer(y);
    if (x == 0.0) {
        if (y < 0.0) {
            return odd ? copy_sign(inf, x) : inf;
        }
        return odd ? x : 0.0;
    }
    if (ax == inf) {
        double r = y < 0.0 ? 0.0 : inf;
        return (sign_bit(x) && odd) ? -r : r;
    }
    double sign = 1.0;
    if (sign_bit(x)) {
        if (!is_integer(y)) {
            return nan_of();
        }
        if (odd) {
            sign = -1.0;
        }
    }
    // x^2, x^3, x^4 by multiplying, as exact as the C library.
    if (is_integer(y) && ay <= 4.0) {
        i64 n = (i64)ay;
        double b = ax;
        double r = 1.0;
        while (n > 0) {
            if (n & 1) {
                r = r * b;
            }
            b = b * b;
            n = n >> 1;
        }
        if (y < 0.0) {
            r = 1.0 / r;
        }
        return sign * r;
    }
    // y * log(ax) as a sum of two doubles, so that its rounding does not
    // become the result's error: e^(th + tl) = e^th * (1 + tl).
    int k;
    double m = split2(ax, &k);
    double kd = (double)k;
    double L = dovy_gpu_log(m);
    double a = kd * ln2_hi;
    double sh = a + L;
    double sl = (a - sh) + L + kd * ln2_lo;
    double th = y * sh;
    double tl = __builtin_fma(y, sh, -th) + y * sl;
    double r = dovy_gpu_exp(th);
    return sign * (r + r * tl);
}

// Dovy's `f32` functions computed in `float`: the argument reduced as in
// the `double` ones, polynomials fitted for `float`, and `fma` where a
// product must not round before its sum.

static float float_of(u32 b) {
    float f;
    __builtin_memcpy(&f, &b, 4);
    return f;
}

static u32 bits_of(float f) {
    u32 b;
    __builtin_memcpy(&b, &f, 4);
    return b;
}

float dovy_gpu_expf(float x) {
    if (x != x) return x;
    if (x > 88.72284f) return float_of(0x7f800000);
    if (x < -103.97208f) return 0.0f;
    float n = x * 1.44269504f;
    int i = (int)(n < 0.0f ? n - 0.5f : n + 0.5f);
    n = (float)i;
    float r = __builtin_fmaf(n, -6.93145752e-1f, x);
    r = __builtin_fmaf(n, -1.42860677e-6f, r);
    float p = 1.37805939e-3f;
    p = __builtin_fmaf(p, r, 8.37312452e-3f);
    p = __builtin_fmaf(p, r, 4.16695364e-2f);
    p = __builtin_fmaf(p, r, 1.66664720e-1f);
    p = __builtin_fmaf(p, r, 4.99999851e-1f);
    p = __builtin_fmaf(p, r, 1.0f);
    p = __builtin_fmaf(p, r, 1.0f);
    // By 2^i in two steps: 2^128 and the subnormals are past one.
    int h = i / 2;
    return p * float_of((u32)(h + 127) << 23) * float_of((u32)(i - h + 127) << 23);
}

float dovy_gpu_logf(float x) {
    if (!(x > 0.0f)) return x == 0.0f ? -float_of(0x7f800000) : float_of(0x7fc00000);
    if (x == float_of(0x7f800000)) return x;
    float k = 0.0f;
    if (x < 1.17549435e-38f) {
        x *= 8388608.0f;
        k = -23.0f;
    }
    // x = 2^e m, with m from 2/3 to 4/3.
    int e = (int)(bits_of(x) - 0x3f2aaaabU) >> 23;
    float f = float_of(bits_of(x) - ((u32)e << 23)) - 1.0f;
    k += (float)e;
    float s = f * f;
    float r = __builtin_fmaf(-0.130310059f, f, 0.140869141f);
    float t = __builtin_fmaf(-0.121483803f, f, 0.139814854f);
    r = __builtin_fmaf(r, s, t);
    r = __builtin_fmaf(r, f, -0.166846052f);
    r = __builtin_fmaf(r, f, 0.200120345f);
    r = __builtin_fmaf(r, f, -0.249996200f);
    r = __builtin_fmaf(r, f, 0.333331972f);
    r = __builtin_fmaf(r, f, -0.5f);
    r = __builtin_fmaf(r, s, f);
    return __builtin_fmaf(k, 0.693147182f, r);
}

float dovy_gpu_tanhf(float x) {
    float a = float_of(bits_of(x) & 0x7fffffffU);
    if (a < 0.6f) {
        float s = x * x;
        float p = 2.193083256e-03f;
        p = __builtin_fmaf(p, s, -8.229019282e-03f);
        p = __builtin_fmaf(p, s, 2.172030475e-02f);
        p = __builtin_fmaf(p, s, -5.395010280e-02f);
        p = __builtin_fmaf(p, s, 1.333323045e-01f);
        p = __builtin_fmaf(p, s, -3.333333137e-01f);
        return __builtin_fmaf(p * s, x, x);
    }
    // 1 - 2 / (exp(2a) + 1), which is 1 from 9.02 on.
    float r = a > 9.1f ? 1.0f : 1.0f - 2.0f / (dovy_gpu_expf(2.0f * a) + 1.0f);
    if (x != x) return x;
    return x < 0.0f ? -r : r;
}

// fdlibm's s_erff.c; the square in the tail's exponent is kept whole by an
// `fma` where fdlibm cuts the argument's bits.
float dovy_gpu_erff(float x) {
    float a = float_of(bits_of(x) & 0x7fffffffU);
    if (x != x) return x;
    if (a < 0.84375f) {
        float z = x * x;
        float r = 1.2837916613e-01f + z * (-3.2504209876e-01f + z * (-2.8481749818e-02f + z * (-5.7702702470e-03f
            + z * -2.3763017452e-05f)));
        float s = 1.0f + z * (3.9791721106e-01f + z * (6.5022252500e-02f + z * (5.0813062117e-03f
            + z * (1.3249473704e-04f + z * -3.9602282413e-06f))));
        return __builtin_fmaf(x, r / s, x);
    }
    float y = 1.0f;
    if (a < 1.25f) {
        float s = a - 1.0f;
        float p = -2.3621185683e-03f + s * (4.1485610604e-01f + s * (-3.7220788002e-01f + s * (3.1834661961e-01f
            + s * (-1.1089469492e-01f + s * (3.5478305072e-02f + s * -2.1663755178e-03f)))));
        float q = 1.0f + s * (1.0642088205e-01f + s * (5.4039794207e-01f + s * (7.1828655899e-02f
            + s * (1.2617121637e-01f + s * (1.3637083583e-02f + s * 1.1984500103e-02f)))));
        y = 8.4506291151e-01f + p / q;
    } else if (a < 4.0f) {
        float s = 1.0f / (a * a);
        float R, S;
        if (a < 1.0f / 0.35f) {
            R = -9.8649440333e-03f + s * (-6.9385856390e-01f + s * (-1.0558626175e+01f + s * (-6.2375331879e+01f
                + s * (-1.6239666748e+02f + s * (-1.8460508728e+02f + s * (-8.1287437439e+01f + s * -9.8143291473e+00f))))));
            S = 1.0f + s * (1.9651271820e+01f + s * (1.3765776062e+02f + s * (4.3456588745e+02f + s * (6.4538726807e+02f
                + s * (4.2900814819e+02f + s * (1.0863500214e+02f + s * (6.5702495575e+00f + s * -6.0424413532e-02f)))))));
        } else {
            R = -9.8649431020e-03f + s * (-7.9928326607e-01f + s * (-1.7757955551e+01f + s * (-1.6063638306e+02f
                + s * (-6.3756646729e+02f + s * (-1.0250950928e+03f + s * -4.8351919556e+02f)))));
            S = 1.0f + s * (3.0338060379e+01f + s * (3.2579251099e+02f + s * (1.5367296143e+03f + s * (3.1998581543e+03f
                + s * (2.5530502930e+03f + s * (4.7452853394e+02f + s * -2.2440952301e+01f))))));
        }
        float q = a * a;
        float left = __builtin_fmaf(a, a, -q);
        y = 1.0f - dovy_gpu_expf(-q) * dovy_gpu_expf(R / S - 0.5625f - left) / a;
    }
    return x < 0.0f ? -y : y;
}

// Rounding to a whole number: from 2^23 on, every `float` is one.
static float with_sign(float a, float x) { return float_of(bits_of(a) | (bits_of(x) & 0x80000000U)); }

float dovy_gpu_truncf(float x) {
    float a = float_of(bits_of(x) & 0x7fffffffU);
    return a < 8388608.0f ? with_sign((float)(int)a, x) : x;
}

float dovy_gpu_floorf(float x) {
    float t = dovy_gpu_truncf(x);
    return t > x ? t - 1.0f : t;
}

float dovy_gpu_ceilf(float x) {
    float t = dovy_gpu_truncf(x);
    return t < x ? with_sign(t + 1.0f, x) : t;
}

float dovy_gpu_roundf(float x) {
    float t = dovy_gpu_truncf(x);
    float a = float_of(bits_of(x - t) & 0x7fffffffU);
    return a >= 0.5f ? t + with_sign(1.0f, x) : t;
}

// The others: computed on doubles, rounded once.
#define F1(name)                                                                                                 \
    float dovy_gpu_##name##f(float x) { return (float)dovy_gpu_##name((double)x); }
#define F2(name)                                                                                                 \
    float dovy_gpu_##name##f(float x, float y) { return (float)dovy_gpu_##name((double)x, (double)y); }

F1(exp2)
F1(expm1)
F1(log2)
F1(log10)
F1(log1p)
F1(sin)
F1(cos)
F1(tan)
F1(asin)
F1(acos)
F1(atan)
F1(sinh)
F1(cosh)
F1(asinh)
F1(acosh)
F1(atanh)
F1(cbrt)
F1(fabs)
F1(erfc)
F2(pow)
F2(atan2)

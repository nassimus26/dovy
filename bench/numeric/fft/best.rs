// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in Rust at its best: the same radix-2 transform, with the roots of
// each pass side by side in one table (those of the pass of half width h
// start at h), so that rustc can vectorize the butterflies.

const ROUNDS: usize = 5;

fn fft(re: &mut [f64], im: &mut [f64], wr: &[f64], wi: &[f64], inverse: bool) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n / 2;
        while j & bit != 0 {
            j ^= bit;
            bit /= 2;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let sign = if inverse { -1.0 } else { 1.0 };
    let mut half = 1;
    while half < n {
        let (wr, wi) = (&wr[half..2 * half], &wi[half..2 * half]);
        for (re, im) in re.chunks_exact_mut(2 * half).zip(im.chunks_exact_mut(2 * half)) {
            let (ra, rb) = re.split_at_mut(half);
            let (ia, ib) = im.split_at_mut(half);
            butterflies(ra, ia, rb, ib, wr, wi, sign);
        }
        half *= 2;
    }
}

// Rust doesn't fuse a multiply and an add by itself, so it is asked to.
fn butterflies(ra: &mut [f64], ia: &mut [f64], rb: &mut [f64], ib: &mut [f64], wr: &[f64], wi: &[f64], sign: f64) {
    let n = ra.len();
    let (ia, rb, ib, wr, wi) = (&mut ia[..n], &mut rb[..n], &mut ib[..n], &wr[..n], &wi[..n]);
    for k in 0..n {
        let (c, s) = (wr[k], sign * wi[k]);
        let tr = rb[k].mul_add(c, -(ib[k] * s));
        let ti = rb[k].mul_add(s, ib[k] * c);
        rb[k] = ra[k] - tr;
        ib[k] = ia[k] - ti;
        ra[k] += tr;
        ia[k] += ti;
    }
}

// The roots of every pass, in the order the passes read them.
fn passes(w: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![0.0; n];
    let mut half = n / 2;
    while half >= 1 {
        for k in 0..half {
            out[half + k] = w[k * (n / 2 / half)];
        }
        half /= 2;
    }
    out
}

fn main() {
    let n: usize = std::env::args().nth(1).map_or(1024, |s| s.parse().unwrap());
    let (mut re, mut im) = (Vec::with_capacity(n), Vec::with_capacity(n));
    let mut x: i64 = 1;
    for _ in 0..n {
        x = x * 48271 % 2147483647;
        re.push((x % 2001 - 1000) as f64 / 1000.0);
        im.push(0.0);
    }
    let (mut c, mut s) = (-1.0f64, 0.0f64);
    let mut m = 2;
    while m < n {
        let half = ((1.0 + c) / 2.0).sqrt();
        s = if m == 2 { 1.0 } else { s / (2.0 * half) };
        c = half;
        m *= 2;
    }
    let (mut wr, mut wi) = (Vec::new(), Vec::new());
    let (mut r, mut i) = (1.0f64, 0.0f64);
    for _ in 0..n / 2 {
        wr.push(r);
        wi.push(i);
        let next = r * c + i * s;
        i = i * c - r * s;
        r = next;
    }
    let (wr, wi) = (passes(&wr, n), passes(&wi, n));
    let scale = 1.0 / n as f64;
    for _ in 0..ROUNDS {
        fft(&mut re, &mut im, &wr, &wi, false);
        fft(&mut re, &mut im, &wr, &wi, true);
        for k in 0..n {
            re[k] *= scale;
            im[k] *= scale;
        }
    }
    fft(&mut re, &mut im, &wr, &wi, false);
    let energy: f64 = (0..n).fold(0.0, |e, k| e + (re[k] * re[k] + im[k] * im[k]));
    println!("{:?} {:?} {:?}", energy, re[1], im[1]);
}

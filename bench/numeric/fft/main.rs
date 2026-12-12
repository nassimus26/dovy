// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in Rust, written as main.dovy is, over two Vec<f64>.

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
    let mut size = 2;
    while size <= n {
        let (half, step) = (size / 2, n / size);
        let mut start = 0;
        while start < n {
            for k in 0..half {
                let (a, b) = (start + k, start + k + half);
                let (c, s) = (wr[k * step], sign * wi[k * step]);
                let tr = re[b] * c - im[b] * s;
                let ti = re[b] * s + im[b] * c;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
            start += size;
        }
        size *= 2;
    }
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

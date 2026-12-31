// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// n-body in Rust at its best: the four planets are the four lanes of a
// vector, one vector for each coordinate. The ten pairs are the sun with
// each planet, each planet with its neighbour in the ring of four, and each
// with the one across, so a step takes three square roots of four lanes.

use std::arch::x86_64::*;
use std::ops::{Add, Mul, Sub};

const SOLAR_MASS: f64 = 4.0 * 3.141592653589793 * 3.141592653589793;
const DAYS_PER_YEAR: f64 = 365.24;
const DT: f64 = 0.01;

#[derive(Clone, Copy)]
struct V(__m256d);

// Every program here is built for x86-64-v3, which has these instructions.
impl V {
    #[inline(always)]
    fn of(a: [f64; 4]) -> V { unsafe { V(_mm256_loadu_pd(a.as_ptr())) } }
    #[inline(always)]
    fn splat(x: f64) -> V { unsafe { V(_mm256_set1_pd(x)) } }
    #[inline(always)]
    fn array(self) -> [f64; 4] { unsafe { std::mem::transmute(self.0) } }
    #[inline(always)]
    fn sum(self) -> f64 { let a = self.array(); a[0] + a[1] + a[2] + a[3] }
    #[inline(always)]
    fn next(self) -> V { unsafe { V(_mm256_permute4x64_pd::<0b00_11_10_01>(self.0)) } }
    #[inline(always)]
    fn back(self) -> V { unsafe { V(_mm256_permute4x64_pd::<0b10_01_00_11>(self.0)) } }
    #[inline(always)]
    fn across(self) -> V { unsafe { V(_mm256_permute4x64_pd::<0b01_00_11_10>(self.0)) } }
    /// self * a + b, rounded once.
    #[inline(always)]
    fn fma(self, a: V, b: V) -> V { unsafe { V(_mm256_fmadd_pd(self.0, a.0, b.0)) } }
}
impl Add for V { type Output = V; #[inline(always)] fn add(self, o: V) -> V { unsafe { V(_mm256_add_pd(self.0, o.0)) } } }
impl Sub for V { type Output = V; #[inline(always)] fn sub(self, o: V) -> V { unsafe { V(_mm256_sub_pd(self.0, o.0)) } } }
impl Mul for V { type Output = V; #[inline(always)] fn mul(self, o: V) -> V { unsafe { V(_mm256_mul_pd(self.0, o.0)) } } }

#[inline(always)]
fn magnitude(d: [V; 3]) -> V {
    let d2 = d[0].fma(d[0], d[1].fma(d[1], d[2] * d[2]));
    unsafe { V(_mm256_div_pd(_mm256_set1_pd(DT), _mm256_mul_pd(d2.0, _mm256_sqrt_pd(d2.0)))) }
}

struct System { sun: [f64; 3], sun_v: [f64; 3], p: [V; 3], v: [V; 3], mass: V }

impl System {
    fn energy(&self) -> f64 {
        let m = self.mass.array();
        let p = self.p.map(V::array);
        let v = self.v.map(V::array);
        let square = |a: [f64; 3]| a[0] * a[0] + a[1] * a[1] + a[2] * a[2];
        let mut e = 0.5 * SOLAR_MASS * square(self.sun_v);
        for i in 0..4 {
            e += 0.5 * m[i] * square([v[0][i], v[1][i], v[2][i]]);
            e -= SOLAR_MASS * m[i] / square([0, 1, 2].map(|k| self.sun[k] - p[k][i])).sqrt();
            for j in i + 1..4 {
                e -= m[i] * m[j] / square([0, 1, 2].map(|k| p[k][i] - p[k][j])).sqrt();
            }
        }
        e
    }

    fn run(&mut self, steps: usize) {
        let mass = self.mass;
        let (next_mass, across_mass) = (mass.next(), mass.across());
        let (solar, dt) = (V::splat(SOLAR_MASS), V::splat(DT));
        for _ in 0..steps {
            let p = self.p;
            // The sun and each planet.
            let a = [0, 1, 2].map(|k| V::splat(self.sun[k]) - p[k]);
            let near = magnitude(a);
            let (pull, push) = (mass * near, solar * near);
            // Each planet and the next one: one side now, the other turned back.
            let b = [0, 1, 2].map(|k| p[k] - p[k].next());
            let ring = magnitude(b);
            let (mine, theirs) = (next_mass * ring, mass * ring);
            // Each planet and the one across.
            let c = [0, 1, 2].map(|k| p[k] - p[k].across());
            let far = across_mass * magnitude(c);
            for k in 0..3 {
                self.sun_v[k] -= (a[k] * pull).sum();
                self.sun[k] += DT * self.sun_v[k];
                self.v[k] = a[k].fma(push, self.v[k]) - b[k] * mine + (b[k] * theirs).back() - c[k] * far;
                self.p[k] = dt.fma(self.v[k], p[k]);
            }
        }
    }
}

fn main() {
    let n: usize = std::env::args().nth(1).map_or(1000, |s| s.parse().unwrap());
    let mass = V::of([9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05]) * V::splat(SOLAR_MASS);
    let v = [
        [1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03],
        [7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03],
        [-6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05],
    ].map(|a| V::of(a) * V::splat(DAYS_PER_YEAR));
    let p = [
        [4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971148509165e+01],
        [-1.16032004402742839e+00, 4.12479856412430479e+00, -1.51111514016986312e+01, -2.59193146099879641e+01],
        [-1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655734e-01, 1.79258772950371181e-01],
    ].map(V::of);
    let mut s = System { sun: [0.0; 3], sun_v: v.map(|x| -(x * mass).sum() / SOLAR_MASS), p, v, mass };
    println!("{}", s.energy());
    s.run(n);
    println!("{}", s.energy());
}

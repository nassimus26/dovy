// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// raytracer in Rust, written as main.dovy is: a Copy vector with
// operators, spheres, one scene.

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy)]
struct Vec3 {
    x: f64,
    y: f64,
    z: f64,
}

fn vec(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        vec(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        vec(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, k: f64) -> Vec3 {
        vec(self.x * k, self.y * k, self.z * k)
    }
}

impl Vec3 {
    fn dot(self, o: Vec3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    fn unit(self) -> Vec3 {
        self * (1.0 / self.dot(self).sqrt())
    }
}

struct Sphere {
    center: Vec3,
    radius: f64,
    color: Vec3,
    mirror: f64,
}

impl Sphere {
    /// How far along the ray the sphere is met, or -1.
    fn hit(&self, origin: Vec3, dir: Vec3) -> f64 {
        let oc = origin - self.center;
        let b = oc.dot(dir);
        let c = oc.dot(oc) - self.radius * self.radius;
        let disc = b * b - c;
        if disc < 0.0 {
            return -1.0;
        }
        let root = disc.sqrt();
        let near = -b - root;
        if near > 0.000001 {
            return near;
        }
        let far = -b + root;
        if far > 0.000001 { far } else { -1.0 }
    }
}

struct Scene {
    spheres: Vec<Sphere>,
    light: Vec3,
}

impl Scene {
    fn trace(&self, origin: Vec3, dir: Vec3, depth: i32) -> Vec3 {
        let mut best = -1.0;
        let mut found: Option<&Sphere> = None;
        for s in &self.spheres {
            let t = s.hit(origin, dir);
            if t > 0.0 && (best < 0.0 || t < best) {
                best = t;
                found = Some(s);
            }
        }
        let Some(s) = found else { return self.sky(dir) };
        let point = origin + dir * best;
        let normal = (point - s.center).unit();
        let mut diffuse = normal.dot(self.light);
        if diffuse < 0.0 || self.shadowed(point) {
            diffuse = 0.0;
        }
        let own = s.color * (0.15 + 0.85 * diffuse);
        if s.mirror == 0.0 || depth >= 4 {
            return own;
        }
        let bounce = dir - normal * (2.0 * dir.dot(normal));
        own * (1.0 - s.mirror) + self.trace(point, bounce, depth + 1) * s.mirror
    }

    fn shadowed(&self, point: Vec3) -> bool {
        self.spheres.iter().any(|s| s.hit(point, self.light) > 0.0)
    }

    fn sky(&self, dir: Vec3) -> Vec3 {
        let t = 0.5 * (dir.y + 1.0);
        vec(1.0, 1.0, 1.0) * (1.0 - t) + vec(0.5, 0.7, 1.0) * t
    }
}

fn scene() -> Scene {
    let mut spheres = vec![Sphere { center: vec(0.0, -1000.0, 0.0), radius: 1000.0, color: vec(0.8, 0.8, 0.8), mirror: 0.25 }];
    let mut x: i64 = 1;
    for i in 0..10 {
        x = x * 48271 % 2147483647;
        let red = (x % 100) as f64 / 100.0;
        let green = (x / 100 % 100) as f64 / 100.0;
        let blue = (x / 10000 % 100) as f64 / 100.0;
        let radius = 0.3 + (x / 1000000 % 30) as f64 / 100.0;
        let center = vec((i % 5) as f64 * 1.5 - 3.0, radius, (i / 5) as f64 * 2.0 + 1.0);
        let mirror = if i % 3 == 0 { 0.6 } else { 0.0 };
        spheres.push(Sphere { center, radius, color: vec(red, green, blue), mirror });
    }
    Scene { spheres, light: vec(-0.5, 1.0, -0.6).unit() }
}

fn clamp(v: f64) -> f64 {
    if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v }
}

fn main() {
    let n: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(100);
    let world = scene();
    let eye = vec(0.0, 1.5, -5.0);
    let size = n as f64;
    let (mut red, mut green, mut blue) = (0.0, 0.0, 0.0);
    for py in 0..n {
        for px in 0..n {
            let mut color = vec(0.0, 0.0, 0.0);
            for sub in 0..4 {
                let dx = (px as f64 + 0.25 + 0.5 * (sub % 2) as f64) / size - 0.5;
                let dy = 0.5 - (py as f64 + 0.25 + 0.5 * (sub / 2) as f64) / size;
                color = color + world.trace(eye, vec(dx, dy - 0.1, 1.0).unit(), 0);
            }
            red += clamp(color.x * 0.25);
            green += clamp(color.y * 0.25);
            blue += clamp(color.z * 0.25);
        }
    }
    println!("{red} {green} {blue}");
}

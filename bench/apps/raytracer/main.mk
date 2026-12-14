// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A small ray tracer in Mk, written as reference.c is: spheres, a light,
// shadows and mirrors, four samples a pixel.
import std.math

struct V3 {
    x: f64
    y: f64
    z: f64
}

V3.Add(self, b: V3): V3 {
    return V3(x: self.x + b.x, y: self.y + b.y, z: self.z + b.z)
}

V3.Sub(self, b: V3): V3 {
    return V3(x: self.x - b.x, y: self.y - b.y, z: self.z - b.z)
}

V3.Mul(self, k: f64): V3 {
    return V3(x: self.x * k, y: self.y * k, z: self.z * k)
}

V3.Dot(self, b: V3): f64 {
    return self.x * b.x + self.y * b.y + self.z * b.z
}

V3.Unit(self): V3 {
    return self.Mul(1.0 / math.Sqrt(self.Dot(self)))
}

Vec(x: f64, y: f64, z: f64): V3 {
    return V3(x: x, y: y, z: z)
}

struct Sphere {
    center: V3
    radius: f64
    color: V3
    mirror: f64
}

struct Scene {
    spheres: List[Sphere]
    light: V3
}

// How far along the ray the sphere is met, or -1.
Hit(s: &Sphere, origin: V3, dir: V3): f64 {
    oc := origin.Sub(s.center)
    b := oc.Dot(dir)
    c := oc.Dot(oc) - s.radius * s.radius
    disc := b * b - c
    if disc < 0.0 {
        return -1.0
    }
    root := math.Sqrt(disc)
    near := -b - root
    if near > 0.000001 {
        return near
    }
    far := -b + root
    return if far > 0.000001 { far } else { -1.0 }
}

Shadowed(sc: &Scene, point: V3): bool {
    for s in &sc.spheres {
        if Hit(s, point, sc.light) > 0.0 {
            return true
        }
    }
    return false
}

Sky(dir: V3): V3 {
    t := 0.5 * (dir.y + 1.0)
    return Vec(1.0, 1.0, 1.0).Mul(1.0 - t).Add(Vec(0.5, 0.7, 1.0).Mul(t))
}

Trace(sc: &Scene, origin: V3, dir: V3, depth: int): V3 {
    var best := -1.0
    var found := -1
    for i, s in &sc.spheres {
        t := Hit(s, origin, dir)
        if t > 0.0 && (best < 0.0 || t < best) {
            best = t
            found = i
        }
    }
    if found < 0 {
        return Sky(dir)
    }
    s := sc.spheres[found]
    point := origin.Add(dir.Mul(best))
    normal := point.Sub(s.center).Unit()
    var diffuse := normal.Dot(sc.light)
    if diffuse < 0.0 || Shadowed(sc, point) {
        diffuse = 0.0
    }
    own := s.color.Mul(0.15 + 0.85 * diffuse)
    if s.mirror == 0.0 || depth >= 4 {
        return own
    }
    bounce := dir.Sub(normal.Mul(2.0 * dir.Dot(normal)))
    return own.Mul(1.0 - s.mirror).Add(Trace(sc, point, bounce, depth + 1).Mul(s.mirror))
}

MakeScene(a: &Arena): OutOfMemory!Scene {
    var spheres := List[Sphere].New(a)
    try spheres.Push(Sphere(center: Vec(0.0, -1000.0, 0.0), radius: 1000.0, color: Vec(0.8, 0.8, 0.8), mirror: 0.25))
    var x := 1
    for i in 0..10 {
        x = x * 48271 % 2147483647
        red := Cast[f64](x % 100) / 100.0
        green := Cast[f64](x / 100 % 100) / 100.0
        blue := Cast[f64](x / 10000 % 100) / 100.0
        radius := 0.3 + Cast[f64](x / 1000000 % 30) / 100.0
        center := Vec(Cast[f64](i % 5) * 1.5 - 3.0, radius, Cast[f64](i / 5) * 2.0 + 1.0)
        mirror := if i % 3 == 0 { 0.6 } else { 0.0 }
        try spheres.Push(Sphere(center: center, radius: radius, color: Vec(red, green, blue), mirror: mirror))
    }
    return Scene(spheres: spheres, light: Vec(-0.5, 1.0, -0.6).Unit())
}

Clamp(v: f64): f64 {
    return if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 100 }
    sc := try MakeScene(sys.arena)
    eye := Vec(0.0, 1.5, -5.0)
    size := Cast[f64](n)
    var red := 0.0
    var green := 0.0
    var blue := 0.0
    for py in 0..n {
        for px in 0..n {
            var color := Vec(0.0, 0.0, 0.0)
            for k in 0..4 {
                dx := (Cast[f64](px) + 0.25 + 0.5 * Cast[f64](k % 2)) / size - 0.5
                dy := 0.5 - (Cast[f64](py) + 0.25 + 0.5 * Cast[f64](k / 2)) / size
                color = color.Add(Trace(&sc, eye, Vec(dx, dy - 0.1, 1.0).Unit(), 0))
            }
            red += Clamp(color.x * 0.25)
            green += Clamp(color.y * 0.25)
            blue += Clamp(color.z * 0.25)
        }
    }
    try sys.Print("{red} {green} {blue}\n", (red, green, blue))
}

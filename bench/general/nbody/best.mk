// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// nbody in Mk at its best: the sun apart, the four planets in the lanes of a
// vector, so that ten pairs take three vector steps.
import std.math
import std.simd

const SolarMass: f64 = 4.0 * 3.141592653589793 * 3.141592653589793
const DaysPerYear: f64 = 365.24
const Dt: f64 = 0.01

type V = simd.Vec[f64, 4]

struct Bodies {
    sx: f64
    sy: f64
    sz: f64
    svx: f64
    svy: f64
    svz: f64
    x: V
    y: V
    z: V
    vx: V
    vy: V
    vz: V
    mass: V
}

Next(v: V): V {
    return v.Shuffle(v, [1, 2, 3, 0])
}

Back(v: V): V {
    return v.Shuffle(v, [3, 0, 1, 2])
}

Across(v: V): V {
    return v.Shuffle(v, [2, 3, 0, 1])
}

Magnitude(dx: V, dy: V, dz: V): V {
    d2 := dx * dx + dy * dy + dz * dz
    return V.Splat(Dt) / (d2 * d2.Sqrt())
}

Energy(s: &Bodies): f64 {
    x := s.x.ToArray()
    y := s.y.ToArray()
    z := s.z.ToArray()
    mass := s.mass.ToArray()
    v2 := (s.vx * s.vx + s.vy * s.vy + s.vz * s.vz).ToArray()
    var e := 0.5 * SolarMass * (s.svx * s.svx + s.svy * s.svy + s.svz * s.svz)
    for i in 0..4 {
        e += 0.5 * mass[i] * v2[i]
        dx := s.sx - x[i]
        dy := s.sy - y[i]
        dz := s.sz - z[i]
        e -= SolarMass * mass[i] / math.Sqrt(dx * dx + dy * dy + dz * dz)
        for j in i + 1..4 {
            ex := x[i] - x[j]
            ey := y[i] - y[j]
            ez := z[i] - z[j]
            e -= mass[i] * mass[j] / math.Sqrt(ex * ex + ey * ey + ez * ez)
        }
    }
    return e
}

Run(start: Bodies, steps: int): Bodies {
    var s := start
    mass := s.mass
    next_mass := Next(mass)
    across_mass := Across(mass)
    solar := V.Splat(SolarMass)
    dt := V.Splat(Dt)
    for _ in 0..steps {
        // The sun and each planet.
        ax := V.Splat(s.sx) - s.x
        ay := V.Splat(s.sy) - s.y
        az := V.Splat(s.sz) - s.z
        a := Magnitude(ax, ay, az)
        pull := mass * a
        push := solar * a
        s.svx -= (ax * pull).ReduceSum()
        s.svy -= (ay * pull).ReduceSum()
        s.svz -= (az * pull).ReduceSum()
        // Each planet and the next one: one side now, the other turned back.
        bx := s.x - Next(s.x)
        by := s.y - Next(s.y)
        bz := s.z - Next(s.z)
        b := Magnitude(bx, by, bz)
        mine := next_mass * b
        theirs := mass * b
        // Each planet and the one across.
        cx := s.x - Across(s.x)
        cy := s.y - Across(s.y)
        cz := s.z - Across(s.z)
        far := across_mass * Magnitude(cx, cy, cz)
        s.vx = s.vx + ax * push - bx * mine + Back(bx * theirs) - cx * far
        s.vy = s.vy + ay * push - by * mine + Back(by * theirs) - cy * far
        s.vz = s.vz + az * push - bz * mine + Back(bz * theirs) - cz * far
        s.sx += Dt * s.svx
        s.sy += Dt * s.svy
        s.sz += Dt * s.svz
        s.x = s.x + dt * s.vx
        s.y = s.y + dt * s.vy
        s.z = s.z + dt * s.vz
    }
    return s
}

export Main(sys: &System): WriteError!void {
    var n := 1000
    if sys.args.Len() > 1 {
        n = int(sys.args[1].ParseInt() else { 1000 })
    }
    days := V.Splat(DaysPerYear)
    var s := Bodies(
        sx: 0.0, sy: 0.0, sz: 0.0, svx: 0.0, svy: 0.0, svz: 0.0,
        x: V.FromArray([4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971148509165e+01]),
        y: V.FromArray([-1.16032004402742839e+00, 4.12479856412430479e+00, -1.51111514016986312e+01, -2.59193146099879641e+01]),
        z: V.FromArray([-1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655734e-01, 1.79258772950371181e-01]),
        vx: days * V.FromArray([1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03]),
        vy: days * V.FromArray([7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03]),
        vz: days * V.FromArray([-6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05]),
        mass: V.Splat(SolarMass) * V.FromArray([9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05]),
    )
    s.svx = -(s.vx * s.mass).ReduceSum() / SolarMass
    s.svy = -(s.vy * s.mass).ReduceSum() / SolarMass
    s.svz = -(s.vz * s.mass).ReduceSum() / SolarMass
    before := Energy(&s)
    s = Run(s, n)
    after := Energy(&s)
    try sys.Print("{before}\n{after}\n", (before, after))
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// n-body in C# at its best: the sun apart, the four planets in the lanes of a
// vector, so that ten pairs take three vector steps.

using System;
using System.Runtime.CompilerServices;
using System.Runtime.Intrinsics;
using System.Runtime.Intrinsics.X86;

using Vec = System.Runtime.Intrinsics.Vector256<double>;

struct Bodies {
    public double Sx, Sy, Sz, Svx, Svy, Svz;
    public Vec X, Y, Z, Vx, Vy, Vz, Mass;
}

static class Program {
    const double SolarMass = 4 * 3.141592653589793 * 3.141592653589793;
    const double DaysPerYear = 365.24;
    const double Dt = 0.01;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    static Vec Next(Vec v) => Vector256.Shuffle(v, Vector256.Create(1L, 2, 3, 0));
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    static Vec Back(Vec v) => Vector256.Shuffle(v, Vector256.Create(3L, 0, 1, 2));
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    static Vec Across(Vec v) => Vector256.Shuffle(v, Vector256.Create(2L, 3, 0, 1));

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    static Vec Magnitude(Vec dx, Vec dy, Vec dz) {
        Vec d2 = dx * dx + dy * dy + dz * dz;
        return Vector256.Create(Dt) / (d2 * Vector256.Sqrt(d2));
    }

    static double Energy(in Bodies s) {
        Vec v2 = s.Vx * s.Vx + s.Vy * s.Vy + s.Vz * s.Vz;
        double e = 0.5 * SolarMass * (s.Svx * s.Svx + s.Svy * s.Svy + s.Svz * s.Svz);
        for (int i = 0; i < 4; i++) {
            e += 0.5 * s.Mass[i] * v2[i];
            double dx = s.Sx - s.X[i], dy = s.Sy - s.Y[i], dz = s.Sz - s.Z[i];
            e -= SolarMass * s.Mass[i] / Math.Sqrt(dx * dx + dy * dy + dz * dz);
            for (int j = i + 1; j < 4; j++) {
                dx = s.X[i] - s.X[j]; dy = s.Y[i] - s.Y[j]; dz = s.Z[i] - s.Z[j];
                e -= s.Mass[i] * s.Mass[j] / Math.Sqrt(dx * dx + dy * dy + dz * dz);
            }
        }
        return e;
    }

    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static void Run(ref Bodies s, long steps) {
        double sx = s.Sx, sy = s.Sy, sz = s.Sz, svx = s.Svx, svy = s.Svy, svz = s.Svz;
        Vec x = s.X, y = s.Y, z = s.Z, vx = s.Vx, vy = s.Vy, vz = s.Vz;
        Vec mass = s.Mass, nextMass = Next(mass), acrossMass = Across(mass);
        for (long k = 0; k < steps; k++) {
            // The sun and each planet.
            Vec ax = Vector256.Create(sx) - x, ay = Vector256.Create(sy) - y, az = Vector256.Create(sz) - z;
            Vec a = Magnitude(ax, ay, az), pull = mass * a, push = a * SolarMass;
            svx -= Vector256.Sum(ax * pull);
            svy -= Vector256.Sum(ay * pull);
            svz -= Vector256.Sum(az * pull);
            // Each planet and the next one: one side now, the other turned back.
            Vec bx = x - Next(x), by = y - Next(y), bz = z - Next(z);
            Vec b = Magnitude(bx, by, bz), mine = nextMass * b, theirs = mass * b;
            // Each planet and the one across.
            Vec cx = x - Across(x), cy = y - Across(y), cz = z - Across(z);
            Vec far = acrossMass * Magnitude(cx, cy, cz);
            vx = vx + ax * push - bx * mine + Back(bx * theirs) - cx * far;
            vy = vy + ay * push - by * mine + Back(by * theirs) - cy * far;
            vz = vz + az * push - bz * mine + Back(bz * theirs) - cz * far;
            sx += Dt * svx;
            sy += Dt * svy;
            sz += Dt * svz;
            x += vx * Dt;
            y += vy * Dt;
            z += vz * Dt;
        }
        s.Sx = sx; s.Sy = sy; s.Sz = sz; s.Svx = svx; s.Svy = svy; s.Svz = svz;
        s.X = x; s.Y = y; s.Z = z; s.Vx = vx; s.Vy = vy; s.Vz = vz;
    }

    static void Main(string[] args) {
        long n = args.Length > 0 ? long.Parse(args[0]) : 1000;
        var s = new Bodies {
            X = Vector256.Create(4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971148509165e+01),
            Y = Vector256.Create(-1.16032004402742839e+00, 4.12479856412430479e+00, -1.51111514016986312e+01, -2.59193146099879641e+01),
            Z = Vector256.Create(-1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655734e-01, 1.79258772950371181e-01),
            Vx = DaysPerYear * Vector256.Create(1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03),
            Vy = DaysPerYear * Vector256.Create(7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03),
            Vz = DaysPerYear * Vector256.Create(-6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05),
            Mass = SolarMass * Vector256.Create(9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05),
        };
        s.Svx = -Vector256.Sum(s.Vx * s.Mass) / SolarMass;
        s.Svy = -Vector256.Sum(s.Vy * s.Mass) / SolarMass;
        s.Svz = -Vector256.Sum(s.Vz * s.Mass) / SolarMass;
        Console.WriteLine(Energy(s));
        Run(ref s, n);
        Console.WriteLine(Energy(s));
    }
}

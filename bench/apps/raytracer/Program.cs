// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// raytracer in C#, written as main.dovy is: a vector struct with
// operators, spheres, one scene.

using System;
using System.Collections.Generic;

readonly record struct Vec(double X, double Y, double Z) {
    public static Vec operator +(Vec a, Vec b) => new(a.X + b.X, a.Y + b.Y, a.Z + b.Z);

    public static Vec operator -(Vec a, Vec b) => new(a.X - b.X, a.Y - b.Y, a.Z - b.Z);

    public static Vec operator *(Vec a, double k) => new(a.X * k, a.Y * k, a.Z * k);

    public double Dot(Vec o) => X * o.X + Y * o.Y + Z * o.Z;

    public Vec Unit() => this * (1.0 / Math.Sqrt(Dot(this)));
}

sealed class Sphere(Vec center, double radius, Vec color, double mirror) {
    public Vec Center => center;
    public Vec Color => color;
    public double Mirror => mirror;

    // How far along the ray the sphere is met, or -1.
    public double Hit(Vec origin, Vec dir) {
        Vec oc = origin - center;
        double b = oc.Dot(dir);
        double c = oc.Dot(oc) - radius * radius;
        double disc = b * b - c;
        if (disc < 0.0) return -1.0;
        double root = Math.Sqrt(disc);
        double near = -b - root;
        if (near > 0.000001) return near;
        double far = -b + root;
        return far > 0.000001 ? far : -1.0;
    }
}

sealed class Scene(List<Sphere> spheres, Vec light) {
    public Vec Trace(Vec origin, Vec dir, int depth) {
        double best = -1.0;
        Sphere found = null;
        foreach (Sphere s in spheres) {
            double t = s.Hit(origin, dir);
            if (t > 0.0 && (best < 0.0 || t < best)) {
                best = t;
                found = s;
            }
        }
        if (found == null) return Sky(dir);
        Vec point = origin + dir * best;
        Vec normal = (point - found.Center).Unit();
        double diffuse = normal.Dot(light);
        if (diffuse < 0.0 || Shadowed(point)) diffuse = 0.0;
        Vec own = found.Color * (0.15 + 0.85 * diffuse);
        if (found.Mirror == 0.0 || depth >= 4) return own;
        Vec bounce = dir - normal * (2.0 * dir.Dot(normal));
        return own * (1.0 - found.Mirror) + Trace(point, bounce, depth + 1) * found.Mirror;
    }

    bool Shadowed(Vec point) {
        foreach (Sphere s in spheres) {
            if (s.Hit(point, light) > 0.0) return true;
        }
        return false;
    }

    static Vec Sky(Vec dir) {
        double t = 0.5 * (dir.Y + 1.0);
        return new Vec(1.0, 1.0, 1.0) * (1.0 - t) + new Vec(0.5, 0.7, 1.0) * t;
    }
}

static class Program {
    static Scene MakeScene() {
        var spheres = new List<Sphere> { new(new Vec(0.0, -1000.0, 0.0), 1000.0, new Vec(0.8, 0.8, 0.8), 0.25) };
        long x = 1;
        for (int i = 0; i < 10; i++) {
            x = x * 48271 % 2147483647;
            double red = (double)(x % 100) / 100.0;
            double green = (double)(x / 100 % 100) / 100.0;
            double blue = (double)(x / 10000 % 100) / 100.0;
            double radius = 0.3 + (double)(x / 1000000 % 30) / 100.0;
            var center = new Vec((double)(i % 5) * 1.5 - 3.0, radius, (double)(i / 5) * 2.0 + 1.0);
            double mirror = i % 3 == 0 ? 0.6 : 0.0;
            spheres.Add(new Sphere(center, radius, new Vec(red, green, blue), mirror));
        }
        return new Scene(spheres, new Vec(-0.5, 1.0, -0.6).Unit());
    }

    static double Clamp(double v) => v < 0.0 ? 0.0 : v > 1.0 ? 1.0 : v;

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 100;
        Scene world = MakeScene();
        var eye = new Vec(0.0, 1.5, -5.0);
        double size = n;
        double red = 0.0, green = 0.0, blue = 0.0;
        for (int py = 0; py < n; py++) {
            for (int px = 0; px < n; px++) {
                var color = new Vec(0.0, 0.0, 0.0);
                for (int sub = 0; sub < 4; sub++) {
                    double dx = (px + 0.25 + 0.5 * (sub % 2)) / size - 0.5;
                    double dy = 0.5 - (py + 0.25 + 0.5 * (sub / 2)) / size;
                    color = color + world.Trace(eye, new Vec(dx, dy - 0.1, 1.0).Unit(), 0);
                }
                red += Clamp(color.X * 0.25);
                green += Clamp(color.Y * 0.25);
                blue += Clamp(color.Z * 0.25);
            }
        }
        Console.WriteLine($"{red} {green} {blue}");
    }
}

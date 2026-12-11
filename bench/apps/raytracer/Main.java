// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// raytracer in Java, written as main.dovy is: a vector record, spheres,
// one scene.

import java.util.ArrayList;
import java.util.List;

public class Main {
    record Vec(double x, double y, double z) {
        Vec add(Vec o) {
            return new Vec(x + o.x, y + o.y, z + o.z);
        }

        Vec sub(Vec o) {
            return new Vec(x - o.x, y - o.y, z - o.z);
        }

        Vec mul(double k) {
            return new Vec(x * k, y * k, z * k);
        }

        double dot(Vec o) {
            return x * o.x + y * o.y + z * o.z;
        }

        Vec unit() {
            return mul(1.0 / Math.sqrt(dot(this)));
        }
    }

    record Sphere(Vec center, double radius, Vec color, double mirror) {
        // How far along the ray the sphere is met, or -1.
        double hit(Vec origin, Vec dir) {
            Vec oc = origin.sub(center);
            double b = oc.dot(dir);
            double c = oc.dot(oc) - radius * radius;
            double disc = b * b - c;
            if (disc < 0.0) return -1.0;
            double root = Math.sqrt(disc);
            double near = -b - root;
            if (near > 0.000001) return near;
            double far = -b + root;
            return far > 0.000001 ? far : -1.0;
        }
    }

    record Scene(List<Sphere> spheres, Vec light) {
        Vec trace(Vec origin, Vec dir, int depth) {
            double best = -1.0;
            Sphere found = null;
            for (Sphere s : spheres) {
                double t = s.hit(origin, dir);
                if (t > 0.0 && (best < 0.0 || t < best)) {
                    best = t;
                    found = s;
                }
            }
            if (found == null) return sky(dir);
            Sphere s = found;
            Vec point = origin.add(dir.mul(best));
            Vec normal = point.sub(s.center).unit();
            double diffuse = normal.dot(light);
            if (diffuse < 0.0 || shadowed(point)) diffuse = 0.0;
            Vec own = s.color.mul(0.15 + 0.85 * diffuse);
            if (s.mirror == 0.0 || depth >= 4) return own;
            Vec bounce = dir.sub(normal.mul(2.0 * dir.dot(normal)));
            return own.mul(1.0 - s.mirror).add(trace(point, bounce, depth + 1).mul(s.mirror));
        }

        boolean shadowed(Vec point) {
            for (Sphere s : spheres) {
                if (s.hit(point, light) > 0.0) return true;
            }
            return false;
        }

        Vec sky(Vec dir) {
            double t = 0.5 * (dir.y + 1.0);
            return new Vec(1.0, 1.0, 1.0).mul(1.0 - t).add(new Vec(0.5, 0.7, 1.0).mul(t));
        }
    }

    static Scene scene() {
        List<Sphere> spheres = new ArrayList<>();
        spheres.add(new Sphere(new Vec(0.0, -1000.0, 0.0), 1000.0, new Vec(0.8, 0.8, 0.8), 0.25));
        long x = 1;
        for (int i = 0; i < 10; i++) {
            x = x * 48271 % 2147483647L;
            double red = (double) (x % 100) / 100.0;
            double green = (double) (x / 100 % 100) / 100.0;
            double blue = (double) (x / 10000 % 100) / 100.0;
            double radius = 0.3 + (double) (x / 1000000 % 30) / 100.0;
            Vec center = new Vec((double) (i % 5) * 1.5 - 3.0, radius, (double) (i / 5) * 2.0 + 1.0);
            double mirror = i % 3 == 0 ? 0.6 : 0.0;
            spheres.add(new Sphere(center, radius, new Vec(red, green, blue), mirror));
        }
        return new Scene(spheres, new Vec(-0.5, 1.0, -0.6).unit());
    }

    static double clamp(double v) {
        return v < 0.0 ? 0.0 : v > 1.0 ? 1.0 : v;
    }

    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 100;
        Scene world = scene();
        Vec eye = new Vec(0.0, 1.5, -5.0);
        double size = n;
        double red = 0.0, green = 0.0, blue = 0.0;
        for (int py = 0; py < n; py++) {
            for (int px = 0; px < n; px++) {
                Vec color = new Vec(0.0, 0.0, 0.0);
                for (int sub = 0; sub < 4; sub++) {
                    double dx = (px + 0.25 + 0.5 * (sub % 2)) / size - 0.5;
                    double dy = 0.5 - (py + 0.25 + 0.5 * (sub / 2)) / size;
                    color = color.add(world.trace(eye, new Vec(dx, dy - 0.1, 1.0).unit(), 0));
                }
                red += clamp(color.x * 0.25);
                green += clamp(color.y * 0.25);
                blue += clamp(color.z * 0.25);
            }
        }
        System.out.println(red + " " + green + " " + blue);
    }
}

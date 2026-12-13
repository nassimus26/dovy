// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// raytracer in C, written as main.dovy is: a vector struct passed by
// value, an array of spheres.

#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct { double x, y, z; } Vec;

static Vec vec(double x, double y, double z) { return (Vec){x, y, z}; }
static Vec add(Vec a, Vec b) { return vec(a.x + b.x, a.y + b.y, a.z + b.z); }
static Vec sub(Vec a, Vec b) { return vec(a.x - b.x, a.y - b.y, a.z - b.z); }
static Vec mul(Vec a, double k) { return vec(a.x * k, a.y * k, a.z * k); }
static double dot(Vec a, Vec b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
static Vec unit(Vec a) { return mul(a, 1.0 / sqrt(dot(a, a))); }

typedef struct {
    Vec center;
    double radius;
    Vec color;
    double mirror;
} Sphere;

static Sphere spheres[11];
static int sphere_count;
static Vec light;

// How far along the ray the sphere is met, or -1.
static double hit(const Sphere *s, Vec origin, Vec dir) {
    Vec oc = sub(origin, s->center);
    double b = dot(oc, dir);
    double c = dot(oc, oc) - s->radius * s->radius;
    double disc = b * b - c;
    if (disc < 0.0) return -1.0;
    double root = sqrt(disc);
    double near = -b - root;
    if (near > 0.000001) return near;
    double far = -b + root;
    return far > 0.000001 ? far : -1.0;
}

static int shadowed(Vec point) {
    for (int i = 0; i < sphere_count; i++) {
        if (hit(&spheres[i], point, light) > 0.0) return 1;
    }
    return 0;
}

static Vec sky(Vec dir) {
    double t = 0.5 * (dir.y + 1.0);
    return add(mul(vec(1.0, 1.0, 1.0), 1.0 - t), mul(vec(0.5, 0.7, 1.0), t));
}

static Vec trace(Vec origin, Vec dir, int depth) {
    double best = -1.0;
    const Sphere *found = NULL;
    for (int i = 0; i < sphere_count; i++) {
        double t = hit(&spheres[i], origin, dir);
        if (t > 0.0 && (best < 0.0 || t < best)) {
            best = t;
            found = &spheres[i];
        }
    }
    if (found == NULL) return sky(dir);
    const Sphere *s = found;
    Vec point = add(origin, mul(dir, best));
    Vec normal = unit(sub(point, s->center));
    double diffuse = dot(normal, light);
    if (diffuse < 0.0 || shadowed(point)) diffuse = 0.0;
    Vec own = mul(s->color, 0.15 + 0.85 * diffuse);
    if (s->mirror == 0.0 || depth >= 4) return own;
    Vec bounce = sub(dir, mul(normal, 2.0 * dot(dir, normal)));
    return add(mul(own, 1.0 - s->mirror), mul(trace(point, bounce, depth + 1), s->mirror));
}

static void scene(void) {
    spheres[sphere_count++] = (Sphere){vec(0.0, -1000.0, 0.0), 1000.0, vec(0.8, 0.8, 0.8), 0.25};
    long long x = 1;
    for (int i = 0; i < 10; i++) {
        x = x * 48271 % 2147483647;
        double red = (double)(x % 100) / 100.0;
        double green = (double)(x / 100 % 100) / 100.0;
        double blue = (double)(x / 10000 % 100) / 100.0;
        double radius = 0.3 + (double)(x / 1000000 % 30) / 100.0;
        Vec center = vec((double)(i % 5) * 1.5 - 3.0, radius, (double)(i / 5) * 2.0 + 1.0);
        double mirror = i % 3 == 0 ? 0.6 : 0.0;
        spheres[sphere_count++] = (Sphere){center, radius, vec(red, green, blue), mirror};
    }
    light = unit(vec(-0.5, 1.0, -0.6));
}

static double clamp(double v) { return v < 0.0 ? 0.0 : v > 1.0 ? 1.0 : v; }

int main(int argc, char **argv) {
    int n = argc > 1 ? atoi(argv[1]) : 100;
    scene();
    Vec eye = vec(0.0, 1.5, -5.0);
    double size = (double)n;
    double red = 0.0, green = 0.0, blue = 0.0;
    for (int py = 0; py < n; py++) {
        for (int px = 0; px < n; px++) {
            Vec color = vec(0.0, 0.0, 0.0);
            for (int k = 0; k < 4; k++) {
                double dx = ((double)px + 0.25 + 0.5 * (double)(k % 2)) / size - 0.5;
                double dy = 0.5 - ((double)py + 0.25 + 0.5 * (double)(k / 2)) / size;
                color = add(color, trace(eye, unit(vec(dx, dy - 0.1, 1.0)), 0));
            }
            red += clamp(color.x * 0.25);
            green += clamp(color.y * 0.25);
            blue += clamp(color.z * 0.25);
        }
    }
    printf("%.17g %.17g %.17g\n", red, green, blue);
    return 0;
}

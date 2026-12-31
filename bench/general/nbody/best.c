// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// n-body in C at its best: the four planets are the four lanes of a
// vector, one vector for each coordinate. The ten pairs are the sun with
// each planet, each planet with its neighbour in the ring of four, and each
// with the one across, so a step takes three square roots of four lanes.

#include <immintrin.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#define SOLAR_MASS (4 * 3.141592653589793 * 3.141592653589793)
#define DAYS_PER_YEAR 365.24
#define DT 0.01

typedef double v4 __attribute__((vector_size(32)));

#define NEXT(v) __builtin_shufflevector(v, v, 1, 2, 3, 0)
#define BACK(v) __builtin_shufflevector(v, v, 3, 0, 1, 2)
#define ACROSS(v) __builtin_shufflevector(v, v, 2, 3, 0, 1)

typedef struct { double sx, sy, sz, svx, svy, svz; v4 x, y, z, vx, vy, vz, mass; } planets;

static inline double sum(v4 v) { return v[0] + v[1] + v[2] + v[3]; }

static inline v4 magnitude(v4 dx, v4 dy, v4 dz) {
    v4 d2 = dx * dx + dy * dy + dz * dz;
    return DT / (d2 * (v4)_mm256_sqrt_pd((__m256d)d2));
}

static double energy(const planets *s) {
    v4 v2 = s->vx * s->vx + s->vy * s->vy + s->vz * s->vz;
    double e = 0.5 * SOLAR_MASS * (s->svx * s->svx + s->svy * s->svy + s->svz * s->svz);
    for (int i = 0; i < 4; i++) {
        e += 0.5 * s->mass[i] * v2[i];
        double dx = s->sx - s->x[i], dy = s->sy - s->y[i], dz = s->sz - s->z[i];
        e -= SOLAR_MASS * s->mass[i] / sqrt(dx * dx + dy * dy + dz * dz);
        for (int j = i + 1; j < 4; j++) {
            dx = s->x[i] - s->x[j], dy = s->y[i] - s->y[j], dz = s->z[i] - s->z[j];
            e -= s->mass[i] * s->mass[j] / sqrt(dx * dx + dy * dy + dz * dz);
        }
    }
    return e;
}

static planets run(planets s, long long steps) {
    v4 mass = s.mass, next_mass = NEXT(mass), across_mass = ACROSS(mass);
    for (long long k = 0; k < steps; k++) {
        // The sun and each planet.
        v4 ax = s.sx - s.x, ay = s.sy - s.y, az = s.sz - s.z;
        v4 a = magnitude(ax, ay, az), pull = mass * a, push = SOLAR_MASS * a;
        s.svx -= sum(ax * pull), s.svy -= sum(ay * pull), s.svz -= sum(az * pull);
        // Each planet and the next one: one side now, the other turned back.
        v4 bx = s.x - NEXT(s.x), by = s.y - NEXT(s.y), bz = s.z - NEXT(s.z);
        v4 b = magnitude(bx, by, bz), mine = next_mass * b, theirs = mass * b;
        // Each planet and the one across.
        v4 cx = s.x - ACROSS(s.x), cy = s.y - ACROSS(s.y), cz = s.z - ACROSS(s.z);
        v4 far = across_mass * magnitude(cx, cy, cz);
        v4 tx = bx * theirs, ty = by * theirs, tz = bz * theirs;
        s.vx = s.vx + ax * push - bx * mine + BACK(tx) - cx * far;
        s.vy = s.vy + ay * push - by * mine + BACK(ty) - cy * far;
        s.vz = s.vz + az * push - bz * mine + BACK(tz) - cz * far;
        s.sx += DT * s.svx, s.sy += DT * s.svy, s.sz += DT * s.svz;
        s.x += DT * s.vx, s.y += DT * s.vy, s.z += DT * s.vz;
    }
    return s;
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    planets s = {
        .x = {4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971148509165e+01},
        .y = {-1.16032004402742839e+00, 4.12479856412430479e+00, -1.51111514016986312e+01, -2.59193146099879641e+01},
        .z = {-1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655734e-01, 1.79258772950371181e-01},
        .vx = {1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03},
        .vy = {7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03},
        .vz = {-6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05},
        .mass = {9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05},
    };
    s.vx *= DAYS_PER_YEAR, s.vy *= DAYS_PER_YEAR, s.vz *= DAYS_PER_YEAR, s.mass *= SOLAR_MASS;
    s.svx = -sum(s.vx * s.mass) / SOLAR_MASS;
    s.svy = -sum(s.vy * s.mass) / SOLAR_MASS;
    s.svz = -sum(s.vz * s.mass) / SOLAR_MASS;
    printf("%.17g\n", energy(&s));
    s = run(s, n);
    printf("%.17g\n", energy(&s));
    return 0;
}

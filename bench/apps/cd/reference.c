// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

// CD in C: main.dovy says what it is. Both kinds of tree have a point as
// their key, and what a frame makes is given back at once.

#include <math.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { AIRCRAFT = 500, FRAMES = 200, MOD = 1000000007, NONE = -1 };
#define MAX_X 1000.0
#define MAX_Y 1000.0
#define MAX_Z 10.0
#define RADIUS 1.0
#define VOXEL 2.0

static void *need(void *p) {
    if (!p) exit(1);
    return p;
}

typedef struct { double x, y, z; } Vec3;
typedef struct { double x, y; } Point;
typedef struct { int *p, n, cap; } List;

static Vec3 plus(Vec3 a, Vec3 b) { return (Vec3){a.x + b.x, a.y + b.y, a.z + b.z}; }
static Vec3 minus(Vec3 a, Vec3 b) { return (Vec3){a.x - b.x, a.y - b.y, a.z - b.z}; }
static Vec3 times(Vec3 a, double k) { return (Vec3){a.x * k, a.y * k, a.z * k}; }
static double dot(Vec3 a, Vec3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }

static void add(List *l, int v) {
    if (l->n == l->cap) {
        l->cap = l->cap ? l->cap * 2 : 4;
        l->p = need(realloc(l->p, l->cap * sizeof(int)));
    }
    l->p[l->n++] = v;
}

// A red-black tree. Its nodes are known by the order in which they came.
typedef struct { Point key; int left, right, parent; bool red; } Node;
typedef struct { Node *nodes; int count, cap, root; } Tree;

static void rotate_left(Tree *t, int x) {
    Node *n = t->nodes;
    int y = n[x].right, p = n[x].parent;
    n[x].right = n[y].left;
    if (n[y].left != NONE) n[n[y].left].parent = x;
    n[y].parent = p;
    if (p == NONE) t->root = y;
    else if (n[p].left == x) n[p].left = y;
    else n[p].right = y;
    n[y].left = x;
    n[x].parent = y;
}

static void rotate_right(Tree *t, int x) {
    Node *n = t->nodes;
    int y = n[x].left, p = n[x].parent;
    n[x].left = n[y].right;
    if (n[y].right != NONE) n[n[y].right].parent = x;
    n[y].parent = p;
    if (p == NONE) t->root = y;
    else if (n[p].left == x) n[p].left = y;
    else n[p].right = y;
    n[y].right = x;
    n[x].parent = y;
}

// The node of a key, which is a new one if it is the last.
static int insert(Tree *t, Point key) {
    int parent = NONE, at = t->root;
    bool left = false;
    while (at != NONE) {
        const Node *n = &t->nodes[at];
        if (key.x == n->key.x && key.y == n->key.y) return at;
        parent = at;
        left = key.x < n->key.x || (key.x == n->key.x && key.y < n->key.y);
        at = left ? n->left : n->right;
    }
    if (t->count == t->cap) {
        t->cap = t->cap ? t->cap * 2 : 16;
        t->nodes = need(realloc(t->nodes, t->cap * sizeof(Node)));
    }
    Node *n = t->nodes;
    int made = t->count++, x = made;
    n[x] = (Node){key, NONE, NONE, parent, true};
    if (parent == NONE) t->root = x;
    else if (left) n[parent].left = x;
    else n[parent].right = x;
    while (x != t->root && n[n[x].parent].red) {
        int p = n[x].parent, g = n[p].parent;
        bool on_left = p == n[g].left;
        int uncle = on_left ? n[g].right : n[g].left;
        if (uncle != NONE && n[uncle].red) {
            n[p].red = n[uncle].red = false;
            n[g].red = true;
            x = g;
        } else if (on_left) {
            if (x == n[p].right) { x = p; rotate_left(t, x); }
            n[n[x].parent].red = false;
            n[g].red = true;
            rotate_right(t, g);
        } else {
            if (x == n[p].left) { x = p; rotate_right(t, x); }
            n[n[x].parent].red = false;
            n[g].red = true;
            rotate_left(t, g);
        }
    }
    n[t->root].red = false;
    return made;
}

static void clear(Tree *t) { t->count = 0; t->root = NONE; }

typedef struct { int sign; Vec3 from, to; } Motion;

// The voxels that the motions of a frame go through, and the motions in each.
typedef struct { Tree voxels; List *motions; int cap; Tree seen; } VoxelMap;

// Whether a motion on one axis is near [v, v + VOXEL], and from when to when.
static bool near_on(double v, double from, double speed, double *low, double *high) {
    double r = RADIUS / 2;
    if (speed == 0) return v <= from + r && from - r <= v + VOXEL;
    double a = (v - r - from) / speed, b = (v + VOXEL + r - from) / speed;
    *low = speed < 0 ? b : a;
    *high = speed < 0 ? a : b;
    return *low <= 1 && *high >= 0;
}

static bool in_voxel(Point v, const Motion *m) {
    if (v.x > MAX_X || v.x < 0 || v.y > MAX_Y || v.y < 0) return false;
    double low_x, high_x, low_y, high_y, speed_x = m->to.x - m->from.x, speed_y = m->to.y - m->from.y;
    return near_on(v.x, m->from.x, speed_x, &low_x, &high_x) && near_on(v.y, m->from.y, speed_y, &low_y, &high_y) &&
           (speed_x == 0 || speed_y == 0 || (low_x <= high_y && low_y <= high_x));
}

// Goes from a voxel to those around it, as long as the motion is in them.
static void draw(VoxelMap *map, Point v, const Motion *m, int number) {
    if (!in_voxel(v, m)) return;
    int seen = map->seen.count;
    if (insert(&map->seen, v) != seen) return;
    int at = insert(&map->voxels, v);
    if (at == map->cap) {
        map->motions = need(realloc(map->motions, (at + 1024) * sizeof(List)));
        memset(map->motions + at, 0, 1024 * sizeof(List));
        map->cap += 1024;
    }
    add(&map->motions[at], number);
    static const Point around[8] = {{-VOXEL, 0}, {VOXEL, 0}, {0, -VOXEL}, {0, VOXEL},
                                    {-VOXEL, -VOXEL}, {-VOXEL, VOXEL}, {VOXEL, -VOXEL}, {VOXEL, VOXEL}};
    for (int i = 0; i < 8; i++) draw(map, (Point){v.x + around[i].x, v.y + around[i].y}, m, number);
}

static double voxel_of(double x) {
    double v = VOXEL * (double)(int)(x / VOXEL);
    return x < 0 ? v - VOXEL : v;
}

// Whether two aircraft come within RADIUS of each other in a frame, and
// where.
static bool meet(const Motion *a, const Motion *b, Vec3 *where) {
    Vec3 va = minus(a->to, a->from), vb = minus(b->to, b->from);
    Vec3 apart = minus(a->from, b->from), speed = minus(va, vb);
    double qa = dot(speed, speed);
    if (qa == 0) {
        *where = times(plus(a->from, b->from), 0.5);
        return sqrt(dot(apart, apart)) <= RADIUS;
    }
    double qb = 2 * dot(apart, speed), qc = dot(apart, apart) - RADIUS * RADIUS;
    double d = qb * qb - 4 * qa * qc;
    if (d < 0) return false;
    double v1 = (-qb - sqrt(d)) / (2 * qa), v2 = (-qb + sqrt(d)) / (2 * qa);
    if (v1 > 1 || v2 < 0) return false;
    double v = v1 <= 0 ? 0 : v1;
    Vec3 w = times(plus(plus(a->from, times(va, v)), plus(b->from, times(vb, v))), 0.5);
    *where = w;
    return w.x >= 0 && w.x <= MAX_X && w.y >= 0 && w.y <= MAX_Y && w.z >= 0 && w.z <= MAX_Z;
}

typedef struct { long count, check; double sum; } Found;

static long mix(long check, long n) { return (check * 31 + n) % MOD; }

static void collide(const VoxelMap *map, const Motion *motions, int voxel, Found *found) {
    if (voxel == NONE) return;
    const Node *n = &map->voxels.nodes[voxel];
    collide(map, motions, n->left, found);
    const List *here = &map->motions[voxel];
    for (int i = 0; i < here->n; i++) {
        for (int j = i + 1; j < here->n; j++) {
            const Motion *a = &motions[here->p[i]], *b = &motions[here->p[j]];
            Vec3 w;
            if (!meet(a, b, &w)) continue;
            found->count++;
            found->check = mix(mix(found->check, a->sign), b->sign);
            found->sum += w.x + w.y + w.z;
        }
    }
    collide(map, motions, n->right, found);
}

static void simulate(Found *found) {
    Tree state = {.root = NONE};
    Vec3 *positions = need(malloc(AIRCRAFT * sizeof(Vec3)));
    Motion *motions = need(malloc(AIRCRAFT * sizeof(Motion)));
    VoxelMap map = {.voxels.root = NONE, .seen.root = NONE};
    for (int frame = 0; frame < FRAMES; frame++) {
        double time = frame / 10.0, across[2] = {cos(time) * 2, sin(time) * 2};
        for (int i = 0; i < AIRCRAFT; i++) {
            Vec3 now = {time, across[i % 2] + (i - i % 2) * 3, 10};
            int known = state.count, at = insert(&state, (Point){i, 0});
            motions[i] = (Motion){i, at == known ? now : positions[at], now};
            positions[at] = now;
        }
        for (int i = 0; i < map.voxels.count; i++) map.motions[i].n = 0;
        clear(&map.voxels);
        for (int i = 0; i < AIRCRAFT; i++) {
            clear(&map.seen);
            const Motion *m = &motions[i];
            draw(&map, (Point){voxel_of(m->from.x), voxel_of(m->from.y)}, m, i);
        }
        collide(&map, motions, map.voxels.root, found);
    }
    for (int i = 0; i < map.cap; i++) free(map.motions[i].p);
    free(map.motions);
    free(map.voxels.nodes);
    free(map.seen.nodes);
    free(state.nodes);
    free(positions);
    free(motions);
}

int main(int argc, char **argv) {
    int size = argc > 1 ? atoi(argv[1]) : 1;
    Found found = {0};
    for (int i = 0; i < size; i++) simulate(&found);
    printf("%ld %ld %ld\n", found.count, found.check, (long)(found.sum * 1000));
}

// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

// CD in Java: main.dovy says what it is. Trees, vectors and motions are
// objects that hold references to each other.

import java.util.ArrayList;

final class Main {
    static final int AIRCRAFT = 500, FRAMES = 200;
    static final double MAX_X = 1000, MAX_Y = 1000, MAX_Z = 10, RADIUS = 1, VOXEL = 2;

    record Vec3(double x, double y, double z) {
        Vec3 plus(Vec3 o) { return new Vec3(x + o.x, y + o.y, z + o.z); }
        Vec3 minus(Vec3 o) { return new Vec3(x - o.x, y - o.y, z - o.z); }
        Vec3 times(double k) { return new Vec3(x * k, y * k, z * k); }
        double dot(Vec3 o) { return x * o.x + y * o.y + z * o.z; }
    }

    record CallSign(int number) implements Comparable<CallSign> {
        public int compareTo(CallSign o) { return Integer.compare(number, o.number); }
    }

    record Point(double x, double y) implements Comparable<Point> {
        public int compareTo(Point o) {
            if (x != o.x) return x < o.x ? -1 : 1;
            return y == o.y ? 0 : y < o.y ? -1 : 1;
        }
    }

    record Motion(CallSign sign, Vec3 from, Vec3 to) {}

    static final class Node<K, V> {
        final K key;
        V value;
        Node<K, V> left, right, parent;
        boolean red = true;

        Node(K key, Node<K, V> parent) {
            this.key = key;
            this.parent = parent;
        }
    }

    // A red-black tree.
    static final class Tree<K extends Comparable<K>, V> {
        Node<K, V> root;

        private void replace(Node<K, V> x, Node<K, V> y) {
            var p = x.parent;
            y.parent = p;
            if (p == null) root = y;
            else if (p.left == x) p.left = y;
            else p.right = y;
            x.parent = y;
        }

        private void rotateLeft(Node<K, V> x) {
            var y = x.right;
            x.right = y.left;
            if (y.left != null) y.left.parent = x;
            replace(x, y);
            y.left = x;
        }

        private void rotateRight(Node<K, V> x) {
            var y = x.left;
            x.left = y.right;
            if (y.right != null) y.right.parent = x;
            replace(x, y);
            y.right = x;
        }

        // The node of a key. The value of a new one is null.
        Node<K, V> insert(K key) {
            Node<K, V> parent = null;
            int order = 0;
            for (var at = root; at != null; at = order < 0 ? at.left : at.right) {
                order = key.compareTo(at.key);
                if (order == 0) return at;
                parent = at;
            }
            var made = new Node<K, V>(key, parent);
            if (parent == null) root = made;
            else if (order < 0) parent.left = made;
            else parent.right = made;
            balance(made);
            return made;
        }

        private void balance(Node<K, V> x) {
            while (x != root && x.parent.red) {
                var p = x.parent;
                var g = p.parent;
                boolean onLeft = p == g.left;
                var uncle = onLeft ? g.right : g.left;
                if (uncle != null && uncle.red) {
                    p.red = false;
                    uncle.red = false;
                    g.red = true;
                    x = g;
                    continue;
                }
                if (onLeft) {
                    if (x == p.right) {
                        x = p;
                        rotateLeft(x);
                    }
                } else if (x == p.left) {
                    x = p;
                    rotateRight(x);
                }
                x.parent.red = false;
                g.red = true;
                if (onLeft) rotateRight(g);
                else rotateLeft(g);
            }
            root.red = false;
        }
    }

    // When a motion on one axis is near [v, v + VOXEL], in frames, or null.
    record Span(double low, double high) {
        static final Span ALWAYS = new Span(Double.NEGATIVE_INFINITY, Double.POSITIVE_INFINITY);

        static Span on(double v, double from, double speed) {
            double r = RADIUS / 2;
            if (speed == 0) return v <= from + r && from - r <= v + VOXEL ? ALWAYS : null;
            double a = (v - r - from) / speed, b = (v + VOXEL + r - from) / speed;
            double low = speed < 0 ? b : a, high = speed < 0 ? a : b;
            return low <= 1 && high >= 0 ? new Span(low, high) : null;
        }
    }

    static boolean inVoxel(Point v, Motion m) {
        if (v.x > MAX_X || v.x < 0 || v.y > MAX_Y || v.y < 0) return false;
        var x = Span.on(v.x, m.from.x, m.to.x - m.from.x);
        if (x == null) return false;
        var y = Span.on(v.y, m.from.y, m.to.y - m.from.y);
        return y != null && x.low <= y.high && y.low <= x.high;
    }

    static double voxelOf(double x) {
        double v = VOXEL * (int) (x / VOXEL);
        return x < 0 ? v - VOXEL : v;
    }

    // Goes from a voxel to those around it, as long as the motion is in them.
    static void draw(Tree<Point, ArrayList<Motion>> voxels, Tree<Point, Boolean> seen, Point v, Motion m) {
        if (!inVoxel(v, m)) return;
        var mark = seen.insert(v);
        if (mark.value != null) return;
        mark.value = true;
        var node = voxels.insert(v);
        if (node.value == null) node.value = new ArrayList<>(4);
        node.value.add(m);
        draw(voxels, seen, new Point(v.x - VOXEL, v.y), m);
        draw(voxels, seen, new Point(v.x + VOXEL, v.y), m);
        draw(voxels, seen, new Point(v.x, v.y - VOXEL), m);
        draw(voxels, seen, new Point(v.x, v.y + VOXEL), m);
        draw(voxels, seen, new Point(v.x - VOXEL, v.y - VOXEL), m);
        draw(voxels, seen, new Point(v.x - VOXEL, v.y + VOXEL), m);
        draw(voxels, seen, new Point(v.x + VOXEL, v.y - VOXEL), m);
        draw(voxels, seen, new Point(v.x + VOXEL, v.y + VOXEL), m);
    }

    // Where two aircraft come within RADIUS of each other in a frame, or null.
    static Vec3 meeting(Motion a, Motion b) {
        Vec3 va = a.to.minus(a.from), vb = b.to.minus(b.from);
        Vec3 apart = a.from.minus(b.from), speed = va.minus(vb);
        double qa = speed.dot(speed);
        if (qa == 0) return Math.sqrt(apart.dot(apart)) <= RADIUS ? a.from.plus(b.from).times(0.5) : null;
        double qb = 2 * apart.dot(speed), qc = apart.dot(apart) - RADIUS * RADIUS;
        double d = qb * qb - 4 * qa * qc;
        if (d < 0) return null;
        double v1 = (-qb - Math.sqrt(d)) / (2 * qa), v2 = (-qb + Math.sqrt(d)) / (2 * qa);
        if (v1 > 1 || v2 < 0) return null;
        double v = v1 <= 0 ? 0 : v1;
        var w = a.from.plus(va.times(v)).plus(b.from.plus(vb.times(v))).times(0.5);
        return w.x >= 0 && w.x <= MAX_X && w.y >= 0 && w.y <= MAX_Y && w.z >= 0 && w.z <= MAX_Z ? w : null;
    }

    static long mix(long check, int n) { return (check * 31 + n) % 1000000007; }

    long count = 0, check = 0;
    double sum = 0;

    // The meetings of a voxel, after those of the voxels before it.
    void collide(Node<Point, ArrayList<Motion>> node) {
        if (node == null) return;
        collide(node.left);
        var here = node.value;
        for (int i = 0; i < here.size(); i++) {
            for (int j = i + 1; j < here.size(); j++) {
                Motion a = here.get(i), b = here.get(j);
                var w = meeting(a, b);
                if (w == null) continue;
                count++;
                check = mix(mix(check, a.sign.number), b.sign.number);
                sum += w.x + w.y + w.z;
            }
        }
        collide(node.right);
    }

    void simulate() {
        var signs = new CallSign[AIRCRAFT];
        for (int i = 0; i < AIRCRAFT; i++) signs[i] = new CallSign(i);
        var state = new Tree<CallSign, Vec3>();
        for (int frame = 0; frame < FRAMES; frame++) {
            double time = frame / 10.0, even = Math.cos(time) * 2, odd = Math.sin(time) * 2;
            var motions = new ArrayList<Motion>(AIRCRAFT);
            for (int i = 0; i < AIRCRAFT; i++) {
                var now = new Vec3(time, (i % 2 == 0 ? even : odd) + (i - i % 2) * 3, 10);
                var node = state.insert(signs[i]);
                motions.add(new Motion(signs[i], node.value == null ? now : node.value, now));
                node.value = now;
            }
            var voxels = new Tree<Point, ArrayList<Motion>>();
            for (var m : motions) draw(voxels, new Tree<>(), new Point(voxelOf(m.from.x), voxelOf(m.from.y)), m);
            collide(voxels.root);
        }
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1;
        var found = new Main();
        for (int i = 0; i < size; i++) found.simulate();
        System.out.println(found.count + " " + found.check + " " + (long) (found.sum * 1000));
    }
}

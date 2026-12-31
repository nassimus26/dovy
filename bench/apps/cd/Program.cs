// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
// Copyright (c) 2026 Nassim MOUALEK (the changes that README.md lists)
// SPDX-License-Identifier: BSD-3-Clause (see LICENSE beside this file)

// CD in C#: main.dovy says what it is. Vectors and keys are values, and the
// nodes of a tree hold references to each other.

#nullable enable

using System;
using System.Collections.Generic;

int size = args.Length > 0 ? int.Parse(args[0]) : 1;
var found = new Radar();
for (int i = 0; i < size; i++) found.Simulate();
Console.WriteLine($"{found.Count} {found.Check} {(long)(found.Sum * 1000)}");

readonly struct Vec3(double x, double y, double z)
{
    public readonly double X = x, Y = y, Z = z;
    public static Vec3 operator +(Vec3 a, Vec3 b) => new(a.X + b.X, a.Y + b.Y, a.Z + b.Z);
    public static Vec3 operator -(Vec3 a, Vec3 b) => new(a.X - b.X, a.Y - b.Y, a.Z - b.Z);
    public static Vec3 operator *(Vec3 a, double k) => new(a.X * k, a.Y * k, a.Z * k);
    public double Dot(Vec3 o) => X * o.X + Y * o.Y + Z * o.Z;
}

readonly struct Point(double x, double y) : IComparable<Point>
{
    public readonly double X = x, Y = y;
    public int CompareTo(Point o) => X != o.X ? (X < o.X ? -1 : 1) : Y == o.Y ? 0 : Y < o.Y ? -1 : 1;
}

sealed class Motion(int sign, Vec3 from, Vec3 to)
{
    public readonly int Sign = sign;
    public readonly Vec3 From = from, To = to;
}

sealed class Node<K, V>(K key, Node<K, V>? parent)
{
    public readonly K Key = key;
    public V? Value;
    public bool Red = true, HasValue;
    public Node<K, V>? Left, Right, Parent = parent;
}

// A red-black tree.
sealed class Tree<K, V> where K : struct, IComparable<K>
{
    public Node<K, V>? Root;

    void Replace(Node<K, V> x, Node<K, V> y)
    {
        var p = x.Parent;
        y.Parent = p;
        if (p == null) Root = y;
        else if (p.Left == x) p.Left = y;
        else p.Right = y;
        x.Parent = y;
    }

    void RotateLeft(Node<K, V> x)
    {
        var y = x.Right!;
        x.Right = y.Left;
        if (y.Left != null) y.Left.Parent = x;
        Replace(x, y);
        y.Left = x;
    }

    void RotateRight(Node<K, V> x)
    {
        var y = x.Left!;
        x.Left = y.Right;
        if (y.Right != null) y.Right.Parent = x;
        Replace(x, y);
        y.Right = x;
    }

    // The node of a key. A new one has no value.
    public Node<K, V> Insert(K key)
    {
        Node<K, V>? parent = null;
        int order = 0;
        for (var at = Root; at != null; at = order < 0 ? at.Left : at.Right)
        {
            order = key.CompareTo(at.Key);
            if (order == 0) return at;
            parent = at;
        }
        var made = new Node<K, V>(key, parent);
        if (parent == null) Root = made;
        else if (order < 0) parent.Left = made;
        else parent.Right = made;
        Balance(made);
        return made;
    }

    void Balance(Node<K, V> x)
    {
        while (x != Root && x.Parent!.Red)
        {
            var p = x.Parent;
            var g = p.Parent!;
            bool onLeft = p == g.Left;
            var uncle = onLeft ? g.Right : g.Left;
            if (uncle != null && uncle.Red)
            {
                p.Red = false;
                uncle.Red = false;
                g.Red = true;
                x = g;
                continue;
            }
            if (onLeft)
            {
                if (x == p.Right)
                {
                    x = p;
                    RotateLeft(x);
                }
            }
            else if (x == p.Left)
            {
                x = p;
                RotateRight(x);
            }
            x.Parent!.Red = false;
            g.Red = true;
            if (onLeft) RotateRight(g);
            else RotateLeft(g);
        }
        Root!.Red = false;
    }
}

sealed class Radar
{
    const int Aircraft = 500, Frames = 200;
    const double MaxX = 1000, MaxY = 1000, MaxZ = 10, Radius = 1, Voxel = 2;

    public long Count, Check;
    public double Sum;

    // When a motion on one axis is near [v, v + Voxel], in frames.
    static bool Near(double v, double from, double speed, out double low, out double high)
    {
        const double r = Radius / 2;
        (low, high) = (double.NegativeInfinity, double.PositiveInfinity);
        if (speed == 0) return v <= from + r && from - r <= v + Voxel;
        (low, high) = ((v - r - from) / speed, (v + Voxel + r - from) / speed);
        if (speed < 0) (low, high) = (high, low);
        return low <= 1 && high >= 0;
    }

    static bool InVoxel(Point v, Motion m)
    {
        if (v.X > MaxX || v.X < 0 || v.Y > MaxY || v.Y < 0) return false;
        return Near(v.X, m.From.X, m.To.X - m.From.X, out double lowX, out double highX)
            && Near(v.Y, m.From.Y, m.To.Y - m.From.Y, out double lowY, out double highY)
            && lowX <= highY && lowY <= highX;
    }

    static double VoxelOf(double x)
    {
        double v = Voxel * Math.Truncate(x / Voxel);
        return x < 0 ? v - Voxel : v;
    }

    // Goes from a voxel to those around it, as long as the motion is in them.
    static void Draw(Tree<Point, List<Motion>> voxels, Tree<Point, bool> seen, Point v, Motion m)
    {
        if (!InVoxel(v, m)) return;
        var mark = seen.Insert(v);
        if (mark.Value) return;
        mark.Value = true;
        (voxels.Insert(v).Value ??= new(4)).Add(m);
        Draw(voxels, seen, new(v.X - Voxel, v.Y), m);
        Draw(voxels, seen, new(v.X + Voxel, v.Y), m);
        Draw(voxels, seen, new(v.X, v.Y - Voxel), m);
        Draw(voxels, seen, new(v.X, v.Y + Voxel), m);
        Draw(voxels, seen, new(v.X - Voxel, v.Y - Voxel), m);
        Draw(voxels, seen, new(v.X - Voxel, v.Y + Voxel), m);
        Draw(voxels, seen, new(v.X + Voxel, v.Y - Voxel), m);
        Draw(voxels, seen, new(v.X + Voxel, v.Y + Voxel), m);
    }

    // Whether two aircraft come within Radius of each other in a frame, and
    // where.
    static bool Meet(Motion a, Motion b, out Vec3 where)
    {
        Vec3 va = a.To - a.From, vb = b.To - b.From, apart = a.From - b.From, speed = va - vb;
        double qa = speed.Dot(speed);
        where = (a.From + b.From) * 0.5;
        if (qa == 0) return Math.Sqrt(apart.Dot(apart)) <= Radius;
        double qb = 2 * apart.Dot(speed), qc = apart.Dot(apart) - Radius * Radius;
        double d = qb * qb - 4 * qa * qc;
        if (d < 0) return false;
        double v1 = (-qb - Math.Sqrt(d)) / (2 * qa), v2 = (-qb + Math.Sqrt(d)) / (2 * qa);
        if (v1 > 1 || v2 < 0) return false;
        double v = v1 <= 0 ? 0 : v1;
        var w = where = ((a.From + va * v) + (b.From + vb * v)) * 0.5;
        return w.X >= 0 && w.X <= MaxX && w.Y >= 0 && w.Y <= MaxY && w.Z >= 0 && w.Z <= MaxZ;
    }

    static long Mix(long check, int n) => (check * 31 + n) % 1000000007;

    // The meetings of a voxel, after those of the voxels before it.
    void Collide(Node<Point, List<Motion>>? node)
    {
        if (node == null) return;
        Collide(node.Left);
        var here = node.Value!;
        for (int i = 0; i < here.Count; i++)
        {
            for (int j = i + 1; j < here.Count; j++)
            {
                Motion a = here[i], b = here[j];
                if (!Meet(a, b, out var w)) continue;
                Count++;
                Check = Mix(Mix(Check, a.Sign), b.Sign);
                Sum += w.X + w.Y + w.Z;
            }
        }
        Collide(node.Right);
    }

    public void Simulate()
    {
        var state = new Tree<int, Vec3>();
        for (int frame = 0; frame < Frames; frame++)
        {
            double time = frame / 10.0, even = Math.Cos(time) * 2, odd = Math.Sin(time) * 2;
            var motions = new List<Motion>(Aircraft);
            for (int i = 0; i < Aircraft; i++)
            {
                var now = new Vec3(time, (i % 2 == 0 ? even : odd) + (i - i % 2) * 3, 10);
                var node = state.Insert(i);
                motions.Add(new Motion(i, node.HasValue ? node.Value : now, now));
                node.Value = now;
                node.HasValue = true;
            }
            var voxels = new Tree<Point, List<Motion>>();
            foreach (var m in motions) Draw(voxels, new(), new(VoxelOf(m.From.X), VoxelOf(m.From.Y)), m);
            Collide(voxels.Root);
        }
    }
}

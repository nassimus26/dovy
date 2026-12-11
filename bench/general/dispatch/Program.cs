// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in C#, written as main.dovy is: an interface.

using System;
using System.Collections.Generic;

interface IShape { double Area(); }
sealed class Circle(double r) : IShape { public double Area() => 3.141592653589793 * r * r; }
sealed class Square(double side) : IShape { public double Area() => side * side; }
sealed class Rect(double w, double h) : IShape { public double Area() => w * h; }

static class Program {
    static double Total(List<IShape> shapes) {
        double sum = 0;
        foreach (IShape s in shapes) sum += s.Area();
        return sum;
    }

    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        long x = 1;
        var shapes = new List<IShape>();
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            double d = (double)(x % 100) / 10.0;
            shapes.Add((int)(x % 3) switch {
                0 => new Circle(d),
                1 => new Square(d),
                _ => new Rect(d, d / 2.0),
            });
        }
        double sum = 0;
        for (int k = 0; k < 10; k++) sum += Total(shapes);
        Console.WriteLine(sum);
    }
}

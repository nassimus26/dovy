// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in C# at its best: a struct with its kind beside its numbers, the
// shapes themselves in one array, and a switch.

using System;

enum Kind { Circle, Square, Rect }

readonly struct Shape(Kind kind, double a, double b) {
    readonly Kind kind = kind;
    readonly double a = a, b = b;

    public double Area() => kind switch {
        Kind.Circle => 3.141592653589793 * a * a,
        Kind.Square => a * a,
        _ => a * b,
    };
}

static class Program {
    static double Total(Shape[] shapes) {
        double sum = 0;
        foreach (ref readonly Shape s in shapes.AsSpan()) sum += s.Area();
        return sum;
    }

    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        long x = 1;
        var shapes = new Shape[size];
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            double d = (double)(x % 100) / 10.0;
            shapes[i] = new Shape((Kind)(x % 3), d, d / 2.0);
        }
        double sum = 0;
        for (int k = 0; k < 10; k++) sum += Total(shapes);
        Console.WriteLine(sum);
    }
}

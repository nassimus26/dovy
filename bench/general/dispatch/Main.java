// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in Java, written as main.dovy is: an interface.

import java.util.ArrayList;
import java.util.List;

public class Main {
    interface Shape { double area(); }
    record Circle(double r) implements Shape { public double area() { return 3.141592653589793 * r * r; } }
    record Square(double side) implements Shape { public double area() { return side * side; } }
    record Rect(double w, double h) implements Shape { public double area() { return w * h; } }

    static double total(List<Shape> shapes) {
        double sum = 0;
        for (Shape s : shapes) sum += s.area();
        return sum;
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        long x = 1;
        List<Shape> shapes = new ArrayList<>();
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            double d = (double) (x % 100) / 10.0;
            shapes.add(switch ((int) (x % 3)) {
                case 0 -> new Circle(d);
                case 1 -> new Square(d);
                default -> new Rect(d, d / 2.0);
            });
        }
        double sum = 0;
        for (int k = 0; k < 10; k++) sum += total(shapes);
        System.out.println(sum);
    }
}

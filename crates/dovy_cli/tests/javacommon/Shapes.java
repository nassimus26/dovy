package org.shapes;

import java.util.*;
import java.util.function.*;

public class Shapes {
    public static final int LIMIT = 100;
    public static final String NAME = "shapes";
    public static int made;
    public String label = "none";

    public enum Color { RED, GREEN, BLUE; public Color next() { return values()[(ordinal() + 1) % 3]; } }

    public interface Shape { double area(); default String describe() { return getClass().getSimpleName() + " " + area(); } }

    public interface Listener { void started(String name); boolean finished(int count, List<String> names) throws Exception; }

    public static class Circle implements Shape {
        final double r;
        public Circle(double r) { this.r = r; made++; }
        public double area() { return 3 * r * r; }
        public double getRadius() { return r; }
        public Circle scaled(double by) { return new Circle(r * by); }
    }

    public static class Ring extends Circle {
        final double inner;
        public Ring(double r, double inner) { super(r); this.inner = inner; }
        @Override public double area() { return super.area() - 3 * inner * inner; }
        @Override public Ring scaled(double by) { return new Ring(r * by, inner * by); }
        public double getInner() { return inner; }
    }

    public static class Log implements AutoCloseable {
        public static int closed;
        final StringBuilder b = new StringBuilder();
        public Log append(String s) { b.append(s); return this; }
        public Log append(int n) { b.append(n); return this; }
        public Log append(Object o) { b.append("<").append(o).append(">"); return this; }
        public String text() { return b.toString(); }
        public void close() { closed++; }
    }

    public static double total(List<Shape> all) { double t = 0; for (Shape s : all) t += s.area(); return t; }
    public static List<Shape> some() { return List.of(new Circle(1), new Ring(2, 1)); }
    public static Map<String, Integer> counts(String... words) { Map<String, Integer> m = new TreeMap<>(); for (String w : words) m.merge(w, 1, Integer::sum); return m; }
    public static int parse(String s) throws java.io.IOException { if (s == null) throw new java.io.IOException("no text"); return Integer.parseInt(s); }
    public static String find(String key) { return key.equals("a") ? "found" : null; }
    public static Optional<String> maybe(boolean b) { return b ? Optional.of("yes") : Optional.empty(); }
    public static List<Integer> map(List<Integer> xs, Function<Integer, Integer> f) { return xs.stream().map(f).toList(); }
    public static boolean run(Listener l) throws Exception { l.started("one"); return l.finished(2, List.of("x", "y")); }
    public static byte[] reversed(byte[] b) { byte[] r = new byte[b.length]; for (int i = 0; i < b.length; i++) r[i] = b[b.length - 1 - i]; return r; }
    public static int[][] grid(int n) { int[][] g = new int[n][n]; for (int i = 0; i < n; i++) g[i][i] = i + 1; return g; }
    public static Object any(Object o) { return o; }
    public static String kind(Object o) { return o == null ? "null" : o.getClass().getSimpleName(); }
    public static Integer boxed(Integer n) { return n == null ? -1 : n + 1; }
    public static char upper(char c) { return Character.toUpperCase(c); }
    public static Color[] colors() { return Color.values(); }
    public static int depth(int n) { return n == 0 ? 0 : 1 + depth(n - 1); }
    public static int forever() { return 1 + forever(); }
    public static String size(java.io.File f) { return f.getName(); }
    public static Future<Integer> later(Supplier<Integer> s) { return null; }
    public interface Future<T> { T get() throws java.util.concurrent.ExecutionException; }
    public static int onThread(IntUnaryOperator f) throws InterruptedException { int[] r = new int[1]; Thread t = new Thread(() -> r[0] = f.applyAsInt(20)); t.start(); t.join(); return r[0]; }
    public static int nulls(int[] a) { int[] b = null; return b.length; }
}

// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// interpreter in Java, written as main.dovy is: interfaces and classes for
// the tree's nodes, an array of slots for the variables.

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;

public class Main {
    interface Expr {
        long eval(long[] env);
    }

    interface Stmt {
        void run(long[] env);
    }

    record Num(long value) implements Expr {
        public long eval(long[] env) {
            return value;
        }
    }

    record Var(int slot) implements Expr {
        public long eval(long[] env) {
            return env[slot];
        }
    }

    record Bin(char op, Expr left, Expr right) implements Expr {
        public long eval(long[] env) {
            long a = left.eval(env), b = right.eval(env);
            return switch (op) {
                case '+' -> a + b;
                case '*' -> a * b;
                case '/' -> a / b;
                case '%' -> a % b;
                case '<' -> a < b ? 1 : 0;
                default -> a == b ? 1 : 0;
            };
        }
    }

    record Assign(int slot, Expr value) implements Stmt {
        public void run(long[] env) {
            env[slot] = value.eval(env);
        }
    }

    record If(Expr test, List<Stmt> yes, List<Stmt> otherwise) implements Stmt {
        public void run(long[] env) {
            if (test.eval(env) != 0) {
                for (Stmt s : yes) s.run(env);
            } else {
                for (Stmt s : otherwise) s.run(env);
            }
        }
    }

    record While(Expr test, List<Stmt> body) implements Stmt {
        public void run(long[] env) {
            while (test.eval(env) != 0) {
                for (Stmt s : body) s.run(env);
            }
        }
    }

    // A token: a number (kind 0), a name (1), a symbol (2) or the end (3).
    record Token(int kind, String text, long value) {}

    static boolean digit(char c) {
        return c >= '0' && c <= '9';
    }

    static boolean letter(char c) {
        return c >= 'a' && c <= 'z';
    }

    static List<Token> tokens(String source) {
        List<Token> out = new ArrayList<>();
        int i = 0, n = source.length();
        while (i < n) {
            char c = source.charAt(i);
            if (c == ' ' || c == '\n') {
                i++;
            } else if (digit(c)) {
                long value = 0;
                while (i < n && digit(source.charAt(i))) {
                    value = value * 10 + (source.charAt(i) - '0');
                    i++;
                }
                out.add(new Token(0, "", value));
            } else if (letter(c)) {
                int start = i;
                while (i < n && (letter(source.charAt(i)) || digit(source.charAt(i)))) i++;
                out.add(new Token(1, source.substring(start, i), 0));
            } else if (c == '=' && i + 1 < n && source.charAt(i + 1) == '=') {
                out.add(new Token(2, "==", 0));
                i += 2;
            } else {
                out.add(new Token(2, String.valueOf(c), 0));
                i++;
            }
        }
        out.add(new Token(3, "", 0));
        return out;
    }

    static class Parser {
        final List<Token> tokens;
        int at = 0;
        final HashMap<String, Integer> names = new HashMap<>();

        Parser(List<Token> tokens) {
            this.tokens = tokens;
        }

        int slot(String name) {
            Integer known = names.get(name);
            if (known != null) return known;
            int made = names.size();
            names.put(name, made);
            return made;
        }

        boolean symbol(String text) {
            Token t = tokens.get(at);
            return t.kind == 2 && t.text.equals(text);
        }

        void skip(String text) {
            if (!symbol(text)) throw new IllegalStateException("expected " + text);
            at++;
        }

        Expr primary() {
            Token t = tokens.get(at++);
            if (t.kind == 0) return new Num(t.value);
            if (t.kind == 1) return new Var(slot(t.text));
            Expr inner = comparison();
            skip(")");
            return inner;
        }

        Expr product() {
            Expr left = primary();
            while (symbol("*") || symbol("/") || symbol("%")) {
                char op = tokens.get(at++).text.charAt(0);
                left = new Bin(op, left, primary());
            }
            return left;
        }

        Expr sum() {
            Expr left = product();
            while (symbol("+")) {
                at++;
                left = new Bin('+', left, product());
            }
            return left;
        }

        Expr comparison() {
            Expr left = sum();
            if (symbol("<")) {
                at++;
                return new Bin('<', left, sum());
            }
            if (symbol("==")) {
                at++;
                return new Bin('=', left, sum());
            }
            return left;
        }

        List<Stmt> block() {
            skip("{");
            List<Stmt> out = new ArrayList<>();
            while (!symbol("}")) out.add(statement());
            skip("}");
            return out;
        }

        Stmt statement() {
            Token t = tokens.get(at++);
            if (t.text.equals("while")) {
                Expr test = comparison();
                return new While(test, block());
            }
            if (t.text.equals("if")) {
                Expr test = comparison();
                List<Stmt> yes = block();
                List<Stmt> otherwise = new ArrayList<>();
                if (tokens.get(at).kind == 1 && tokens.get(at).text.equals("else")) {
                    at++;
                    otherwise = block();
                }
                return new If(test, yes, otherwise);
            }
            int target = slot(t.text);
            skip("=");
            Expr value = comparison();
            skip(";");
            return new Assign(target, value);
        }

        List<Stmt> program() {
            List<Stmt> out = new ArrayList<>();
            while (tokens.get(at).kind != 3) out.add(statement());
            return out;
        }
    }

    static String source(long size) {
        StringBuilder text = new StringBuilder();
        for (int v = 0; v < 16; v++) text.append("v" + v + " = " + (v + 1) + ";\n");
        text.append("n = 0;\nwhile n < " + size + " {\n");
        long x = 1;
        for (int i = 0; i < 120; i++) {
            x = x * 48271 % 2147483647L;
            long a = x % 16, b = x / 16 % 16, c = x / 256 % 16, k = x / 4096 % 97 + 2;
            switch ((int) (x / 1048576 % 4)) {
                case 0 -> text.append("v" + a + " = (v" + b + " * " + k + " + v" + c + ") % 9973;\n");
                case 1 -> {
                    String test = k % 2 == 0 ? "<" : "==";
                    text.append("if v" + b + " " + test + " v" + c + " { v" + a + " = (v" + a + " + " + k + ") % 9973; } else { v" + a + " = (v" + a + " * 3 + v" + b + ") % 9973; }\n");
                }
                case 2 -> text.append("v" + a + " = (v" + b + " + v" + c + " * v" + c + " + " + k + ") % 9973;\n");
                default -> text.append("t = 0; while t < " + (k % 5 + 1) + " { t = t + 1; v" + a + " = (v" + a + " + v" + b + " / (t + 1) + t) % 9973; }\n");
            }
        }
        text.append("n = n + 1;\n}\n");
        return text.toString();
    }

    public static void main(String[] args) {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        List<Token> all = tokens(source(size));
        Parser parser = new Parser(all);
        List<Stmt> program = parser.program();
        long[] env = new long[parser.names.size()];
        for (Stmt s : program) s.run(env);
        long sum = 0;
        for (int v = 0; v < 16; v++) sum = (sum * 31 + env[parser.names.get("v" + v)]) % 1000000007;
        System.out.println(all.size() + " " + sum);
    }
}

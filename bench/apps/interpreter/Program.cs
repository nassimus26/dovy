// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// interpreter in C#, written as main.dovy is: interfaces and classes for
// the tree's nodes, an array of slots for the variables.

using System;
using System.Collections.Generic;
using System.Text;

interface IExpr {
    long Eval(long[] env);
}

interface IStmt {
    void Run(long[] env);
}

sealed class Num(long value) : IExpr {
    public long Eval(long[] env) => value;
}

sealed class Var(int slot) : IExpr {
    public long Eval(long[] env) => env[slot];
}

sealed class Bin(char op, IExpr left, IExpr right) : IExpr {
    public long Eval(long[] env) {
        long a = left.Eval(env), b = right.Eval(env);
        return op switch {
            '+' => a + b,
            '*' => a * b,
            '/' => a / b,
            '%' => a % b,
            '<' => a < b ? 1 : 0,
            _ => a == b ? 1 : 0,
        };
    }
}

sealed class Assign(int slot, IExpr value) : IStmt {
    public void Run(long[] env) {
        env[slot] = value.Eval(env);
    }
}

sealed class If(IExpr test, List<IStmt> yes, List<IStmt> otherwise) : IStmt {
    public void Run(long[] env) {
        if (test.Eval(env) != 0) {
            foreach (IStmt s in yes) s.Run(env);
        } else {
            foreach (IStmt s in otherwise) s.Run(env);
        }
    }
}

sealed class While(IExpr test, List<IStmt> body) : IStmt {
    public void Run(long[] env) {
        while (test.Eval(env) != 0) {
            foreach (IStmt s in body) s.Run(env);
        }
    }
}

// A token: a number (kind 0), a name (1), a symbol (2) or the end (3).
record Token(int Kind, string Text, long Value);

sealed class Parser(List<Token> tokens) {
    int at = 0;
    public readonly Dictionary<string, int> Names = new();

    int Slot(string name) {
        if (Names.TryGetValue(name, out int known)) return known;
        int made = Names.Count;
        Names[name] = made;
        return made;
    }

    bool Symbol(string text) => tokens[at].Kind == 2 && tokens[at].Text == text;

    void Skip(string text) {
        if (!Symbol(text)) throw new InvalidOperationException("expected " + text);
        at++;
    }

    IExpr Primary() {
        Token t = tokens[at++];
        if (t.Kind == 0) return new Num(t.Value);
        if (t.Kind == 1) return new Var(Slot(t.Text));
        IExpr inner = Comparison();
        Skip(")");
        return inner;
    }

    IExpr Product() {
        IExpr left = Primary();
        while (Symbol("*") || Symbol("/") || Symbol("%")) {
            char op = tokens[at++].Text[0];
            left = new Bin(op, left, Primary());
        }
        return left;
    }

    IExpr Sum() {
        IExpr left = Product();
        while (Symbol("+")) {
            at++;
            left = new Bin('+', left, Product());
        }
        return left;
    }

    IExpr Comparison() {
        IExpr left = Sum();
        if (Symbol("<")) {
            at++;
            return new Bin('<', left, Sum());
        }
        if (Symbol("==")) {
            at++;
            return new Bin('=', left, Sum());
        }
        return left;
    }

    List<IStmt> Block() {
        Skip("{");
        var result = new List<IStmt>();
        while (!Symbol("}")) result.Add(Statement());
        Skip("}");
        return result;
    }

    IStmt Statement() {
        Token t = tokens[at++];
        if (t.Text == "while") {
            IExpr test = Comparison();
            return new While(test, Block());
        }
        if (t.Text == "if") {
            IExpr test = Comparison();
            List<IStmt> yes = Block();
            var otherwise = new List<IStmt>();
            if (tokens[at].Kind == 1 && tokens[at].Text == "else") {
                at++;
                otherwise = Block();
            }
            return new If(test, yes, otherwise);
        }
        int target = Slot(t.Text);
        Skip("=");
        IExpr value = Comparison();
        Skip(";");
        return new Assign(target, value);
    }

    public List<IStmt> Program() {
        var result = new List<IStmt>();
        while (tokens[at].Kind != 3) result.Add(Statement());
        return result;
    }
}

static class Program {
    static bool Digit(char c) => c >= '0' && c <= '9';

    static bool Letter(char c) => c >= 'a' && c <= 'z';

    static List<Token> Tokens(string source) {
        var result = new List<Token>();
        int i = 0, n = source.Length;
        while (i < n) {
            char c = source[i];
            if (c == ' ' || c == '\n') {
                i++;
            } else if (Digit(c)) {
                long value = 0;
                while (i < n && Digit(source[i])) {
                    value = value * 10 + (source[i] - '0');
                    i++;
                }
                result.Add(new Token(0, "", value));
            } else if (Letter(c)) {
                int start = i;
                while (i < n && (Letter(source[i]) || Digit(source[i]))) i++;
                result.Add(new Token(1, source.Substring(start, i - start), 0));
            } else if (c == '=' && i + 1 < n && source[i + 1] == '=') {
                result.Add(new Token(2, "==", 0));
                i += 2;
            } else {
                result.Add(new Token(2, c.ToString(), 0));
                i++;
            }
        }
        result.Add(new Token(3, "", 0));
        return result;
    }

    static string Source(long size) {
        var text = new StringBuilder();
        for (int v = 0; v < 16; v++) text.Append($"v{v} = {v + 1};\n");
        text.Append($"n = 0;\nwhile n < {size} {{\n");
        long x = 1;
        for (int i = 0; i < 120; i++) {
            x = x * 48271 % 2147483647;
            long a = x % 16, b = x / 16 % 16, c = x / 256 % 16, k = x / 4096 % 97 + 2;
            switch (x / 1048576 % 4) {
                case 0:
                    text.Append($"v{a} = (v{b} * {k} + v{c}) % 9973;\n");
                    break;
                case 1:
                    string test = k % 2 == 0 ? "<" : "==";
                    text.Append($"if v{b} {test} v{c} {{ v{a} = (v{a} + {k}) % 9973; }} else {{ v{a} = (v{a} * 3 + v{b}) % 9973; }}\n");
                    break;
                case 2:
                    text.Append($"v{a} = (v{b} + v{c} * v{c} + {k}) % 9973;\n");
                    break;
                default:
                    text.Append($"t = 0; while t < {k % 5 + 1} {{ t = t + 1; v{a} = (v{a} + v{b} / (t + 1) + t) % 9973; }}\n");
                    break;
            }
        }
        text.Append("n = n + 1;\n}\n");
        return text.ToString();
    }

    static void Main(string[] args) {
        long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
        List<Token> all = Tokens(Source(size));
        var parser = new Parser(all);
        List<IStmt> program = parser.Program();
        long[] env = new long[parser.Names.Count];
        foreach (IStmt s in program) s.Run(env);
        long sum = 0;
        for (int v = 0; v < 16; v++) sum = (sum * 31 + env[parser.Names[$"v{v}"]]) % 1000000007;
        Console.WriteLine($"{all.Count} {sum}");
    }
}

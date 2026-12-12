# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# interpreter in Python, written as main.dovy is: classes for the tree's
# nodes, a list of slots for the variables.

import sys


class Num:
    def __init__(self, value):
        self.value = value

    def eval(self, env):
        return self.value


class Var:
    def __init__(self, slot):
        self.slot = slot

    def eval(self, env):
        return env[self.slot]


class Bin:
    def __init__(self, op, left, right):
        self.op = op
        self.left = left
        self.right = right

    def eval(self, env):
        a = self.left.eval(env)
        b = self.right.eval(env)
        op = self.op
        if op == "+":
            return a + b
        if op == "*":
            return a * b
        if op == "/":
            return a // b
        if op == "%":
            return a % b
        if op == "<":
            return 1 if a < b else 0
        return 1 if a == b else 0


class Assign:
    def __init__(self, slot, value):
        self.slot = slot
        self.value = value

    def run(self, env):
        env[self.slot] = self.value.eval(env)


class If:
    def __init__(self, test, yes, otherwise):
        self.test = test
        self.yes = yes
        self.otherwise = otherwise

    def run(self, env):
        if self.test.eval(env) != 0:
            for s in self.yes:
                s.run(env)
        else:
            for s in self.otherwise:
                s.run(env)


class While:
    def __init__(self, test, body):
        self.test = test
        self.body = body

    def run(self, env):
        while self.test.eval(env) != 0:
            for s in self.body:
                s.run(env)


# A token: a number (kind 0), a name (1), a symbol (2) or the end (3).
def tokens(source):
    out = []
    i = 0
    n = len(source)
    while i < n:
        c = source[i]
        if c == " " or c == "\n":
            i += 1
        elif "0" <= c <= "9":
            value = 0
            while i < n and "0" <= source[i] <= "9":
                value = value * 10 + ord(source[i]) - 48
                i += 1
            out.append((0, "", value))
        elif "a" <= c <= "z":
            start = i
            while i < n and ("a" <= source[i] <= "z" or "0" <= source[i] <= "9"):
                i += 1
            out.append((1, source[start:i], 0))
        elif c == "=" and i + 1 < n and source[i + 1] == "=":
            out.append((2, "==", 0))
            i += 2
        else:
            out.append((2, c, 0))
            i += 1
    out.append((3, "", 0))
    return out


class Parser:
    def __init__(self, tokens):
        self.tokens = tokens
        self.at = 0
        self.names = {}

    def slot(self, name):
        known = self.names.get(name)
        if known is not None:
            return known
        made = len(self.names)
        self.names[name] = made
        return made

    def symbol(self, text):
        t = self.tokens[self.at]
        return t[0] == 2 and t[1] == text

    def skip(self, text):
        assert self.symbol(text)
        self.at += 1

    def primary(self):
        t = self.tokens[self.at]
        self.at += 1
        if t[0] == 0:
            return Num(t[2])
        if t[0] == 1:
            return Var(self.slot(t[1]))
        inner = self.comparison()
        self.skip(")")
        return inner

    def product(self):
        left = self.primary()
        while self.symbol("*") or self.symbol("/") or self.symbol("%"):
            op = self.tokens[self.at][1]
            self.at += 1
            left = Bin(op, left, self.primary())
        return left

    def sum(self):
        left = self.product()
        while self.symbol("+"):
            self.at += 1
            left = Bin("+", left, self.product())
        return left

    def comparison(self):
        left = self.sum()
        if self.symbol("<"):
            self.at += 1
            return Bin("<", left, self.sum())
        if self.symbol("=="):
            self.at += 1
            return Bin("=", left, self.sum())
        return left

    def block(self):
        self.skip("{")
        out = []
        while not self.symbol("}"):
            out.append(self.statement())
        self.skip("}")
        return out

    def statement(self):
        t = self.tokens[self.at]
        self.at += 1
        if t[1] == "while":
            test = self.comparison()
            return While(test, self.block())
        if t[1] == "if":
            test = self.comparison()
            yes = self.block()
            otherwise = []
            if self.tokens[self.at][0] == 1 and self.tokens[self.at][1] == "else":
                self.at += 1
                otherwise = self.block()
            return If(test, yes, otherwise)
        target = self.slot(t[1])
        self.skip("=")
        value = self.comparison()
        self.skip(";")
        return Assign(target, value)

    def program(self):
        out = []
        while self.tokens[self.at][0] != 3:
            out.append(self.statement())
        return out


def source(size):
    text = []
    for v in range(16):
        text.append(f"v{v} = {v + 1};\n")
    text.append(f"n = 0;\nwhile n < {size} {{\n")
    x = 1
    for _ in range(120):
        x = x * 48271 % 2147483647
        a = x % 16
        b = x // 16 % 16
        c = x // 256 % 16
        k = x // 4096 % 97 + 2
        kind = x // 1048576 % 4
        if kind == 0:
            text.append(f"v{a} = (v{b} * {k} + v{c}) % 9973;\n")
        elif kind == 1:
            test = "<" if k % 2 == 0 else "=="
            text.append(f"if v{b} {test} v{c} {{ v{a} = (v{a} + {k}) % 9973; }} else {{ v{a} = (v{a} * 3 + v{b}) % 9973; }}\n")
        elif kind == 2:
            text.append(f"v{a} = (v{b} + v{c} * v{c} + {k}) % 9973;\n")
        else:
            text.append(f"t = 0; while t < {k % 5 + 1} {{ t = t + 1; v{a} = (v{a} + v{b} / (t + 1) + t) % 9973; }}\n")
    text.append("n = n + 1;\n}\n")
    return "".join(text)


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    all_tokens = tokens(source(size))
    parser = Parser(all_tokens)
    program = parser.program()
    env = [0] * len(parser.names)
    for s in program:
        s.run(env)
    total = 0
    for v in range(16):
        total = (total * 31 + env[parser.names[f"v{v}"]]) % 1000000007
    print(len(all_tokens), total)


main()

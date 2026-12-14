// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A tree-walking interpreter in Mk, written as reference.c is: a script
// generated from a seed, cut into tokens, parsed into a tree and run.
// The tree's nodes live in one list in an arena and name their children
// by index, the way Mk keeps a graph of nodes without references.

struct Token {
    kind: int // a number (0), a name (1), a symbol (2) or the end (3)
    text: str
    value: int
}

struct Node {
    op: u8 // n number, v variable, = assign, i if, w while, else the operator
    value: int // the number or the slot
    left: int
    right: int
    yes: int // the first statement of a block, in Parser.stmts
    yes_count: int
    otherwise: int
    otherwise_count: int
}

struct Parser {
    tokens: List[Token]
    at: int
    names: List[str]
    nodes: List[Node]
    stmts: List[int]
}

IsDigit(c: u8): bool {
    return c >= b'0' && c <= b'9'
}

IsLetter(c: u8): bool {
    return c >= b'a' && c <= b'z'
}

ReadTokens(a: &Arena, s: str into a): OutOfMemory!List[Token] from a {
    var tokens := List[Token].New(a)
    n := s.Len()
    var i := 0
    for {
        if i >= n {
            try tokens.Push(Token(kind: 3, text: "", value: 0))
            return tokens
        }
        c := s.Byte(i)
        if c == b' ' || c == b'\n' {
            i += 1
            continue
        }
        if IsDigit(c) {
            var v := 0
            for i < n && IsDigit(s.Byte(i)) {
                v = v * 10 + Cast[int](s.Byte(i) - b'0')
                i += 1
            }
            try tokens.Push(Token(kind: 0, text: "", value: v))
        } else if IsLetter(c) {
            start := i
            for i < n && (IsLetter(s.Byte(i)) || IsDigit(s.Byte(i))) {
                i += 1
            }
            try tokens.Push(Token(kind: 1, text: s[start..i], value: 0))
        } else if c == b'=' && i + 1 < n && s.Byte(i + 1) == b'=' {
            try tokens.Push(Token(kind: 2, text: s[i..i + 2], value: 0))
            i += 2
        } else {
            try tokens.Push(Token(kind: 2, text: s[i..i + 1], value: 0))
            i += 1
        }
    }
}

Parser.Slot(mut self, name: str into self): OutOfMemory!int {
    for i, known in &self.names {
        if *known == name {
            return i
        }
    }
    try self.names.Push(name)
    return self.names.Len() - 1
}

Parser.Symbol(&self, text: str): bool {
    t := &self.tokens[self.at]
    return t.kind == 2 && t.text == text
}

Parser.Skip(mut self, text: str) {
    if !self.Symbol(text) {
        Panic("unexpected token")
    }
    self.at += 1
}

Parser.Node(mut self, op: u8, value: int, left: int, right: int): OutOfMemory!int {
    try self.nodes.Push(Node(op: op, value: value, left: left, right: right, yes: 0, yes_count: 0, otherwise: 0, otherwise_count: 0))
    return self.nodes.Len() - 1
}

Parser.Primary(mut self): OutOfMemory!int {
    t := self.tokens[self.at]
    self.at += 1
    if t.kind == 0 {
        return try self.Node(b'n', t.value, -1, -1)
    }
    if t.kind == 1 {
        return try self.Node(b'v', try self.Slot(t.text), -1, -1)
    }
    inner := try self.Comparison()
    self.Skip(")")
    return inner
}

Parser.Product(mut self): OutOfMemory!int {
    var left := try self.Primary()
    for self.Symbol("*") || self.Symbol("/") || self.Symbol("%") {
        op := self.tokens[self.at].text.Byte(0)
        self.at += 1
        right := try self.Primary()
        left = try self.Node(op, 0, left, right)
    }
    return left
}

Parser.Sum(mut self): OutOfMemory!int {
    var left := try self.Product()
    for self.Symbol("+") {
        self.at += 1
        right := try self.Product()
        left = try self.Node(b'+', 0, left, right)
    }
    return left
}

Parser.Comparison(mut self): OutOfMemory!int {
    left := try self.Sum()
    if self.Symbol("<") {
        self.at += 1
        right := try self.Sum()
        return try self.Node(b'<', 0, left, right)
    }
    if self.Symbol("==") {
        self.at += 1
        right := try self.Sum()
        return try self.Node(b'=', 0, left, right)
    }
    return left
}

// Parses a block into Parser.stmts, its statements side by side, and
// gives where it starts and how many statements it has.
Parser.Block(mut self, a: &Arena): OutOfMemory!(start: int, count: int) {
    self.Skip("{")
    var own := List[int].New(a)
    for !self.Symbol("}") {
        try own.Push(try self.Statement(a))
    }
    self.Skip("}")
    start := self.stmts.Len()
    try self.stmts.Extend(own[..])
    return (start: start, count: own.Len())
}

Parser.Statement(mut self, a: &Arena): OutOfMemory!int {
    t := self.tokens[self.at]
    self.at += 1
    if t.text == "while" {
        cond := try self.Comparison()
        s := try self.Node(b'w', 0, cond, -1)
        (start, count) := try self.Block(a)
        self.nodes[s].yes = start
        self.nodes[s].yes_count = count
        return s
    }
    if t.text == "if" {
        cond := try self.Comparison()
        s := try self.Node(b'i', 0, cond, -1)
        yes := try self.Block(a)
        self.nodes[s].yes = yes.start
        self.nodes[s].yes_count = yes.count
        if self.tokens[self.at].kind == 1 && self.tokens[self.at].text == "else" {
            self.at += 1
            no := try self.Block(a)
            self.nodes[s].otherwise = no.start
            self.nodes[s].otherwise_count = no.count
        }
        return s
    }
    target := try self.Slot(t.text)
    self.Skip("=")
    value := try self.Comparison()
    self.Skip(";")
    return try self.Node(b'=', target, value, -1)
}

Eval(nodes: []Node, e: int, env: []int): int {
    n := &nodes[e]
    if n.op == b'n' {
        return n.value
    }
    if n.op == b'v' {
        return env[n.value]
    }
    x := Eval(nodes, n.left, env)
    y := Eval(nodes, n.right, env)
    return match n.op {
        b'+' { x + y }
        b'*' { x * y }
        b'/' { x / y }
        b'%' { x % y }
        b'<' { if x < y { 1 } else { 0 } }
        _ { if x == y { 1 } else { 0 } }
    }
}

Run(nodes: []Node, stmts: []int, first: int, count: int, env: mut []int) {
    for k in first..first + count {
        s := &nodes[stmts[k]]
        if s.op == b'=' {
            env[s.value] = Eval(nodes, s.left, env[..])
        } else if s.op == b'i' {
            if Eval(nodes, s.left, env[..]) != 0 {
                Run(nodes, stmts, s.yes, s.yes_count, env)
            } else {
                Run(nodes, stmts, s.otherwise, s.otherwise_count, env)
            }
        } else {
            for Eval(nodes, s.left, env[..]) != 0 {
                Run(nodes, stmts, s.yes, s.yes_count, env)
            }
        }
    }
}

Source(a: &Arena, size: int): OutOfMemory|WriteError!str from a {
    var t := Text.New(a)
    var w := t.Writer()
    for v in 0..16 {
        try Print(mut w, "v{v} = {k};\n", (v, k: v + 1))
    }
    try Print(mut w, "n = 0;\nwhile n < {size} {{\n", (size))
    var x := 1
    for _ in 0..120 {
        x = x * 48271 % 2147483647
        p := x % 16
        q := x / 16 % 16
        r := x / 256 % 16
        k := x / 4096 % 97 + 2
        match x / 1048576 % 4 {
            0 { try Print(mut w, "v{p} = (v{q} * {k} + v{r}) % 9973;\n", (p, q, k, r)) }
            1 {
                cmp := if k % 2 == 0 { "<" } else { "==" }
                try Print(mut w, "if v{q} {cmp} v{r} {{ v{p} = (v{p} + {k}) % 9973; }} else {{ v{p} = (v{p} * 3 + v{q}) % 9973; }}\n", (q, cmp, r, p, k))
            }
            2 { try Print(mut w, "v{p} = (v{q} + v{r} * v{r} + {k}) % 9973;\n", (p, q, r, k)) }
            _ { try Print(mut w, "t = 0; while t < {m} {{ t = t + 1; v{p} = (v{p} + v{q} / (t + 1) + t) % 9973; }}\n", (m: k % 5 + 1, p, q)) }
        }
    }
    try Print(mut w, "n = n + 1;\n}}\n")
    return t.Done()
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    src := try Source(a, size)
    var p := Parser(tokens: try ReadTokens(a, src), at: 0, names: List[str].New(a), nodes: List[Node].New(a), stmts: List[int].New(a))
    var program := List[int].New(a)
    for p.tokens[p.at].kind != 3 {
        try program.Push(try p.Statement(a))
    }
    first := p.stmts.Len()
    try p.stmts.Extend(program[..])
    env := try a.Slice[int](p.names.Len())
    Run(p.nodes[..], p.stmts[..], first, program.Len(), env)
    var total := 0
    for v in 0..16 {
        name := try a.Fmt("v{v}", (v))
        total = (total * 31 + env[try p.Slot(name)]) % 1000000007
    }
    try sys.Print("{n} {total}\n", (n: p.tokens.Len(), total))
}

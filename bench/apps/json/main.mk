// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in Mk, written as main.dovy is: a tree of values written out as
// JSON text by hand, parsed back by a recursive-descent parser, summed,
// and written again. The tree and its strings live in the program's
// arena.

struct Field {
    key: str
    value: Value
}

enum Value {
    Null
    Bool(b: bool)
    Int(n: int)
    Str(s: str)
    Arr(items: []Value)
    Obj(members: []Field)
}

Record(a: &Arena, i: int, x: int): OutOfMemory!Value from a {
    var tags := List[Value].New(a)
    try tags.Push(Value.Str(s: try a.Fmt("t{n}", (n: x % 7))))
    try tags.Push(Value.Str(s: try a.Fmt("t{n}", (n: x / 7 % 11))))
    if x % 3 == 0 {
        try tags.Push(Value.Str(s: try a.Fmt("t{n}", (n: x / 77 % 13))))
    }
    var pos := List[Field].New(a)
    try pos.Push(Field(key: "x", value: Value.Int(n: x % 640)))
    try pos.Push(Field(key: "y", value: Value.Int(n: x / 640 % 480)))
    var members := List[Field].New(a)
    try members.Push(Field(key: "id", value: Value.Int(n: i)))
    try members.Push(Field(key: "name", value: Value.Str(s: try a.Fmt("user-{n}", (n: x % 10000)))))
    try members.Push(Field(key: "active", value: Value.Bool(b: x % 2 == 0)))
    try members.Push(Field(key: "score", value: Value.Int(n: x % 1000 - 500)))
    try members.Push(Field(key: "tags", value: Value.Arr(items: tags.Done()[..])))
    try members.Push(Field(key: "pos", value: Value.Obj(members: pos.Done()[..])))
    if x % 5 == 0 {
        try members.Push(Field(key: "note", value: Value.Str(s: "said \"hi\"\\\n\tbye")))
    }
    if x % 11 == 0 {
        try members.Push(Field(key: "parent", value: Value.Null))
    }
    return Value.Obj(members: members.Done()[..])
}

WriteStr(s: str, out: mut Text): OutOfMemory!void {
    try out.PushChar('"')
    var start := 0
    for i in 0..s.Len() {
        esc := match s.Byte(i) {
            b'"' { "\\\"" }
            b'\\' { "\\\\" }
            b'\n' { "\\n" }
            b'\t' { "\\t" }
            _ { "" }
        }
        if esc.Len() > 0 {
            try out.Push(s[start..i])
            try out.Push(esc)
            start = i + 1
        }
    }
    try out.Push(s[start..])
    try out.PushChar('"')
}

Write(v: &Value, out: mut Text): OutOfMemory|WriteError!void {
    match *v {
        .Null { try out.Push("null") }
        .Bool(b) { try out.Push(if b { "true" } else { "false" }) }
        .Int(n) {
            var w := out.Writer()
            try Print(mut w, "{n}", (n))
        }
        .Str(s) { try WriteStr(s, out) }
        .Arr(items) {
            try out.PushChar('[')
            for i, item in items {
                if i > 0 {
                    try out.PushChar(',')
                }
                try Write(&item, out)
            }
            try out.PushChar(']')
        }
        .Obj(members) {
            try out.PushChar('{')
            for i, f in members {
                if i > 0 {
                    try out.PushChar(',')
                }
                try WriteStr(f.key, out)
                try out.PushChar(':')
                try Write(&f.value, out)
            }
            try out.PushChar('}')
        }
    }
}

struct Parser {
    s: str
    i: int
}

Parser.Skip(mut self) {
    for self.i < self.s.Len() {
        c := self.s.Byte(self.i)
        if c != b' ' && c != b'\n' && c != b'\t' && c != b'\r' {
            break
        }
        self.i += 1
    }
}

Parser.String(mut self, a: &Arena): OutOfMemory!str from a {
    self.i += 1 // the opening quote
    var out := Text.New(a)
    var start := self.i
    for {
        c := self.s.Byte(self.i)
        if c == b'"' {
            try out.Push(self.s[start..self.i])
            self.i += 1
            return out.Done()
        }
        if c == b'\\' {
            try out.Push(self.s[start..self.i])
            e := self.s.Byte(self.i + 1)
            try out.PushChar(if e == b'n' { '\n' } else if e == b't' { '\t' } else { char(e) })
            self.i += 2
            start = self.i
        } else {
            self.i += 1
        }
    }
}

Parser.Value(mut self, a: &Arena): OutOfMemory!Value from a {
    self.Skip()
    c := self.s.Byte(self.i)
    if c == b'{' {
        self.i += 1
        var members := List[Field].New(a)
        self.Skip()
        if self.s.Byte(self.i) == b'}' {
            self.i += 1
            return Value.Obj(members: members.Done()[..])
        }
        for {
            self.Skip()
            key := try self.String(a)
            self.Skip()
            self.i += 1 // the colon
            item := try self.Value(a)
            try members.Push(Field(key: key, value: item))
            self.Skip()
            end := self.s.Byte(self.i)
            self.i += 1
            if end == b'}' {
                return Value.Obj(members: members.Done()[..])
            }
        }
    }
    if c == b'[' {
        self.i += 1
        var items := List[Value].New(a)
        self.Skip()
        if self.s.Byte(self.i) == b']' {
            self.i += 1
            return Value.Arr(items: items.Done()[..])
        }
        for {
            try items.Push(try self.Value(a))
            self.Skip()
            end := self.s.Byte(self.i)
            self.i += 1
            if end == b']' {
                return Value.Arr(items: items.Done()[..])
            }
        }
    }
    if c == b'"' {
        return Value.Str(s: try self.String(a))
    }
    if c == b't' {
        self.i += 4
        return Value.Bool(b: true)
    }
    if c == b'f' {
        self.i += 5
        return Value.Bool(b: false)
    }
    if c == b'n' {
        self.i += 4
        return Value.Null
    }
    negative := c == b'-'
    if negative {
        self.i += 1
    }
    var n := 0
    for self.i < self.s.Len() && self.s.Byte(self.i) >= b'0' && self.s.Byte(self.i) <= b'9' {
        n = n * 10 + Cast[int](self.s.Byte(self.i) - b'0')
        self.i += 1
    }
    return Value.Int(n: if negative { -n } else { n })
}

Get(v: Value, key: str): ?Value {
    match v {
        .Obj(members) {
            for f in members {
                if f.key == key {
                    return some(f.value)
                }
            }
        }
        _ {}
    }
    return none
}

IntOf(v: ?Value): int {
    if x := v {
        match x {
            .Int(n) { return n }
            _ {}
        }
    }
    return 0
}

LenOf(v: ?Value): int {
    if x := v {
        match x {
            .Str(s) { return s.Len() }
            .Arr(items) { return items.Len() }
            _ {}
        }
    }
    return 0
}

IsTrue(v: ?Value): bool {
    if x := v {
        match x {
            .Bool(b) { return b }
            _ {}
        }
    }
    return false
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    var records := List[Value].New(a)
    var x := 1
    for i in 0..size {
        x = x * 48271 % 2147483647
        try records.Push(try Record(a, i, x))
    }
    var text := Text.New(a)
    doc0 := Value.Arr(items: records.Done()[..])
    try Write(&doc0, mut text)
    var p := Parser(s: text.Str(), i: 0)
    doc := try p.Value(a)
    var active := 0
    var score := 0
    var tags := 0
    var names := 0
    var notes := 0
    var count := 0
    match doc {
        .Arr(items) {
            count = items.Len()
            for r in items {
                if IsTrue(Get(r, "active")) {
                    active += 1
                    score += IntOf(Get(r, "score"))
                }
                tags += LenOf(Get(r, "tags"))
                names += LenOf(Get(r, "name"))
                if pos := Get(r, "pos") {
                    score += IntOf(Get(pos, "x")) * IntOf(Get(pos, "y")) % 7
                }
                notes += LenOf(Get(r, "note"))
            }
        }
        _ {}
    }
    var again := Text.New(a)
    try Write(&doc, mut again)
    try sys.Print("{t} {g} {count} {active} {score} {tags} {names} {notes}\n",
        (t: text.Str().Len(), g: again.Str().Len(), count, active, score, tags, names, notes))
}

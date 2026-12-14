// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Regular expressions in Mk, written as reference.c is: every match of
// three patterns in a generated text, with std.regex.
import std.regex

export Main(sys: &System): OutOfMemory|ParseError|regex.Error|WriteError!void {
    size := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := sys.arena
    var t := Text.New(a)
    var w := t.Writer()
    var x := 1
    for _ in 0..size {
        x = x * 48271 % 2147483647
        match x % 7 {
            0 { try Print(mut w, "user{u}@mail{m}.example.com ", (u: x % 1000, m: x % 50)) }
            1 { try Print(mut w, "2026-12-{d} ", (d: 10 + x % 20)) }
            2 { try Print(mut w, "call +33 6 {n} now ", (n: 1000 + x % 9000)) }
            _ { try Print(mut w, "lorem ipsum dolor {n} sit amet ", (n: x % 100000)) }
        }
    }
    text := t.Str()
    mail := try regex.Compile(a, r"[a-z0-9]+@[a-z0-9]+\.[a-z.]+")
    var mails := 0
    var mail_bytes := 0
    mail_matches := try mail.FindAll(a, text)
    for m in mail_matches.Items() {
        mails += 1
        mail_bytes += m.hi - m.lo
    }
    date := try regex.Compile(a, r"([0-9]{4})-([0-9]{2})-([0-9]{2})")
    var days := 0
    date_matches := try date.FindAll(a, text)
    for m in date_matches.Items() {
        day := date.Group(text, m, 3) else { "" }
        days += Cast[int](day.Byte(0) - b'0') * 10 + Cast[int](day.Byte(1) - b'0')
    }
    word := try regex.Compile(a, r"(lorem|dolor|amet) ([0-9]+)")
    var words := 0
    var digits := 0
    word_matches := try word.FindAll(a, text)
    for m in word_matches.Items() {
        words += 1
        digits += (word.Group(text, m, 2) else { "" }).Len()
    }
    try sys.Print("{len} {mails} {mail_bytes} {days} {words} {digits}\n", (len: text.Len(), mails, mail_bytes, days, words, digits))
}

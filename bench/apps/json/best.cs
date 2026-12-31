// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in C# at its best: strings are written in whole runs, and one without
// escapes is cut from the text at once.

using System;
using System.Collections.Generic;
using System.Text;

enum Tag { Null, Bool, Int, Str, Arr, Obj }

sealed class Value {
    public readonly Tag Tag;
    public long N;
    public string S;
    public List<Value> Items;
    public List<string> Keys;

    public Value(Tag tag) {
        Tag = tag;
        if (tag == Tag.Arr || tag == Tag.Obj) Items = new List<Value>();
        if (tag == Tag.Obj) Keys = new List<string>();
    }

    public static Value Num(long n) => new Value(Tag.Int) { N = n };
    public static Value Str(string s) => new Value(Tag.Str) { S = s };

    public Value Put(string key, Value item) {
        Keys.Add(key);
        Items.Add(item);
        return this;
    }

    public Value Field(string key) {
        for (int i = 0; i < Keys.Count; i++) {
            if (Keys[i] == key) return Items[i];
        }
        return null;
    }
}

sealed class Parser(string s) {
    int i;

    void Skip() {
        while (i < s.Length && (s[i] == ' ' || s[i] == '\n' || s[i] == '\t' || s[i] == '\r')) i++;
    }

    string String() {
        i++; // the opening quote
        int start = i;
        while (s[i] != '"' && s[i] != '\\') i++;
        if (s[i] == '"') return s.Substring(start, i++ - start);
        var out_ = new StringBuilder();
        while (true) {
            char c = s[i];
            if (c == '"') {
                out_.Append(s, start, i - start);
                i++;
                return out_.ToString();
            }
            if (c == '\\') {
                out_.Append(s, start, i - start);
                char e = s[i + 1];
                out_.Append(e == 'n' ? '\n' : e == 't' ? '\t' : e);
                i += 2;
                start = i;
            } else {
                i++;
            }
        }
    }

    public Value Parse() {
        Skip();
        char c = s[i];
        if (c == '{') {
            i++;
            var v = new Value(Tag.Obj);
            Skip();
            if (s[i] == '}') {
                i++;
                return v;
            }
            while (true) {
                Skip();
                string key = String();
                Skip();
                i++; // the colon
                v.Put(key, Parse());
                Skip();
                if (s[i++] == '}') return v;
            }
        }
        if (c == '[') {
            i++;
            var v = new Value(Tag.Arr);
            Skip();
            if (s[i] == ']') {
                i++;
                return v;
            }
            while (true) {
                v.Items.Add(Parse());
                Skip();
                if (s[i++] == ']') return v;
            }
        }
        if (c == '"') return Value.Str(String());
        if (c == 't') {
            i += 4;
            return new Value(Tag.Bool) { N = 1 };
        }
        if (c == 'f') {
            i += 5;
            return new Value(Tag.Bool);
        }
        if (c == 'n') {
            i += 4;
            return new Value(Tag.Null);
        }
        bool negative = c == '-';
        if (negative) i++;
        long n = 0;
        while (i < s.Length && s[i] >= '0' && s[i] <= '9') n = n * 10 + (s[i++] - '0');
        return Value.Num(negative ? -n : n);
    }
}

static class Program {
    static Value Record(long i, long x) {
        var tags = new Value(Tag.Arr);
        tags.Items.Add(Value.Str("t" + x % 7));
        tags.Items.Add(Value.Str("t" + x / 7 % 11));
        if (x % 3 == 0) tags.Items.Add(Value.Str("t" + x / 77 % 13));
        var r = new Value(Tag.Obj)
            .Put("id", Value.Num(i))
            .Put("name", Value.Str("user-" + x % 10000))
            .Put("active", new Value(Tag.Bool) { N = x % 2 == 0 ? 1 : 0 })
            .Put("score", Value.Num(x % 1000 - 500))
            .Put("tags", tags)
            .Put("pos", new Value(Tag.Obj).Put("x", Value.Num(x % 640)).Put("y", Value.Num(x / 640 % 480)));
        if (x % 5 == 0) r.Put("note", Value.Str("said \"hi\"\\\n\tbye"));
        if (x % 11 == 0) r.Put("parent", new Value(Tag.Null));
        return r;
    }

    static readonly System.Buffers.SearchValues<char> Escaped = System.Buffers.SearchValues.Create("\"\\\n\t");

    static void WriteStr(string s, StringBuilder out_) {
        out_.Append('"');
        int start = 0;
        for (;;) {
            int at = s.AsSpan(start).IndexOfAny(Escaped);
            if (at < 0) break;
            char c = s[start + at];
            out_.Append(s, start, at).Append(c == '"' ? "\\\"" : c == '\\' ? "\\\\" : c == '\n' ? "\\n" : "\\t");
            start += at + 1;
        }
        out_.Append(s, start, s.Length - start);
        out_.Append('"');
    }

    static void Write(Value v, StringBuilder out_) {
        switch (v.Tag) {
            case Tag.Null: out_.Append("null"); break;
            case Tag.Bool: out_.Append(v.N != 0 ? "true" : "false"); break;
            case Tag.Int: out_.Append(v.N); break;
            case Tag.Str: WriteStr(v.S, out_); break;
            case Tag.Arr:
                out_.Append('[');
                for (int i = 0; i < v.Items.Count; i++) {
                    if (i > 0) out_.Append(',');
                    Write(v.Items[i], out_);
                }
                out_.Append(']');
                break;
            default:
                out_.Append('{');
                for (int i = 0; i < v.Items.Count; i++) {
                    if (i > 0) out_.Append(',');
                    WriteStr(v.Keys[i], out_);
                    out_.Append(':');
                    Write(v.Items[i], out_);
                }
                out_.Append('}');
                break;
        }
    }

    static void Main(string[] args) {
        long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
        var records = new Value(Tag.Arr);
        long x = 1;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            records.Items.Add(Record(i, x));
        }
        var text = new StringBuilder();
        Write(records, text);
        var doc = new Parser(text.ToString()).Parse();
        long active = 0, score = 0, tags = 0, names = 0, notes = 0;
        foreach (var r in doc.Items) {
            if (r.Field("active").N != 0) {
                active++;
                score += r.Field("score").N;
            }
            tags += r.Field("tags").Items.Count;
            names += r.Field("name").S.Length;
            var pos = r.Field("pos");
            score += pos.Field("x").N * pos.Field("y").N % 7;
            var note = r.Field("note");
            if (note != null) notes += note.S.Length;
        }
        var again = new StringBuilder();
        Write(doc, again);
        Console.WriteLine($"{text.Length} {again.Length} {doc.Items.Count} {active} {score} {tags} {names} {notes}");
    }
}

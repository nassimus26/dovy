// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in Java at its best: strings are written in whole runs, and one without
// escapes is cut from the text at once.

import java.util.ArrayList;
import java.util.List;

class Main {
    static final int NULL = 0, BOOL = 1, INT = 2, STR = 3, ARR = 4, OBJ = 5;

    static final class Value {
        final int tag;
        long n;
        String s;
        List<Value> items;
        List<String> keys;

        Value(int tag) {
            this.tag = tag;
            if (tag == ARR || tag == OBJ) items = new ArrayList<>();
            if (tag == OBJ) keys = new ArrayList<>();
        }

        static Value num(long n) {
            Value v = new Value(INT);
            v.n = n;
            return v;
        }

        static Value str(String s) {
            Value v = new Value(STR);
            v.s = s;
            return v;
        }

        Value put(String key, Value item) {
            keys.add(key);
            items.add(item);
            return this;
        }

        Value field(String key) {
            for (int i = 0; i < keys.size(); i++) {
                if (keys.get(i).equals(key)) return items.get(i);
            }
            return null;
        }
    }

    static Value record(long i, long x) {
        Value tags = new Value(ARR);
        tags.items.add(Value.str("t" + x % 7));
        tags.items.add(Value.str("t" + x / 7 % 11));
        if (x % 3 == 0) tags.items.add(Value.str("t" + x / 77 % 13));
        Value active = new Value(BOOL);
        active.n = x % 2 == 0 ? 1 : 0;
        Value r = new Value(OBJ)
            .put("id", Value.num(i))
            .put("name", Value.str("user-" + x % 10000))
            .put("active", active)
            .put("score", Value.num(x % 1000 - 500))
            .put("tags", tags)
            .put("pos", new Value(OBJ).put("x", Value.num(x % 640)).put("y", Value.num(x / 640 % 480)));
        if (x % 5 == 0) r.put("note", Value.str("said \"hi\"\\\n\tbye"));
        if (x % 11 == 0) r.put("parent", new Value(NULL));
        return r;
    }

    static void writeStr(String s, StringBuilder out) {
        out.append('"');
        int start = 0;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c != '"' && c != '\\' && c != '\n' && c != '\t') continue;
            out.append(s, start, i).append(c == '"' ? "\\\"" : c == '\\' ? "\\\\" : c == '\n' ? "\\n" : "\\t");
            start = i + 1;
        }
        out.append(s, start, s.length());
        out.append('"');
    }

    static void write(Value v, StringBuilder out) {
        switch (v.tag) {
            case NULL -> out.append("null");
            case BOOL -> out.append(v.n != 0 ? "true" : "false");
            case INT -> out.append(v.n);
            case STR -> writeStr(v.s, out);
            case ARR -> {
                out.append('[');
                for (int i = 0; i < v.items.size(); i++) {
                    if (i > 0) out.append(',');
                    write(v.items.get(i), out);
                }
                out.append(']');
            }
            default -> {
                out.append('{');
                for (int i = 0; i < v.items.size(); i++) {
                    if (i > 0) out.append(',');
                    writeStr(v.keys.get(i), out);
                    out.append(':');
                    write(v.items.get(i), out);
                }
                out.append('}');
            }
        }
    }

    static final class Parser {
        final String s;
        int i;

        Parser(String s) {
            this.s = s;
        }

        void skip() {
            while (i < s.length()) {
                char c = s.charAt(i);
                if (c != ' ' && c != '\n' && c != '\t' && c != '\r') break;
                i++;
            }
        }

        String string() {
            i++; // the opening quote
            int start = i;
            while (s.charAt(i) != '"' && s.charAt(i) != '\\') i++;
            if (s.charAt(i) == '"') return s.substring(start, i++);
            StringBuilder out = new StringBuilder();
            while (true) {
                char c = s.charAt(i);
                if (c == '"') {
                    out.append(s, start, i);
                    i++;
                    return out.toString();
                }
                if (c == '\\') {
                    out.append(s, start, i);
                    char e = s.charAt(i + 1);
                    out.append(e == 'n' ? '\n' : e == 't' ? '\t' : e);
                    i += 2;
                    start = i;
                } else {
                    i++;
                }
            }
        }

        Value value() {
            skip();
            char c = s.charAt(i);
            if (c == '{') {
                i++;
                Value v = new Value(OBJ);
                skip();
                if (s.charAt(i) == '}') {
                    i++;
                    return v;
                }
                while (true) {
                    skip();
                    String key = string();
                    skip();
                    i++; // the colon
                    v.put(key, value());
                    skip();
                    if (s.charAt(i++) == '}') return v;
                }
            }
            if (c == '[') {
                i++;
                Value v = new Value(ARR);
                skip();
                if (s.charAt(i) == ']') {
                    i++;
                    return v;
                }
                while (true) {
                    v.items.add(value());
                    skip();
                    if (s.charAt(i++) == ']') return v;
                }
            }
            if (c == '"') return Value.str(string());
            if (c == 't') {
                i += 4;
                Value v = new Value(BOOL);
                v.n = 1;
                return v;
            }
            if (c == 'f') {
                i += 5;
                return new Value(BOOL);
            }
            if (c == 'n') {
                i += 4;
                return new Value(NULL);
            }
            boolean negative = c == '-';
            if (negative) i++;
            long n = 0;
            while (i < s.length() && s.charAt(i) >= '0' && s.charAt(i) <= '9') n = n * 10 + (s.charAt(i++) - '0');
            return Value.num(negative ? -n : n);
        }
    }

    public static void main(String[] args) {
        long size = args.length > 0 ? Long.parseLong(args[0]) : 1000;
        Value records = new Value(ARR);
        long x = 1;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            records.items.add(record(i, x));
        }
        StringBuilder text = new StringBuilder();
        write(records, text);
        Value doc = new Parser(text.toString()).value();
        long active = 0, score = 0, tags = 0, names = 0, notes = 0;
        for (Value r : doc.items) {
            if (r.field("active").n != 0) {
                active++;
                score += r.field("score").n;
            }
            tags += r.field("tags").items.size();
            names += r.field("name").s.length();
            Value pos = r.field("pos");
            score += pos.field("x").n * pos.field("y").n % 7;
            Value note = r.field("note");
            if (note != null) notes += note.s.length();
        }
        StringBuilder again = new StringBuilder();
        write(doc, again);
        System.out.println(text.length() + " " + again.length() + " " + doc.items.size() + " " + active + " " + score + " " + tags + " " + names + " " + notes);
    }
}

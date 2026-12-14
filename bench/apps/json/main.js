// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// json in JavaScript, written as main.dovy is: a tree of values written
// out as JSON text by hand, parsed back by a recursive-descent parser,
// summed, and written again. JSON.parse and JSON.stringify are not used:
// they are the engine's C++, not the language.

"use strict";

const NULL = 0, BOOL = 1, INT = 2, STR = 3, ARR = 4, OBJ = 5;

class Value {
    constructor(tag, n, s, items, keys) {
        this.tag = tag;
        this.n = n;
        this.s = s;
        this.items = items;
        this.keys = keys;
    }
}

const num = (n) => new Value(INT, n, null, null, null);
const str = (s) => new Value(STR, 0, s, null, null);
const arr = () => new Value(ARR, 0, null, [], null);
const obj = () => new Value(OBJ, 0, null, [], []);

function put(o, key, item) {
    o.keys.push(key);
    o.items.push(item);
    return o;
}

function field(o, key) {
    for (let i = 0; i < o.keys.length; i++) {
        if (o.keys[i] === key) return o.items[i];
    }
    return null;
}

function record(i, x) {
    const tags = arr();
    tags.items.push(str("t" + (x % 7)), str("t" + (Math.floor(x / 7) % 11)));
    if (x % 3 === 0) tags.items.push(str("t" + (Math.floor(x / 77) % 13)));
    const pos = put(put(obj(), "x", num(x % 640)), "y", num(Math.floor(x / 640) % 480));
    const r = obj();
    put(r, "id", num(i));
    put(r, "name", str("user-" + (x % 10000)));
    put(r, "active", new Value(BOOL, x % 2 === 0 ? 1 : 0, null, null, null));
    put(r, "score", num((x % 1000) - 500));
    put(r, "tags", tags);
    put(r, "pos", pos);
    if (x % 5 === 0) put(r, "note", str('said "hi"\\\n\tbye'));
    if (x % 11 === 0) put(r, "parent", new Value(NULL, 0, null, null, null));
    return r;
}

function writeStr(s, out) {
    out.push('"');
    let start = 0;
    for (let i = 0; i < s.length; i++) {
        const c = s.charCodeAt(i);
        const esc = c === 34 ? '\\"' : c === 92 ? "\\\\" : c === 10 ? "\\n" : c === 9 ? "\\t" : null;
        if (esc !== null) {
            out.push(s.slice(start, i), esc);
            start = i + 1;
        }
    }
    out.push(s.slice(start), '"');
}

function write(v, out) {
    switch (v.tag) {
        case NULL: out.push("null"); break;
        case BOOL: out.push(v.n ? "true" : "false"); break;
        case INT: out.push(String(v.n)); break;
        case STR: writeStr(v.s, out); break;
        case ARR:
            out.push("[");
            for (let i = 0; i < v.items.length; i++) {
                if (i > 0) out.push(",");
                write(v.items[i], out);
            }
            out.push("]");
            break;
        default:
            out.push("{");
            for (let i = 0; i < v.items.length; i++) {
                if (i > 0) out.push(",");
                writeStr(v.keys[i], out);
                out.push(":");
                write(v.items[i], out);
            }
            out.push("}");
    }
}

class Parser {
    constructor(s) {
        this.s = s;
        this.i = 0;
    }

    skip() {
        const s = this.s;
        while (this.i < s.length) {
            const c = s.charCodeAt(this.i);
            if (c !== 32 && c !== 10 && c !== 9 && c !== 13) break;
            this.i++;
        }
    }

    string() {
        const s = this.s;
        this.i++; // the opening quote
        let out = "";
        let start = this.i;
        for (;;) {
            const c = s.charCodeAt(this.i);
            if (c === 34) {
                out += s.slice(start, this.i);
                this.i++;
                return out;
            }
            if (c === 92) {
                out += s.slice(start, this.i);
                const e = s[this.i + 1];
                out += e === "n" ? "\n" : e === "t" ? "\t" : e;
                this.i += 2;
                start = this.i;
            } else {
                this.i++;
            }
        }
    }

    value() {
        this.skip();
        const s = this.s;
        const c = s[this.i];
        if (c === "{") {
            this.i++;
            const v = obj();
            this.skip();
            if (s[this.i] === "}") {
                this.i++;
                return v;
            }
            for (;;) {
                this.skip();
                const key = this.string();
                this.skip();
                this.i++; // the colon
                put(v, key, this.value());
                this.skip();
                if (s[this.i++] === "}") return v;
            }
        }
        if (c === "[") {
            this.i++;
            const v = arr();
            this.skip();
            if (s[this.i] === "]") {
                this.i++;
                return v;
            }
            for (;;) {
                v.items.push(this.value());
                this.skip();
                if (s[this.i++] === "]") return v;
            }
        }
        if (c === '"') return str(this.string());
        if (c === "t") {
            this.i += 4;
            return new Value(BOOL, 1, null, null, null);
        }
        if (c === "f") {
            this.i += 5;
            return new Value(BOOL, 0, null, null, null);
        }
        if (c === "n") {
            this.i += 4;
            return new Value(NULL, 0, null, null, null);
        }
        const negative = c === "-";
        if (negative) this.i++;
        let n = 0;
        for (;;) {
            const d = s.charCodeAt(this.i);
            if (!(d >= 48 && d <= 57)) break;
            n = n * 10 + (d - 48);
            this.i++;
        }
        return num(negative ? -n : n);
    }
}

function main() {
    const size = process.argv.length > 2 ? parseInt(process.argv[2], 10) : 1000;
    const records = arr();
    let x = 1;
    for (let i = 0; i < size; i++) {
        x = (x * 48271) % 2147483647;
        records.items.push(record(i, x));
    }
    const out = [];
    write(records, out);
    const text = out.join("");
    const doc = new Parser(text).value();
    let active = 0, score = 0, tags = 0, names = 0, notes = 0;
    for (const r of doc.items) {
        if (field(r, "active").n) {
            active++;
            score += field(r, "score").n;
        }
        tags += field(r, "tags").items.length;
        names += field(r, "name").s.length;
        const pos = field(r, "pos");
        score += (field(pos, "x").n * field(pos, "y").n) % 7;
        const note = field(r, "note");
        if (note !== null) notes += note.s.length;
    }
    const again = [];
    write(doc, again);
    console.log(text.length, again.join("").length, doc.items.length, active, score, tags, names, notes);
}

main();

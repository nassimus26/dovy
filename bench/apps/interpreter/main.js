// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// interpreter in JavaScript, written as main.dovy is: classes for the
// tree's nodes, an array of slots for the variables.

class Num {
    constructor(value) { this.value = value; }
    eval(env) { return this.value; }
}

class Var {
    constructor(slot) { this.slot = slot; }
    eval(env) { return env[this.slot]; }
}

class Bin {
    constructor(op, left, right) { this.op = op; this.left = left; this.right = right; }
    eval(env) {
        const a = this.left.eval(env), b = this.right.eval(env);
        switch (this.op) {
            case "+": return a + b;
            case "*": return a * b;
            case "/": return Math.floor(a / b);
            case "%": return a % b;
            case "<": return a < b ? 1 : 0;
            default: return a === b ? 1 : 0;
        }
    }
}

class Assign {
    constructor(slot, value) { this.slot = slot; this.value = value; }
    run(env) { env[this.slot] = this.value.eval(env); }
}

class If {
    constructor(test, yes, otherwise) { this.test = test; this.yes = yes; this.otherwise = otherwise; }
    run(env) {
        if (this.test.eval(env) !== 0) {
            for (const s of this.yes) s.run(env);
        } else {
            for (const s of this.otherwise) s.run(env);
        }
    }
}

class While {
    constructor(test, body) { this.test = test; this.body = body; }
    run(env) {
        while (this.test.eval(env) !== 0) {
            for (const s of this.body) s.run(env);
        }
    }
}

// A token: a number (kind 0), a name (1), a symbol (2) or the end (3).
function tokens(source) {
    const out = [];
    const digit = (c) => c >= "0" && c <= "9";
    const letter = (c) => c >= "a" && c <= "z";
    let i = 0;
    while (i < source.length) {
        const c = source[i];
        if (c === " " || c === "\n") {
            i++;
        } else if (digit(c)) {
            let value = 0;
            while (i < source.length && digit(source[i])) {
                value = value * 10 + source.charCodeAt(i) - 48;
                i++;
            }
            out.push({ kind: 0, text: "", value });
        } else if (letter(c)) {
            const start = i;
            while (i < source.length && (letter(source[i]) || digit(source[i]))) i++;
            out.push({ kind: 1, text: source.slice(start, i), value: 0 });
        } else if (c === "=" && i + 1 < source.length && source[i + 1] === "=") {
            out.push({ kind: 2, text: "==", value: 0 });
            i += 2;
        } else {
            out.push({ kind: 2, text: c, value: 0 });
            i++;
        }
    }
    out.push({ kind: 3, text: "", value: 0 });
    return out;
}

class Parser {
    constructor(tokens) { this.tokens = tokens; this.at = 0; this.names = new Map(); }

    slot(name) {
        const known = this.names.get(name);
        if (known !== undefined) return known;
        const made = this.names.size;
        this.names.set(name, made);
        return made;
    }

    symbol(text) { const t = this.tokens[this.at]; return t.kind === 2 && t.text === text; }

    skip(text) {
        if (!this.symbol(text)) throw new Error("expected " + text);
        this.at++;
    }

    primary() {
        const t = this.tokens[this.at++];
        if (t.kind === 0) return new Num(t.value);
        if (t.kind === 1) return new Var(this.slot(t.text));
        const inner = this.comparison();
        this.skip(")");
        return inner;
    }

    product() {
        let left = this.primary();
        while (this.symbol("*") || this.symbol("/") || this.symbol("%")) {
            const op = this.tokens[this.at++].text;
            left = new Bin(op, left, this.primary());
        }
        return left;
    }

    sum() {
        let left = this.product();
        while (this.symbol("+")) {
            this.at++;
            left = new Bin("+", left, this.product());
        }
        return left;
    }

    comparison() {
        const left = this.sum();
        if (this.symbol("<")) { this.at++; return new Bin("<", left, this.sum()); }
        if (this.symbol("==")) { this.at++; return new Bin("=", left, this.sum()); }
        return left;
    }

    block() {
        this.skip("{");
        const out = [];
        while (!this.symbol("}")) out.push(this.statement());
        this.skip("}");
        return out;
    }

    statement() {
        const t = this.tokens[this.at++];
        if (t.text === "while") {
            const test = this.comparison();
            return new While(test, this.block());
        }
        if (t.text === "if") {
            const test = this.comparison();
            const yes = this.block();
            let otherwise = [];
            if (this.tokens[this.at].kind === 1 && this.tokens[this.at].text === "else") {
                this.at++;
                otherwise = this.block();
            }
            return new If(test, yes, otherwise);
        }
        const target = this.slot(t.text);
        this.skip("=");
        const value = this.comparison();
        this.skip(";");
        return new Assign(target, value);
    }

    program() {
        const out = [];
        while (this.tokens[this.at].kind !== 3) out.push(this.statement());
        return out;
    }
}

function source(size) {
    const text = [];
    for (let v = 0; v < 16; v++) text.push(`v${v} = ${v + 1};\n`);
    text.push(`n = 0;\nwhile n < ${size} {\n`);
    let x = 1;
    const div = (p, q) => Math.floor(p / q);
    for (let i = 0; i < 120; i++) {
        x = x * 48271 % 2147483647;
        const a = x % 16, b = div(x, 16) % 16, c = div(x, 256) % 16, k = div(x, 4096) % 97 + 2;
        switch (div(x, 1048576) % 4) {
            case 0:
                text.push(`v${a} = (v${b} * ${k} + v${c}) % 9973;\n`);
                break;
            case 1: {
                const test = k % 2 === 0 ? "<" : "==";
                text.push(`if v${b} ${test} v${c} { v${a} = (v${a} + ${k}) % 9973; } else { v${a} = (v${a} * 3 + v${b}) % 9973; }\n`);
                break;
            }
            case 2:
                text.push(`v${a} = (v${b} + v${c} * v${c} + ${k}) % 9973;\n`);
                break;
            default:
                text.push(`t = 0; while t < ${k % 5 + 1} { t = t + 1; v${a} = (v${a} + v${b} / (t + 1) + t) % 9973; }\n`);
        }
    }
    text.push("n = n + 1;\n}\n");
    return text.join("");
}

const size = process.argv.length > 2 ? parseInt(process.argv[2]) : 1000;
const all = tokens(source(size));
const parser = new Parser(all);
const program = parser.program();
const env = new Array(parser.names.size).fill(0);
for (const s of program) s.run(env);
let sum = 0;
for (let v = 0; v < 16; v++) sum = (sum * 31 + env[parser.names.get(`v${v}`)]) % 1000000007;
console.log(`${all.length} ${sum}`);

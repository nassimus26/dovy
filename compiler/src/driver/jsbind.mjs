// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The bindings of `import js` (chapter 23.5), for both compilers. Reads a
// request as JSON from its input and writes the answer as JSON:
//
//   { "do": "bind", "imports": [{ target, package, from }], "npm": dir,
//     "out": dir }
//       from: the directory of the file with the import.
//       Copies each module, and what it imports, into `out/modules`, writes
//       `out/<package>.dovy`, and gives { modules: [file], files: [file] }:
//       the modules to load first, and every file copied.
//   { "do": "install", "dependencies": { name: range }, "locked": [...],
//     "npm": dir, "offline": bool }
//       Installs from npm into `npm/node_modules` and gives { locked }: a
//       list of { name, version, source, checksum }.
//   { "do": "find", "name": "chart.js@4" }
//       Gives { name, version, types }: the newest version of a package
//       that fits, and the package with its types when it has none itself.
//
// What cannot be done is { error }.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

class Refused extends Error {}
const refuse = (text) => {
  throw new Refused(text);
};

// ------------------------------------------------------------ JavaScript

/** The tokens of a JavaScript or TypeScript text: `{ kind, text, at, end,
 * doc }`, with kind `name`, `text` (a string literal, `value` its value),
 * `number`, `template`, `regex` or `sign`. */
function tokens(source) {
  const out = [];
  let i = 0, doc = "";
  const push = (kind, end, more) => {
    out.push({ kind, text: source.slice(i, end), at: i, end, doc, ...more });
    doc = "";
    i = end;
  };
  // Whether a `/` here starts a regular expression, not a division.
  const starts = () => {
    const last = out.at(-1);
    if (!last) return true;
    if (last.kind === "sign") return !/^[)\]}]$/.test(last.text);
    return last.kind === "name" && /^(return|typeof|case|in|of|delete|void|throw|new|else|do|instanceof|yield|await)$/.test(last.text);
  };
  const template = (at) => {
    let j = at + 1;
    while (j < source.length && source[j] !== "`") {
      if (source[j] === "\\") j += 2;
      else if (source.startsWith("${", j)) {
        let depth = 1;
        j += 2;
        while (j < source.length && depth > 0) {
          const c = source[j];
          if (c === "`") j = template(j);
          else if (c === '"' || c === "'") j = quoted(j);
          else {
            if (c === "{") depth++;
            if (c === "}") depth--;
            j++;
          }
        }
      } else j++;
    }
    return j + 1;
  };
  const quoted = (at) => {
    let j = at + 1;
    while (j < source.length && source[j] !== source[at]) j += source[j] === "\\" ? 2 : 1;
    return j + 1;
  };
  while (i < source.length) {
    const c = source[i];
    if (/\s/.test(c)) i++;
    else if (source.startsWith("//", i) || (i === 0 && source.startsWith("#!"))) {
      const end = source.indexOf("\n", i);
      i = end < 0 ? source.length : end;
    } else if (source.startsWith("/*", i)) {
      const end = source.indexOf("*/", i + 2);
      const stop = end < 0 ? source.length : end + 2;
      if (source[i + 2] === "*") doc = source.slice(i, stop);
      i = stop;
    } else if (c === '"' || c === "'") {
      const end = quoted(i);
      let value = source.slice(i + 1, end - 1);
      if (value.includes("\\")) {
        value = value.replace(/\\(u\{[^}]*\}|u.{4}|x..|[^])/g, (_, e) => {
          if (e[0] === "u" || e[0] === "x") return String.fromCodePoint(parseInt(e.replace(/[ux{}]/g, ""), 16));
          return { n: "\n", t: "\t", r: "\r", 0: "\0", "\n": "" }[e] ?? e;
        });
      }
      push("text", end, { value });
    } else if (c === "`") push("template", template(i));
    else if (/[\p{L}\p{Nl}_$#]/u.test(c) || c === "\\") {
      let j = i + 1;
      while (j < source.length && /[\p{L}\p{Nl}\p{Nd}\p{Mn}\p{Mc}_$\u200c\u200d]/u.test(source[j])) j++;
      push("name", j);
    } else if (/[0-9]/.test(c) || (c === "." && /[0-9]/.test(source[i + 1] ?? ""))) {
      let j = i + 1;
      while (j < source.length && (/[0-9a-zA-Z_.]/.test(source[j]) || (/[+-]/.test(source[j]) && /[eE]/.test(source[j - 1]) && !/^0x/i.test(source.slice(i, i + 2))))) j++;
      push("number", j);
    } else if (c === "/" && starts()) {
      let j = i + 1, inside = false;
      while (j < source.length && (source[j] !== "/" || inside) && source[j] !== "\n") {
        if (source[j] === "\\") j++;
        else if (source[j] === "[") inside = true;
        else if (source[j] === "]") inside = false;
        j++;
      }
      j++;
      while (/[a-z]/.test(source[j] ?? "")) j++;
      push("regex", j);
    } else push("sign", i + (source.startsWith("...", i) ? 3 : source.startsWith("=>", i) ? 2 : 1));
  }
  return out;
}

/** The string literals of a module that name other modules. */
function specifiers(list) {
  const out = [];
  for (let i = 0; i < list.length; i++) {
    const t = list[i], next = list[i + 1];
    if (t.kind !== "name" || list[i - 1]?.text === "." || !next) continue;
    if (t.text === "import") {
      if (next.kind === "text") out.push(next);
      else if (next.text === "(" && list[i + 2]?.kind === "text" && /^[),]$/.test(list[i + 3]?.text ?? "")) out.push(list[i + 2]);
    } else if (t.text === "from" && next.kind === "text") {
      // `import a from "x"` or `export { a } from "x"`: a name, a `}` or a
      // `*` comes before.
      const before = list[i - 1];
      if (before && (before.text === "}" || before.text === "*" || before.kind === "name")) out.push(next);
    }
  }
  return out;
}

const isFile = (p) => fs.statSync(p, { throwIfNoEntry: false })?.isFile() ?? false;
const readJson = (p) => JSON.parse(fs.readFileSync(p, "utf8"));

/** The package of a bare specifier and the path inside it. */
function splitName(name) {
  const parts = name.split("/");
  const n = name.startsWith("@") ? 2 : 1;
  return [parts.slice(0, n).join("/"), parts.slice(n).join("/")];
}

/** What a package's `exports` gives for `sub` (`.` or `./x`) under
 * `conditions`: a path inside the package. */
function exported(exports_, sub, conditions) {
  const pick = (e) => {
    if (typeof e === "string") return e;
    if (Array.isArray(e)) return e.map(pick).find(Boolean);
    if (e && typeof e === "object") {
      for (const key of Object.keys(e)) {
        if (key === "default" || conditions.includes(key)) {
          const found = pick(e[key]);
          if (found) return found;
        }
      }
    }
    return undefined;
  };
  if (exports_ === null || typeof exports_ !== "object" || Array.isArray(exports_) || !Object.keys(exports_).some((k) => k.startsWith("."))) {
    return sub === "." ? pick(exports_) : undefined;
  }
  if (sub in exports_) return pick(exports_[sub]);
  let best;
  for (const key of Object.keys(exports_)) {
    const star = key.indexOf("*");
    if (star < 0) continue;
    const [a, b] = [key.slice(0, star), key.slice(star + 1)];
    if (sub.startsWith(a) && sub.endsWith(b) && sub.length >= a.length + b.length && (!best || a.length > best.a.length)) {
      best = { a, key, inner: sub.slice(a.length, sub.length - b.length) };
    }
  }
  return best && pick(exports_[best.key])?.replaceAll("*", best.inner);
}

/** The directory of the package `name` seen from the file `from`, or the
 * project's. */
function packageDir(name, from, npm) {
  for (let d = path.dirname(from); ; d = path.dirname(d)) {
    const at = path.join(d, "node_modules", name);
    if (isFile(path.join(at, "package.json"))) return at;
    if (d === path.dirname(d)) break;
  }
  const at = path.join(npm, "node_modules", name);
  return isFile(path.join(at, "package.json")) ? at : undefined;
}

/** `p` as a file: with an extension, or a directory's index. */
const withExtension = (p, extensions) =>
  isFile(p) ? p : extensions.flatMap((e) => [p + e, path.join(p, "index" + e)]).find(isFile);

/** The file of JavaScript that `target` names, from the file `from`. */
function resolve(target, from, npm) {
  if (/^\.{0,2}\//.test(target)) {
    return withExtension(path.resolve(path.dirname(from), target), [".js", ".mjs"]) ??
      refuse(`there is no module \`${target}\` in ${path.dirname(from)}`);
  }
  const [name, inside] = splitName(target);
  const dir = packageDir(name, from, npm);
  if (!dir) refuse(`the npm package \`${name}\` is not in [js-dependencies]; add it with \`dovy add --js ${name}\``);
  const about = readJson(path.join(dir, "package.json"));
  let file;
  if (about.exports !== undefined) {
    file = exported(about.exports, inside ? `./${inside}` : ".", ["browser", "module", "import"]);
    if (!file) refuse(`the npm package \`${name}\` does not export \`${target}\` for a page`);
  } else if (inside) file = inside;
  else file = (typeof about.browser === "string" && about.module === undefined && about.type === "module" ? about.browser : about.module) ?? about.main ?? "index.js";
  const found = withExtension(path.join(dir, file), [".js", ".mjs"]);
  if (!found) refuse(`the npm package \`${name}\` has no file ${file}`);
  if (!isModule(found, about)) {
    refuse(`the npm package \`${name}\` has only a CommonJS build, which a page cannot load; look for an ES module build of it, such as \`${name}-es\``);
  }
  return found;
}

/** Whether a package's file is an ES module, by what it says or holds. */
function isModule(file, about) {
  if (file.endsWith(".mjs")) return true;
  if (file.endsWith(".cjs")) return false;
  if (about.type === "module") return true;
  const list = tokens(fs.readFileSync(file, "utf8"));
  let depth = 0;
  return list.some((t, i) => {
    if (/^[{([]$/.test(t.text)) depth++;
    if (/^[})\]]$/.test(t.text)) depth--;
    return depth === 0 && (t.text === "export" || t.text === "import") && list[i - 1]?.text !== "." && list[i + 1]?.text !== "(";
  });
}

/** Copies modules with all they import. */
class Modules {
  constructor(npm, out) {
    this.npm = npm;
    this.out = out;
    this.names = new Map();
    this.taken = new Set();
  }

  /** The name of the copy of `file`. */
  add(file) {
    file = fs.realpathSync(file);
    const known = this.names.get(file);
    if (known) return known;
    const inside = file.split(`${path.sep}node_modules${path.sep}`).pop().replaceAll(path.sep, "/");
    const base = (inside === file.replaceAll(path.sep, "/") ? path.basename(file) : inside).replace(/[^A-Za-z0-9._/-]/g, "_").replaceAll("/", "-");
    let name = base;
    for (let n = 2; this.taken.has(name); n++) name = base.replace(/(\.[a-z]+)?$/, `-${n}$1`);
    this.taken.add(name);
    this.names.set(file, name);
    let source = fs.readFileSync(file, "utf8");
    if (!file.endsWith(".json")) {
      const list = tokens(source);
      let text = "", at = 0;
      for (const t of specifiers(list)) {
        if (/^(https?|data|blob):/.test(t.value)) continue;
        const copy = this.add(resolve(t.value, file, this.npm));
        text += source.slice(at, t.at) + JSON.stringify(`./${copy}`);
        at = t.end;
      }
      source = text + source.slice(at);
      // What bundlers fill in, in the packages written for them.
      source = source.replace(/\bprocess\.env\.NODE_ENV\b/g, '"production"');
    }
    writeNew(path.join(this.out, name), source);
    return name;
  }
}

function writeNew(file, text) {
  if (isFile(file) && fs.readFileSync(file, "utf8") === text) return;
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
}

// ------------------------------------------------------------ declarations

/** Reads the declarations of a `.d.ts` file. A type is `{ is, … }`:
 * `name` (name, args), `union` (of), `text` (a literal), `list` (of),
 * `function` (params, result), `object` (members) or `other`. */
class Declarations {
  constructor(source) {
    this.list = tokens(source);
    this.i = 0;
    /** Declared names, and what the module exports: `as` to `name`. */
    this.types = new Map();
    this.values = new Map();
    this.exports = new Map();
    this.stars = [];
    this.imports = new Map();
    this.body(true);
    this.pairs();
  }
  /** `interface X` beside `var X: { new(): X }` is a class. */
  pairs() {
    for (const [name, t] of this.types) {
      const made = this.values.get(name)?.type?.members;
      if (t.is !== "interface" || !made?.makes) continue;
      const [first, ...overloads] = made.makes;
      t.is = "class";
      t.members.push({ doc: "", name: "constructor", is: "method", ...first, overloads });
      for (const m of made) if (m.name !== "prototype" && !m.optional) t.members.push({ ...m, static: true });
      this.values.delete(name);
    }
  }
  get t() { return this.list[this.i] ?? { kind: "end", text: "", doc: "" }; }
  peek(n = 1) { return this.list[this.i + n] ?? { kind: "end", text: "", doc: "" }; }
  is(text) { return this.t.kind !== "text" && this.t.text === text; }
  eat(text) { return this.is(text) && (this.i++, true); }
  need(text) { if (!this.eat(text)) throw new SyntaxError(`expected ${text}, found ${this.t.text}`); }
  name() {
    if (this.t.kind !== "name" && this.t.kind !== "text") throw new SyntaxError(`expected a name, found ${this.t.text}`);
    const t = this.list[this.i++];
    return t.kind === "text" ? t.value : t.text;
  }
  /** Past the end of a statement that is not understood. */
  skip() {
    let depth = 0;
    while (this.t.kind !== "end") {
      const text = this.t.kind === "text" ? "" : this.t.text;
      if (depth === 0 && text === "}") return;
      this.i++;
      if (/^[{([]$/.test(text)) depth++;
      if (/^[})\]]$/.test(text) && --depth === 0 && text === "}") {
        this.eat(";");
        return;
      }
      if (depth === 0 && text === ";") return;
    }
  }

  body(top) {
    while (this.t.kind !== "end" && !this.is("}")) {
      const at = this.i;
      try {
        this.statement(top);
      } catch (e) {
        if (!(e instanceof SyntaxError)) throw e;
        this.i = at;
        this.skip();
      }
      if (this.i === at) this.i++;
    }
  }

  statement(top) {
    const doc = this.t.doc;
    if (this.eat(";")) return;
    if (this.is("import")) {
      this.i++;
      if (this.t.kind === "text") return void this.i++;
      this.eat("type");
      const names = [];
      if (this.t.kind === "name" && !this.is("from")) names.push(["default", this.name()]), this.eat(",");
      if (this.eat("*")) this.need("as"), names.push(["*", this.name()]);
      else if (this.eat("{")) {
        while (!this.eat("}")) {
          if (this.is("type") && this.peek().text !== "," && this.peek().text !== "}" && this.peek().text !== "as") this.i++;
          const from = this.name();
          names.push([from, this.eat("as") ? this.name() : from]);
          this.eat(",");
        }
      }
      this.need("from");
      const from = this.t.value;
      this.i++;
      for (const [name, as] of names) this.imports.set(as, { from, name });
      this.eat(";");
      return;
    }
    let shown = false, asDefault = false;
    if (this.eat("export")) {
      shown = true;
      if (this.eat("*")) {
        const as = this.eat("as") ? this.name() : null;
        this.need("from");
        if (!as) this.stars.push(this.t.value);
        this.i++;
        this.eat(";");
        return;
      }
      if (this.is("type") && this.peek().text === "{") this.i++;
      if (this.eat("{")) {
        const names = [];
        while (!this.eat("}")) {
          if (this.is("type") && this.peek().text !== "," && this.peek().text !== "}" && this.peek().text !== "as") this.i++;
          const name = this.name();
          names.push([name, this.eat("as") ? this.name() : name]);
          this.eat(",");
        }
        const from = this.eat("from") ? this.list[this.i++].value : undefined;
        for (const [name, as] of names) this.exports.set(as, { name, from });
        this.eat(";");
        return;
      }
      if (this.eat("=")) {
        this.exports.set("default", { name: this.name() });
        this.eat(";");
        return;
      }
      if (this.eat("as")) return this.skip();
      if (this.eat("default")) {
        asDefault = true;
        if (this.t.kind === "name" && !/^(abstract|class|function|interface|async|declare)$/.test(this.t.text)) {
          this.exports.set("default", { name: this.name() });
          this.eat(";");
          return;
        }
      }
    }
    while (this.is("declare") || this.is("abstract") || this.is("async")) this.i++;
    const add = (map, name, what) => {
      const own = name || "default";
      if (map === this.values && what.is === "function" && map.has(own)) map.get(own).overloads.push(what);
      else if (map === this.types && map.has(own) && what.members && map.get(own).members) map.get(own).members.push(...what.members);
      else map.set(own, { doc, ...what });
      if (shown || (top && !this.isModule())) this.exports.set(asDefault ? "default" : own, { name: own });
    };
    if (this.eat("function")) {
      const name = this.is("(") || this.is("<") ? "" : this.name();
      const f = this.signature();
      this.eat(";");
      return add(this.values, name, { is: "function", overloads: [], ...f });
    }
    if (this.eat("class")) {
      const name = this.is("{") || this.is("extends") || this.is("implements") ? "" : this.name();
      const generics = this.generics();
      const parent = this.eat("extends") ? this.type() : null;
      if (this.eat("implements")) do this.type(); while (this.eat(","));
      return add(this.types, name, { is: "class", generics, parents: parent ? [parent] : [], members: this.members() });
    }
    if (this.is("interface") && this.peek().kind === "name") {
      this.i++;
      const name = this.name(), generics = this.generics(), parents = [];
      if (this.eat("extends")) do parents.push(this.type()); while (this.eat(","));
      return add(this.types, name, { is: "interface", generics, parents, members: this.members() });
    }
    if (this.is("type") && this.peek().kind === "name") {
      this.i++;
      const name = this.name(), generics = this.generics();
      this.need("=");
      const type = this.type();
      this.eat(";");
      return add(this.types, name, { is: "alias", generics, type });
    }
    if (this.is("const") && this.peek().text === "enum") this.i++;
    if (this.is("enum") && this.peek().kind === "name") {
      this.i++;
      const name = this.name(), members = [];
      this.need("{");
      while (!this.eat("}")) {
        members.push(this.name());
        while (!this.is(",") && !this.is("}")) this.i++;
        this.eat(",");
      }
      return add(this.types, name, { is: "enum", names: members });
    }
    if (this.eat("const") || this.eat("let") || this.eat("var")) {
      do {
        const name = this.name();
        let type = { is: "other" };
        if (this.eat(":")) type = this.type();
        else if (this.eat("=")) type = { is: "name", name: { number: "number", text: "string" }[this.t.kind] ?? "boolean", args: [] }, this.i++;
        add(this.values, name, { is: "value", type });
      } while (this.eat(","));
      this.eat(";");
      return;
    }
    if ((this.is("namespace") || this.is("module")) && this.peek().kind !== "sign") {
      this.i += 2;
      while (this.eat(".")) this.i++;
      // Types a namespace holds are not bound.
      return this.skip();
    }
    if (this.eat("global")) return this.skip();
    this.skip();
  }
  isModule() {
    return (this.module ??= this.list.some((t, i) => (t.text === "export" || t.text === "import") && t.kind === "name" && (i === 0 || /^[;}]$/.test(this.list[i - 1].text) || this.list[i - 1].kind === "text")));
  }

  /** `<T, U extends V = W>`: the names. */
  generics() {
    // The names, and what each stands for: its default, or its bound.
    const names = [];
    names.bounds = {};
    if (!this.eat("<")) return names;
    while (!this.eat(">")) {
      if (this.is("const") || this.is("in") || this.is("out")) this.i++;
      const name = this.name();
      names.push(name);
      if (this.eat("extends")) names.bounds[name] = this.type();
      if (this.eat("=")) names.bounds[name] = this.type();
      this.eat(",");
    }
    return names;
  }

  signature() {
    const generics = this.generics();
    const params = this.params();
    const result = this.eat(":") ? this.result() : { is: "other" };
    return { generics, params, result };
  }
  result() {
    // `x is T` and `asserts x`.
    if (this.is("asserts") && this.peek().kind === "name") {
      this.i += 2;
      if (this.eat("is")) this.type();
      return { is: "name", name: "void", args: [] };
    }
    if (this.t.kind === "name" && this.peek().text === "is") {
      this.i += 2;
      this.type();
      return { is: "name", name: "boolean", args: [] };
    }
    return this.type();
  }
  params() {
    this.need("(");
    const out = [];
    while (!this.eat(")")) {
      const rest = this.eat("...");
      let name = "options";
      if (this.is("{") || this.is("[")) this.balanced();
      else name = this.name();
      const optional = this.eat("?");
      const type = this.eat(":") ? this.type() : { is: "other" };
      out.push({ name, optional, rest, type });
      if (!this.is(")")) this.need(",");
    }
    return out;
  }
  balanced() {
    let depth = 0;
    do {
      const text = this.t.kind === "text" ? "" : this.t.text;
      if (/^[{([]$/.test(text)) depth++;
      if (/^[})\]]$/.test(text)) depth--;
      if (this.t.kind === "end") throw new SyntaxError("unclosed");
      this.i++;
    } while (depth > 0);
  }

  /** The members of a class or an object type. */
  members() {
    const out = [];
    this.need("{");
    while (!this.eat("}")) {
      if (this.eat(";") || this.eat(",")) continue;
      const doc = this.t.doc;
      const m = { doc, static: false, hidden: false, readonly: false };
      for (;;) {
        const next = this.peek();
        const alone = next.kind === "sign" && /^[:;,?(<}=!]$/.test(next.text);
        if (alone || !/^(static|public|private|protected|readonly|abstract|declare|override|async|get|set|accessor)$/.test(this.t.text) || this.t.kind !== "name") break;
        const word = this.t.text;
        this.i++;
        if (word === "static") m.static = true;
        if (word === "private" || word === "protected") m.hidden = true;
        if (word === "readonly") m.readonly = true;
        if (word === "get") m.accessor = "get";
        if (word === "set") m.accessor = "set";
      }
      if (this.eat("-") || this.eat("+")) continue;
      if (this.is("[")) {
        // An index signature, a computed name or a mapped type.
        const numbers = this.peek(2).text === ":" && this.peek(3).text === "number";
        this.balanced();
        this.eat("?");
        if (this.is("(") || this.is("<")) this.signature();
        else if (this.eat(":")) numbers ? (out.items = this.type()) : (out.index = this.type());
        else if (this.eat("-") || this.eat("+")) this.eat("?"), this.eat(":") && this.type();
        continue;
      }
      if (this.is("(") || this.is("<")) {
        out.call = this.signature();
        continue;
      }
      if (this.is("new") && /^[(<]$/.test(this.peek().text)) {
        this.i++;
        (out.makes ??= []).push(this.signature());
        continue;
      }
      if (this.t.kind === "number") this.i++, (m.hidden = true);
      else m.name = this.name();
      if (m.name?.startsWith("#")) m.hidden = true;
      m.optional = this.eat("?");
      this.eat("!");
      if (this.is("(") || this.is("<")) {
        const f = this.signature();
        if (m.accessor === "get") Object.assign(m, { is: "value", type: f.result, readonly: true });
        else if (m.accessor === "set") Object.assign(m, { is: "value", type: f.params[0].type });
        else Object.assign(m, { is: "method", ...f });
      } else {
        m.is = "value";
        m.type = { is: "other" };
        if (this.eat(":")) m.type = this.type();
        else if (this.eat("=")) m.type = { is: "name", name: { number: "number", text: "string" }[this.t.kind] ?? "boolean", args: [] }, this.i++;
      }
      if (!m.hidden) out.push(m);
    }
    return out;
  }

  type() {
    const t = this.union();
    if (this.is("extends") && !this.noConditional) {
      // A conditional type.
      this.i++;
      this.noConditional = true;
      this.union();
      this.noConditional = false;
      this.need("?");
      this.type();
      this.need(":");
      this.type();
      return { is: "other" };
    }
    return t;
  }
  union() {
    this.eat("|");
    const of = [this.intersection()];
    while (this.eat("|")) of.push(this.intersection());
    return of.length === 1 ? of[0] : { is: "union", of };
  }
  intersection() {
    this.eat("&");
    let t = this.suffixed();
    const of = [t];
    while (this.eat("&")) of.push(this.suffixed());
    return of.length === 1 ? t : { is: "both", of };
  }
  suffixed() {
    let t = this.primary();
    while (this.is("[")) {
      this.i++;
      if (this.eat("]")) t = { is: "list", of: t };
      else {
        this.type();
        this.need("]");
        t = { is: "other" };
      }
    }
    return t;
  }
  primary() {
    const t = this.t;
    if (t.kind === "text") return this.i++, { is: "text", text: t.value };
    if (t.kind === "template") return this.i++, { is: "name", name: "string", args: [] };
    if (t.kind === "number") return this.i++, { is: "name", name: "number", args: [] };
    if (this.eat("-")) return this.i++, { is: "name", name: "number", args: [] };
    if (this.is("abstract") && this.peek().text === "new") this.i++;
    if (this.is("new") && /^[(<]$/.test(this.peek().text)) {
      this.i++;
      this.generics();
      this.params();
      this.need("=>");
      this.type();
      return { is: "other" };
    }
    if (this.is("<") || (this.is("(") && this.isFunction())) {
      const generics = this.generics();
      const params = this.params();
      this.need("=>");
      return { is: "function", generics, params, result: this.result() };
    }
    if (this.eat("(")) {
      const inner = this.type();
      this.need(")");
      return inner;
    }
    if (this.is("{")) return { is: "object", members: this.members() };
    if (this.is("[")) return this.balanced(), { is: "other" };
    if (/^(keyof|unique|infer)$/.test(t.text) && this.peek().kind !== "sign") {
      this.i++;
      this.suffixed();
      return { is: "other", key: t.text === "keyof" };
    }
    if (t.text === "readonly") return this.i++, this.suffixed();
    if (t.text === "typeof") {
      this.i += 2;
      while (this.eat(".")) this.i++;
      if (this.is("<")) this.args();
      return { is: "other", own: true };
    }
    if (t.text === "import" && this.peek().text === "(") {
      this.i++;
      this.balanced();
      while (this.eat(".")) this.i++;
      if (this.is("<")) this.args();
      return { is: "other" };
    }
    if (t.text === "true" || t.text === "false") return this.i++, { is: "name", name: "boolean", args: [] };
    let name = this.name();
    while (this.eat(".")) name += `.${this.name()}`;
    return { is: "name", name, args: this.is("<") ? this.args() : [] };
  }
  args() {
    const out = [];
    this.need("<");
    while (!this.eat(">")) {
      out.push(this.type());
      if (!this.is(">")) this.need(",");
    }
    return out;
  }
  /** Whether the `(` here starts a function type's parameters. */
  isFunction() {
    const at = this.i;
    try {
      this.balanced();
      return this.is("=>");
    } catch {
      return false;
    } finally {
      this.i = at;
    }
  }
}

/** The `.d.ts` file that a specifier in the file `from` names. */
function declarationsOf(target, from, npm) {
  if (/^\.{0,2}\//.test(target)) {
    const p = path.resolve(path.dirname(from), target);
    return [p.replace(/(?<!\.d)\.(m?)ts$/, ".d.$1ts"), p.replace(/\.(m?)js$/, ".d.$1ts"), p + ".d.ts", p + ".d.mts", path.join(p, "index.d.ts"), p].find((f) => /\.d\.m?ts$/.test(f) && isFile(f));
  }
  const [name, inside] = splitName(target);
  const dir = packageDir(name, from, npm);
  if (dir) {
    const about = readJson(path.join(dir, "package.json"));
    let file = about.exports !== undefined ? exported(about.exports, inside ? `./${inside}` : ".", ["types", "browser", "module", "import"]) : undefined;
    if (file && !/\.d\.m?ts$/.test(file)) file = file.replace(/\.(m?)js$/, ".d.$1ts");
    if (!file || !isFile(path.join(dir, file))) file = inside ? `${inside.replace(/\.m?js$/, "")}.d.ts` : (about.types ?? about.typings ?? "index.d.ts");
    const found = declarationsOf("./" + file, path.join(dir, "x"), npm);
    if (found) return found;
  }
  const typed = `@types/${name.replace(/^@/, "").replace("/", "__")}`;
  if (!name.startsWith("@types/") && packageDir(typed, from, npm)) return declarationsOf(inside ? `${typed}/${inside}` : typed, from, npm);
}

/** The declarations of a module with those of the modules it takes from. */
class Library {
  constructor(npm) {
    this.npm = npm;
    this.files = new Map();
  }
  file(at) {
    let d = this.files.get(at);
    if (!d) this.files.set(at, (d = new Declarations(fs.readFileSync(at, "utf8")))), (d.at = at);
    return d;
  }
  other(from, d) {
    const at = declarationsOf(from, d.at, this.npm);
    return at && this.file(at);
  }
  /** Where the name `name`, used in `d`, is declared: `[file, name]`. */
  find(name, d, depth = 0) {
    if (d.types.has(name) || d.values.has(name)) return [d, name];
    const i = d.imports.get(name);
    if (!i || i.name === "*" || depth > 20) return undefined;
    const o = this.other(i.from, d);
    return o && this.exportOf(i.name, o, depth + 1);
  }
  exportOf(name, d, depth = 0) {
    if (depth > 20) return undefined;
    const e = d.exports.get(name);
    if (e) {
      if (!e.from) return this.find(e.name, d, depth + 1);
      const o = this.other(e.from, d);
      return o && this.exportOf(e.name, o, depth + 1);
    }
    for (const s of d.stars) {
      const o = this.other(s, d);
      const found = o && this.exportOf(name, o, depth + 1);
      if (found) return found;
    }
  }
  /** Every exported name: `[as, [file, name]]`. */
  all(d, seen = new Set()) {
    if (seen.has(d)) return [];
    seen.add(d);
    const out = new Map();
    for (const as of d.exports.keys()) {
      const found = this.exportOf(as, d);
      if (found) out.set(as, found);
    }
    for (const s of d.stars) {
      const o = this.other(s, d);
      if (o) for (const [as, found] of this.all(o, seen)) if (as !== "default" && !out.has(as)) out.set(as, found);
    }
    return [...out];
  }
}

// ---------------------------------------------------------------- bindings

const KEYWORDS = new Set("and as assert async await break class const continue else enum extend false for fun if import in inout internal is let match mut not null or override protected pub return self Self static super then trait true unsafe var weak where while".split(" "));
/** Names of the language that a package can't declare, and those a binding uses. */
const BUILT_IN = new Set("Bool Bytes Char Int UInt List Map Result String Unit Never Js JsError ToJs print require fail jsbridge jsFunction jsUndefined f16 f32 f64 bf16 i8 i16 i32 i64 i128 u8 u16 u32 u64 u128".split(" "));
const local = (name) => {
  const clean = name.replace(/[^\p{L}\p{Nd}_]/gu, "_").replace(/^(?=\p{Nd})/u, "_");
  return KEYWORDS.has(clean) ? clean + "_" : clean;
};
const lower = (name) => name[0].toLowerCase() + name.slice(1);
const quoted = (text) => JSON.stringify(text).replaceAll("$", "\\$");
/** A documentation comment of TypeScript as Dovy's. */
function docs(doc, indent) {
  if (!doc) return "";
  const lines = doc.slice(3, -2).split("\n").map((l) => l.replace(/^\s*\*? ?/, "").trimEnd());
  const kept = [];
  for (const l of lines) {
    if (/^\s*@/.test(l)) break;
    kept.push(l);
  }
  while (kept.length && !kept[0].trim()) kept.shift();
  while (kept.length && !kept.at(-1).trim()) kept.pop();
  return kept.map((l) => `${indent}///${l ? " " + l : ""}\n`).join("");
}

/** Writes the binding of one module. */
class Binding {
  constructor(library, target, file, shown) {
    Object.assign(this, { library, target, file, shown });
    this.classes = new Map();
    this.taken = new Set(["module_"]);
    this.out = "";
    this.queue = [];
    this.fields = new Map();
    /** The superclass of a class, and the names it has. */
    this.parents = new Map();
    this.names = new Map();
    this.above = new Map();
    /** What the type parameters in scope stand for. */
    this.vars = new Map();
    this.extended = new Set();
  }

  /** The Dovy type of a TypeScript type: `{ is, … }` with `is` one of
   * `f64 Int String Bool Unit Bytes Js List Map Option Promise Function
   * Class Data`. */
  type(t, d, depth = 0) {
    const js = { is: "Js" };
    if (!t || depth > 12) return js;
    const go = (x) => this.type(x, d, depth + 1);
    if (t.is === "both") {
      const parts = t.of.filter((x) => !x.own);
      return parts.length === 1 ? go(parts[0]) : js;
    }
    if (t.is === "made") return t.type;
    if (t.is === "text") return { is: "String" };
    if (t.is === "list") return { is: "List", of: go(t.of) };
    if (t.is === "function") {
      const params = t.params.filter((p) => p.name !== "this");
      if (t.generics.length || params.some((p) => p.rest)) return js;
      // What a handler gives is not looked at.
      const any = t.result.is === "name" && /^(any|unknown)$/.test(t.result.name);
      const result = any && params.length < t.params.length ? { is: "Unit" } : go(t.result);
      return { is: "Function", params: params.map((p) => (p.optional ? this.option(go(p.type)) : go(p.type))), result };
    }
    if (t.is === "union") {
      const none = (x) => x.is === "name" && /^(null|undefined|void)$/.test(x.name);
      const rest = t.of.filter((x) => !none(x)).map(go);
      if (rest.length === 0) return { is: "Unit" };
      const same = rest.every((x) => JSON.stringify(x, short) === JSON.stringify(rest[0], short));
      const one = same ? rest[0] : js;
      return rest.length < t.of.length ? this.option(one) : one;
    }
    if (t.is === "object") {
      const index = t.members.index;
      if (index && t.members.length === 0) return { is: "Map", of: go(index) };
      return js;
    }
    if (t.is !== "name") return js;
    if (t.name === "this") return this.self ?? js;
    if (this.vars.has(t.name)) {
      const bound = this.vars.get(t.name);
      return bound && depth < 6 ? go(bound) : js;
    }
    const of = t.args[0];
    switch (t.name) {
      case "number": return { is: "f64" };
      case "bigint": return { is: "Int" };
      case "string": return { is: "String" };
      case "boolean": return { is: "Bool" };
      case "void": case "undefined": case "null": case "never": return { is: "Unit" };
      case "Uint8Array": case "ArrayBuffer": case "Uint8ClampedArray": return { is: "Bytes" };
      case "EventListenerOrEventListenerObject": return go({ is: "name", name: "EventListener", args: [] });
      case "NodeListOf": case "HTMLCollectionOf":
      case "Array": case "ReadonlyArray": return of ? { is: "List", of: go(of) } : js;
      case "Promise": case "PromiseLike": return of ? { is: "Promise", of: go(of) } : js;
      case "Readonly": case "Awaited": case "NonNullable": return of ? go(of) : js;
      case "Record": return t.args.length === 2 && go(of).is === "String" ? { is: "Map", of: go(t.args[1]) } : js;
    }
    const found = this.library.find(t.name, d);
    if (!found && DOM.has(t.name) && !this.only) return (this.usesDom = true), { is: "Class", name: `dom.${t.name}`, dom: true };
    if (!found) return js;
    const [at, name] = found;
    const decl = at.types.get(name);
    if (!decl) return js;
    if (decl.is === "alias") {
      if (decl.type.is === "object" && !decl.type.members.index && !decl.type.members.call) return this.named(at, name, { ...decl, members: decl.type.members, parents: [] });
      return this.type(decl.type, at, depth + 1);
    }
    if (decl.is === "enum") return js;
    if (decl.members.call && decl.members.length === 0) return this.type({ is: "function", ...decl.members.call }, at, depth + 1);
    if (this.only && DOM.has(name)) return this.named(at, name, decl);
    const items = this.itemsOf(at, decl);
    if (items) return { is: "List", of: this.type(...items, depth + 1) };
    if (decl.members.index || decl.members.call) return js;
    return this.named(at, name, decl);
  }
  option(t) { return /^(Option|Unit|Js|Promise)$/.test(t.is) ? t : { is: "Option", of: t }; }

  /** The class or value that stands for a declared type, written once. */
  named(at, name, decl) {
    const known = this.classes.get(decl.members);
    if (known) return known;
    if (this.left(name, decl) || (this.only && DOM_PARTS.has(name))) return { is: "Js" };
    // Properties only, each of a type a value can hold: an object of the
    // caller's. Anything else keeps the JavaScript object.
    const own = this.allMembers(at, decl);
    const data = decl.is !== "class" && own.length > 0 && own.every(({ m }) => m.is === "value");
    let as = this.unique(local(name === "default" ? this.shown : name));
    while (data && this.taken.has(`${lower(as)}Of`)) as = this.unique(as);
    if (data) this.taken.add(`${lower(as)}Of`);
    const made = { is: data ? "Data" : "Class", name: as };
    if (data) this.fields.set(as, own);
    this.classes.set(decl.members, made);
    if (!data) {
      this.parents.set(made, this.parentOf(at, decl, made));
      this.above.set(made, () => this.classOnce(made, own, decl, at, name));
    }
    this.queue.push(() => (data ? this.data(as, own, decl) : this.above.get(made)()));
    return made;
  }
  /** What a list of another name holds, with where that is declared. */
  itemsOf(at, decl) {
    if (decl.members.items && decl.members.some((m) => m.name === "item")) return [decl.members.items, at];
    for (const p of decl.parents ?? []) {
      const found = p.is === "name" && this.library.find(p.name, at);
      const up = found && found[0].types.get(found[1]);
      const items = up?.members && this.itemsOf(found[0], up);
      if (items) return items;
    }
  }
  /** The class above another: its first parent that is one. */
  parentOf(at, decl, made) {
    for (const p of decl.parents ?? []) {
      const up = this.type(p, at);
      if (up.is !== "Class" || up.dom) continue;
      let above = up;
      while (above && above !== made) above = this.parents.get(above);
      if (!above) return up;
    }
  }
  /** Whether a value of the type has a `name` in it, or in one it has. */
  holds(t, name, seen = new Set()) {
    if (t.is === "Option") return this.holds(t.of, name, seen);
    if (t.is !== "Data") return false;
    if (t.name === name) return true;
    if (seen.has(t.name)) return false;
    seen.add(t.name);
    return this.fields.get(t.name).some(({ m, d }) => this.holds(this.type(m.type, d), name, seen));
  }
  unique(name) {
    if (BUILT_IN.has(name)) name += "_";
    let as = name;
    for (let n = 2; this.taken.has(as); n++) as = `${name}${n}`;
    this.taken.add(as);
    return as;
  }
  /** Whether a package of the page's own types is written without this one. */
  left(name, decl) {
    return !!this.only && (this.only.has(name) ? false : this.without.has(name) || decl.is === "class" || decl.members.some((m) => m.is === "method"));
  }
  /** The members of a type, its parents' first: `{ m, d }`. */
  allMembers(at, decl, depth = 0) {
    const out = [];
    if (depth < 10) {
      for (const p of decl.parents ?? []) {
        const found = p.is === "name" && this.library.find(p.name, at);
        const up = found && found[0].types.get(found[1]);
        if (up?.members && !this.left(found[1], up)) out.push(...this.allMembers(found[0], up, depth + 1).filter(({ m }) => !m.static && m.name !== "constructor"));
      }
    }
    for (const m of decl.members) {
      const same = out.findIndex((o) => o.m.name === m.name && o.m.static === m.static && o.m.is === m.is);
      if (same >= 0 && out[same].own !== decl) out.splice(same, 1);
      const before = out.find((o) => o.m.name === m.name && o.m.static === m.static);
      if (!before) out.push({ m: { ...m, overloads: [] }, d: at, own: decl });
      else if (m.is === "method" && before.m.is === "method" && before.own === decl) before.m.overloads.push(m);
    }
    return out;
  }

  dovy(t, taken) {
    switch (t.is) {
      case "List": return `List<${this.dovy(t.of)}>`;
      case "Map": return `Map<String, ${this.dovy(t.of)}>`;
      case "Option": return t.of.is === "Function" ? `(${this.dovy(t.of)})?` : `${this.dovy(t.of)}?`;
      case "Promise": return `Result<${this.dovy(t.of)}, JsError>`;
      case "Function": return `shared (${t.params.map((p) => this.dovy(p)).join(", ")}) -> ${this.dovy(t.result.is === "Promise" ? t.result.of : t.result)}`;
      case "Class": case "Data": return t.name;
      case "Js": return taken ? "any ToJs" : "Js";
      default: return t.is;
    }
  }
  /** Whether a value of the type can be given to JavaScript. */
  given(t) { return t.is === "Promise" ? false : t.is === "List" || t.is === "Map" || t.is === "Option" ? this.given(t.of) : t.is === "Function" ? t.params.every((p) => this.taken_(p)) && (t.result.is === "Promise" ? this.given(t.result.of) : this.given(t.result)) : true; }
  /** Whether one can be taken from it. */
  taken_(t) { return t.is === "Function" ? false : t.is === "List" || t.is === "Map" || t.is === "Option" || t.is === "Promise" ? this.taken_(t.of) : true; }
  safe(t, ok) { return ok.call(this, t) ? t : { is: "Js" }; }

  /** The expression that gives JavaScript the value of `e`. */
  give(t, e, n = 0) {
    const x = `x${n}`;
    switch (t.is) {
      case "Unit": return `jsbridge.ofNone(${e})`;
      case "Int": return `jsbridge.ofInt(${e})`;
      case "List": return `jsbridge.ofList(${e}) { ${x} -> ${this.give(t.of, x, n + 1)} }`;
      case "Map": return `jsbridge.ofMap(${e}) { ${x} -> ${this.give(t.of, x, n + 1)} }`;
      case "Option": return `jsbridge.ofOption(${e}) { ${x} -> ${this.give(t.of, x, n + 1)} }`;
      case "Function": {
        const args = t.params.map((p, i) => this.take(p, `a${n}.at(${i})`, "an argument of a callback", n + 1));
        const r = t.result.is === "Promise" ? t.result.of : t.result;
        const call = `${e}(${args.join(", ")})`;
        return r.is === "Unit" ? `jsFunction { a${n} ->\n        ${call}\n        null\n    }` : `jsFunction { a${n} -> ${this.give(r, call, n + 1)} }`;
      }
      default: return `${e}.js()`;
    }
  }
  /** The expression that takes a value of the type from `e`. */
  take(t, e, what, n = 0) {
    const x = `x${n}`, w = quoted(what);
    switch (t.is) {
      case "f64": return `jsbridge.asNumber(${e}, ${w})`;
      case "Int": return `jsbridge.asInt(${e}, ${w})`;
      case "String": return `jsbridge.asText(${e}, ${w})`;
      case "Bool": return `jsbridge.asBool(${e}, ${w})`;
      case "Bytes": return `${e}.bytes()`;
      case "List": return `jsbridge.asList(${e}, ${w}) { ${x} -> ${this.take(t.of, x, what, n + 1)} }`;
      case "Map": return `jsbridge.asMap(${e}, ${w}) { ${x} -> ${this.take(t.of, x, what, n + 1)} }`;
      case "Option": return `jsbridge.asOption(${e}) { ${x} -> ${this.take(t.of, x, what, n + 1)} }`;
      case "Class": return `${t.name}(${e})`;
      case "Data": return `${lower(t.name)}Of(${e})`;
      default: return e;
    }
  }

  /** Runs `body` where the type parameters `generics` are known. */
  within(generics, body) {
    const before = this.vars;
    this.vars = new Map([...before, ...(generics ?? []).map((g) => [g, generics.bounds?.[g]])]);
    try {
      return body();
    } finally {
      this.vars = before;
    }
  }
  /** A function for all its overloads: what they don't agree on is `Js`. */
  merged(f, d) {
    // One for each name of a table is said again by the one for any name.
    const byName = (o) => Object.values(o.generics?.bounds ?? {}).some((b) => b.is === "other" && b.key);
    const given = [f, ...(f.overloads ?? [])];
    const made = (type) => ({ is: "made", type: this.type(type, d) });
    const all = (given.every(byName) ? given : given.filter((o) => !byName(o))).map((o) =>
      this.within(o.generics, () => ({
        params: o.params.filter((p) => p.name !== "this").map((p) => ({ ...p, type: p.rest ? (p.type.is === "list" ? { is: "list", of: made(p.type.of) } : p.type) : made(p.type) })),
        result: made(o.result),
      })));
    if (all.length === 1) return all[0];
    const longest = all.reduce((a, b) => (b.params.length > a.params.length ? b : a)).params;
    const same = (types) => {
      const made = types.map((t) => this.type(t, d));
      const texts = new Set(made.map((t) => JSON.stringify(t)));
      return { is: "made", type: texts.size === 1 ? made[0] : { is: "Js" } };
    };
    const params = [];
    for (let i = 0; i < longest.length; i++) {
      const here = all.map((o) => o.params[i]).filter(Boolean);
      const { name } = longest[i];
      if (here.some((p) => p.rest)) {
        const one = here.length === all.length && here.every((p) => p.rest && p.type.is === "list");
        params.push({ name, rest: true, type: { is: "list", of: one ? same(here.map((p) => p.type.of)) : { is: "other" } } });
        break;
      }
      params.push({ name, optional: here.length < all.length || here.some((p) => p.optional), type: same(here.map((p) => p.type)) });
    }
    return { params, result: same(all.map((o) => o.result)) };
  }

  /** The parameters of a function and the list of arguments it passes. */
  signature(params, d) {
    const names = new Set(["held", "module_", "jsbridge"]);
    let omitted = false;
    const list = [], args = [];
    for (const p of params.filter((q) => q.name !== "this")) {
      let name = local(p.name);
      while (names.has(name)) name += "_";
      names.add(name);
      if (p.rest) {
        const of = p.type.is === "list" ? this.safe(this.type(p.type.of, d), this.given) : { is: "Js" };
        list.push(`${name}: ${of.is === "Js" ? "(any ToJs)" : of.is === "Function" || of.is === "Option" ? `(${this.dovy(of)})` : this.dovy(of)}...`);
        return { list, args, rest: of.is === "Js" ? `${name}.map { x -> x.js() }` : `${name}.map { x -> ${this.give(of, "x", 1)} }` };
      }
      let t = this.safe(this.type(p.type, d), this.given);
      if (t.is === "Unit") t = { is: "Js" };
      omitted ||= p.optional;
      if (omitted) {
        const of = t.is === "Option" ? t.of : t;
        const ty = this.dovy(of, true);
        list.push(`${name}: ${of.is === "Function" ? `(${ty})` : ty}? = null`);
        args.push(of.is === "Js" ? `${name}?.js()` : `jsbridge.arg(${name}) { x -> ${this.give(of, "x", 1)} }`);
      } else {
        list.push(`${name}: ${this.dovy(t, true)}`);
        args.push(this.give(t, name));
      }
    }
    return { list, args };
  }
  /** A function that calls JavaScript through `call`, given the arguments. */
  function_(head, params, result, d, call, what, indent) {
    const s = this.signature(params, d);
    const r = this.safe(this.type(result, d), this.taken_);
    let args = `[${s.args.join(", ")}]`;
    if (s.rest) args = `jsbridge.withRest([${s.args.join(", ")}], ${s.rest})`;
    const made = call(args);
    const sign = `${indent}${head}(${s.list.join(", ")})`;
    if (r.is === "Unit") return `${sign} {\n${indent}    _ = ${made}\n${indent}}\n`;
    if (r.is === "Promise") {
      const end = r.of.is === "Unit" ? "{ v -> { let _ = v } }" : `{ v -> ${this.take(r.of, "v", what)} }`;
      return `${sign}: Result<${this.dovy(r.of)}, JsError> = ${made}.settled()${r.of.is === "Js" ? "" : `.map ${end}`}\n`;
    }
    return `${sign}: ${this.dovy(r)} = ${this.take(r, made, what)}\n`;
  }

  data(as, members, decl) {
    const seen = new Set();
    const fields = members.map(({ m, d }) => {
      let name = local(m.name);
      while (seen.has(name)) name += "_";
      seen.add(name);
      let t = this.type(m.type, d);
      if (t.is === "Unit" || !this.given(t) || !this.taken_(t) || this.holds(t, as)) t = { is: "Js" };
      const absent = m.optional || t.is === "Option";
      return { m, name, t: absent && t.is === "Option" ? t.of : t, absent };
    });
    fields.sort((a, b) => a.absent - b.absent);
    const list = fields.map((f) => `pub ${f.name}: ${this.dovy(f.t)}${f.absent ? "? = null" : ""}`);
    this.out += `\n${docs(decl.doc, "")}pub value ${as}(\n${list.map((l) => `    ${l},\n`).join("")}) : ToJs {\n    pub fun js(): Js = jsbridge.ofMembers([\n`;
    for (const f of fields) {
      const v = f.absent ? (f.t.is === "Js" ? f.name : `jsbridge.arg(${f.name}) { x -> ${this.give(f.t, "x", 1)} }`) : this.give(f.t, f.name);
      this.out += `        (${quoted(f.m.name)}, ${v}),\n`;
    }
    this.out += `    ])\n}\n\nfun ${lower(as)}Of(v: Js): ${as} = ${as}(\n`;
    for (const f of fields) {
      const e = `v.get(${quoted(f.m.name)})`, what = `${as}.${f.m.name}`;
      this.out += `    ${f.name} = ${f.absent ? `jsbridge.asOption(${e}) { x -> ${this.take(f.t, "x", what, 1)} }` : this.take(f.t, e, what)},\n`;
    }
    this.out += ")\n";
  }

  /** Writes a class after the one above it, whose names it can't have. */
  classOnce(made, own, decl, at, name) {
    if (this.names.has(made)) return;
    this.names.set(made, new Set());
    const up = this.parents.get(made);
    if (up) {
      this.above.get(up)();
      this.extended.add(up.name);
    }
    this.names.set(made, this.within(decl.generics, () => this.class_(made.name, own, decl, at, name, up)));
  }
  class_(as, members, decl, at, name, up) {
    const what = `${this.shown}.${name}`;
    this.self = { is: "Class", name: as };
    const names = new Set(["js", "of", ...(up ? this.names.get(up) : [])]);
    names.delete("new");
    const said_ = new Set(members.map(({ m }) => m.name));
    // The setter of a property, beside a method that may have its name.
    const setter = (own) => {
      let set = `set${own[0].toUpperCase()}${own.slice(1)}`;
      while (said_.has(set) || names.has(set)) set += "_";
      names.add(set);
      return set;
    };
    let text = `\n${docs(decl.doc, "")}pub \0${as}\0shared class ${as}(${up ? "held: Js" : "internal held: Js"}) : ${up ? `${up.name}(held)` : "ToJs"} {\n`;
    if (!up) text += "    /// The object itself, for what is not declared.\n    pub fun js(): Js = held\n";
    const whole = decl.is === "class" ? this.classValue(at, name) : undefined;
    text += `\n    /// \`value\` as one of these${whole ? "; null when it isn't one" : ""}.\n    pub static fun of(value: any ToJs): ${as}${whole ? "?" : ""} = ${whole ? `if value.js().isA(${whole}) then ${as}(value.js()) else null` : `${as}(value.js())`}\n`;
    const constructor = members.find(({ m }) => m.name === "constructor" && m.is === "method");
    if (decl.is === "class") {
      names.add("new");
      const params = constructor ? this.merged(constructor.m, constructor.d).params : [];
      const s = this.signature(params, constructor?.d ?? at);
      const args = s.rest ? `jsbridge.withRest([${s.args.join(", ")}], ${s.rest})` : `[${s.args.join(", ")}]`;
      const c = this.classValue(at, name);
      if (c) text += `\n${docs(constructor?.m.doc, "    ")}    pub static fun new(${s.list.join(", ")}): ${as} =\n        ${as}(jsbridge.construct(${c}, ${args}, ${quoted(`new ${what}`)}))\n`;
    }
    for (const { m, d, own: by } of members) {
      if (m.name === "constructor") continue;
      // `show` makes text of a value in Dovy.
      let own = m.name === "show" ? "show_" : local(m.name);
      if (own === "of" && m.static) own = "of_";
      if (names.has(own)) continue;
      names.add(own);
      const on = m.static ? this.classValue(at, name) : "held";
      if (!on) continue;
      const said = `${what}.${m.name}`;
      const head = m.static ? "pub static fun" : "pub fun";
      if (m.is === "method") {
        const f = this.merged(m, d);
        text += `\n${docs(by === decl && m.doc, "    ")}` + this.function_(`${head} ${own}`, f.params, f.result, d, (args) => `jsbridge.method(${on}, ${quoted(m.name)}, ${args}, ${quoted(said)})`, said, "    ");
        continue;
      }
      let t = this.type(m.type, d);
      if (t.is === "Function" || (t.is === "Option" && t.of.is === "Function")) {
        if (t.is === "Option") t = t.of;
        // A property that holds a function is called, or set as a handler.
        if (this.given(t)) {
          text += `\n${docs(by === decl && m.doc, "    ")}    pub fun ${setter(own)}(f: ${this.dovy(t)}) {\n        ${on}.set(${quoted(m.name)}, ${this.give(t, "f").replaceAll("\n", "\n    ")})\n    }\n`;
        }
        continue;
      }
      if (m.optional) t = this.option(t);
      const r = this.safe(t, this.taken_);
      const promise = r.is === "Promise";
      text += `\n${docs(by === decl && m.doc, "    ")}    pub ${m.static ? "static fun" : "get"} ${own}${m.static ? "()" : ""}: ${this.dovy(promise ? { is: "Js" } : r)} = ${this.take(promise ? { is: "Js" } : r, `${on}.get(${quoted(m.name)})`, said)}\n`;
      if (!m.readonly && !m.static && !promise && this.given(r) && r.is !== "Unit") {
        const head = r.is === "Js" ? `fun ${setter(own)}(value_: any ToJs)` : `set ${own}(value_)`;
        text += `\n    pub ${head} {\n        held.set(${quoted(m.name)}, ${this.give(r, "value_")})\n    }\n`;
      }
    }
    this.out += `${text}}\n`;
    this.self = undefined;
    return names;
  }
  /** The expression of an exported class itself. */
  classValue(at, name) {
    const as = this.exported.find(([, [d, n]]) => d === at && n === name)?.[0];
    return as && `module_.get(${quoted(as)})`;
  }

  /** The whole binding. */
  write(declared) {
    if (declared) {
      this.exported = this.library.all(declared);
      if (this.only) this.exported = this.exported.filter(([as]) => DOM.has(as) || this.shownValues.has(as));
      // Values take their names first; a type beside one of the same name
      // is found through it.
      const values = [];
      for (const [as, [d, name]] of this.exported) {
        const v = d.values.get(name);
        const own = as === "default" ? (name !== "default" ? name : this.shown) : as;
        if (v && !(as === "default" && this.exported.some(([o, [e, n]]) => o !== "default" && e === d && n === name))) values.push([as, this.unique(local(own)), v, d]);
      }
      for (const [, [d, name]] of this.exported) {
        const t = d.types.get(name);
        if (t) this.type({ is: "name", name, args: [] }, d);
      }
      for (const [as, own, v, d] of values) {
        const what = `${this.shown}.${as}`;
        const f = v.is === "function" ? this.merged(v, d) : v.type.is === "function" ? this.merged(v.type, d) : null;
        if (f) {
          this.out += `\n${docs(v.doc, "")}` + this.function_(`pub fun ${own}`, f.params, f.result, d, (args) => `jsbridge.method(module_, ${quoted(as)}, ${args}, ${quoted(what)})`, what, "");
        } else {
          let t = this.safe(this.type(v.type, d), this.taken_);
          if (t.is === "Promise" || t.is === "Unit") t = { is: "Js" };
          this.out += `\n${docs(v.doc, "")}pub lazy let ${own}: ${this.dovy(t)} = ${this.take(t, `module_.get(${quoted(as)})`, what)}\n`;
        }
      }
      while (this.queue.length) this.queue.shift()();
      // Declarations in a form that isn't read: the module's own text.
      if (!this.out) this.untyped();
    } else this.untyped();
    if (this.only) return this.page();
    this.out = this.out.replace(/\0(\w+)\0/g, (_, name) => (this.extended.has(name) ? "open " : ""));
    return `// The JavaScript module ${quoted(this.target)}: written by \`dovy\`.\n\nimport browser.{jsFunction, jsUndefined, Js, JsError, ToJs}\n${this.usesDom ? "import dom\n" : ""}import jsbridge\n\n/// The module itself, for what is not declared.\npub lazy let module_: Js = jsbridge.module(${quoted(this.file.name)})\n${this.out}`;
  }

  /** The text of the package `dom`: a link instead of what TypeScript says. */
  page() {
    const text = this.out.replace(/\0(\w+)\0/g, (_, name) => (this.extended.has(name) ? "open " : ""))
      .replace(/(\n *\/\/\/[^\n]*)+/g, (all) => {
        const own = /\/\/\/ `value` as one[^\n]*|\/\/\/ The object itself[^\n]*/.exec(all);
        if (own) return `\n    ${own[0]}`;
        const link = /https:\/\/developer\.mozilla\.org[^\s)]*/.exec(all)?.[0];
        return link && all.startsWith("\n///") ? `\n/// ${link}` : "";
      })
      .replace(/\{\n\n/g, "{\n");
    return text;
  }

  /** A module without declarations: its functions take and give `Js`. */
  untyped() {
    const other = { is: "other" };
    for (const [as, e] of scan(this.file.path, this.library.npm)) {
      const own = this.unique(local(as === "default" ? (e.name ?? this.shown) : as));
      const what = `${this.shown}.${as}`;
      if (e.is === "value") this.out += `\npub lazy let ${own}: Js = module_.get(${quoted(as)})\n`;
      else {
        const params = e.params.map((p) => ({ ...p, type: p.rest ? { is: "list", of: other } : other }));
        const call = e.is === "class" ? (a) => `jsbridge.construct(module_.get(${quoted(as)}), ${a}, ${quoted(`new ${what}`)})` : (a) => `jsbridge.method(module_, ${quoted(as)}, ${a}, ${quoted(what)})`;
        this.out += "\n" + this.function_(`pub fun ${own}`, params, other, null, call, what, "");
      }
    }
  }
}
/** The types of a page that the package `dom` has: those bindings use too. */
const DOM = new Set((
  "Window Document DocumentFragment ShadowRoot Node CharacterData Text Comment Element HTMLElement SVGElement SVGSVGElement EventTarget " +
  "HTMLAnchorElement HTMLAudioElement HTMLBodyElement HTMLButtonElement HTMLCanvasElement HTMLDetailsElement HTMLDialogElement HTMLDivElement HTMLFieldSetElement HTMLFormElement HTMLHeadElement HTMLHeadingElement HTMLIFrameElement HTMLImageElement HTMLInputElement HTMLLIElement HTMLLabelElement HTMLLinkElement HTMLMediaElement HTMLMeterElement HTMLOListElement HTMLOptionElement HTMLOutputElement HTMLParagraphElement HTMLPreElement HTMLProgressElement HTMLScriptElement HTMLSelectElement HTMLSlotElement HTMLSpanElement HTMLStyleElement HTMLTableCellElement HTMLTableElement HTMLTableRowElement HTMLTableSectionElement HTMLTemplateElement HTMLTextAreaElement HTMLUListElement HTMLVideoElement " +
  "Event UIEvent MouseEvent PointerEvent WheelEvent DragEvent KeyboardEvent InputEvent CompositionEvent FocusEvent TouchEvent Touch SubmitEvent FormDataEvent CustomEvent MessageEvent CloseEvent ErrorEvent StorageEvent PopStateEvent HashChangeEvent ProgressEvent TransitionEvent AnimationEvent ClipboardEvent ToggleEvent MediaQueryListEvent BeforeUnloadEvent " +
  "CanvasRenderingContext2D CanvasGradient CanvasPattern Path2D ImageData ImageBitmap TextMetrics OffscreenCanvas OffscreenCanvasRenderingContext2D " +
  "DOMRect DOMRectReadOnly DOMMatrix DOMMatrixReadOnly DOMPoint DOMPointReadOnly DOMTokenList DOMStringMap CSSStyleDeclaration NamedNodeMap Attr Range Selection ValidityState DataTransfer DataTransferItem DataTransferItemList DOMParser XMLSerializer Animation " +
  "Storage Location History Navigator Clipboard ClipboardItem Geolocation GeolocationPosition GeolocationCoordinates GeolocationPositionError Screen Performance PerformanceEntry MediaQueryList MediaDevices MediaStream MediaStreamTrack Notification Permissions PermissionStatus CustomElementRegistry " +
  "URL URLSearchParams Headers Request Response FormData Blob File FileReader AbortController AbortSignal " +
  "WebSocket EventSource BroadcastChannel MessageChannel MessagePort Worker " +
  "IntersectionObserver IntersectionObserverEntry ResizeObserver ResizeObserverEntry ResizeObserverSize MutationObserver MutationRecord"
).split(" "));
/** The parts those types are put together from, whose members they have. */
const DOM_PARTS = new Set((
  "Animatable Body CanvasCompositing CanvasDrawImage CanvasDrawPath CanvasFillStrokeStyles CanvasFilters CanvasImageData CanvasImageSmoothing CanvasPath CanvasPathDrawingStyles CanvasRect CanvasSettings CanvasShadowStyles CanvasState CanvasText CanvasTextDrawingStyles CanvasTransform CanvasUserInterface " +
  "ChildNode DocumentOrShadowRoot ElementCSSInlineStyle ElementContentEditable GlobalEventHandlers GlobalFetch HTMLHyperlinkElementUtils HTMLOrSVGElement InnerHTML NavigatorID NavigatorLanguage NavigatorOnLine NonDocumentTypeChildNode NonElementParentNode ParentNode PopoverInvokerElement PopoverTargetAttributes Slottable WindowEventHandlers WindowLocalStorage WindowSessionStorage WindowOrWorkerGlobalScope"
).split(" "));

/** The package `dom`: the page's own types and values, from TypeScript's
 * `lib.dom.d.ts`. `compiler/tools/dom.mjs` asks for it. */
function page({ file, values, members }) {
  const library = new Library(".");
  const d = library.file(file);
  for (const [name, kept] of Object.entries(members)) {
    const t = d.types.get(name);
    t.members = Object.assign(t.members.filter((m) => m.name === "constructor" || kept.includes(m.name)), { index: undefined, items: undefined });
  }
  const b = new Binding(library, "", { name: "" }, "dom");
  b.only = new Set([...DOM, ...DOM_PARTS]);
  b.without = new Set(["ARIAMixin"]);
  b.shownValues = new Set(values);
  return { text: b.write(d) };
}

const short = (key, v) => (key === "doc" ? undefined : v);

/** The exports of a module's own text: name to `{ is, params, name }`. */
function scan(file, npm, seen = new Set()) {
  const out = new Map();
  if (seen.has(file)) return out;
  seen.add(file);
  const list = tokens(fs.readFileSync(file, "utf8"));
  const decls = new Map();
  const names = [];
  let depth = 0;
  const params = (i) => {
    // The names between the parentheses at `i`; a pattern is `options`.
    const found = [];
    let at = i + 1, level = 0, start = true, rest = false;
    for (; at < list.length && !(level === 0 && list[at].text === ")"); at++) {
      const t = list[at];
      if (level === 0 && t.text === ",") start = true;
      else if (start && t.text === "...") rest = true;
      else if (start) {
        found.push({ name: t.kind === "name" ? t.text : "options", optional: true, rest });
        start = rest = false;
      }
      if (/^[({[]$/.test(t.text)) level++;
      if (/^[)}\]]$/.test(t.text)) level--;
    }
    return found;
  };
  const declared = (i) => {
    // What the declaration at token `i` declares: `[name, it]`.
    if (list[i].text === "async") i++;
    const word = list[i]?.text;
    if (word === "function") {
      if (list[i + 1].text === "*") i++;
      const named = list[i + 1].kind === "name";
      return [named ? list[i + 1].text : undefined, { is: "function", params: params(i + (named ? 2 : 1)) }];
    }
    if (word === "class") {
      const named = list[i + 1].kind === "name" && list[i + 1].text !== "extends";
      let level = 0, made = { is: "class", params: [{ name: "args", rest: true, optional: true }] };
      let base = false;
      for (let j = i + 1; j < list.length; j++) {
        if (level === 0 && list[j].text === "extends") base = true;
        if (level === 1 && list[j].text === "constructor" && list[j + 1].text === "(") {
          made = { is: "class", params: params(j + 1) };
          base = true;
        }
        if (/^[({[]$/.test(list[j].text)) level++;
        if (/^[)}\]]$/.test(list[j].text) && --level === 0 && list[j].text === "}") break;
      }
      if (!base) made.params = [];
      return [named ? list[i + 1].text : undefined, made];
    }
    if (word === "const" || word === "let" || word === "var") {
      const name = list[i + 1].text;
      let j = i + 3;
      if (list[i + 2]?.text === "=") {
        if (list[j]?.text === "async") j++;
        if (list[j]?.text === "function") return [name, declared(j)[1]];
        if (list[j]?.text === "(") {
          let level = 0, k = j;
          do {
            if (list[k].text === "(") level++;
            if (list[k].text === ")") level--;
            k++;
          } while (level > 0 && k < list.length);
          if (list[k]?.text === "=>") return [name, { is: "function", params: params(j) }];
        }
        if (list[j]?.kind === "name" && list[j + 1]?.text === "=>") return [name, { is: "function", params: [{ name: list[j].text, optional: true }] }];
      }
      return [name, { is: "value" }];
    }
    return [undefined, { is: "value" }];
  };
  for (let i = 0; i < list.length; i++) {
    const t = list[i];
    if (depth === 0 && t.kind === "name" && list[i - 1]?.text !== ".") {
      if (/^(async|function|class|const|let|var)$/.test(t.text) && !/^(export|default|async)$/.test(list[i - 1]?.text ?? "")) {
        const [name, it] = declared(i);
        if (name) decls.set(name, it);
      } else if (t.text === "export") {
        const next = list[i + 1];
        if (next?.text === "default") {
          const [name, it] = declared(i + 2);
          if (name) decls.set(name, it);
          if (it.is === "value" && list[i + 2].kind === "name") names.push(["default", list[i + 2].text]);
          else out.set("default", { ...it, name });
        } else if (next?.text === "*") {
          const from = list[i + 2].text === "as" ? null : list[i + 3];
          if (!from) out.set(list[i + 3].text, { is: "value" });
          else for (const [as, e] of scan(resolve(from.value, file, npm), npm, seen)) if (as !== "default" && !out.has(as)) out.set(as, e);
        } else if (next?.text === "{") {
          const pairs = [];
          let j = i + 2;
          while (j < list.length && list[j].text !== "}") {
            const name = list[j].value ?? list[j].text;
            let as = name;
            if (list[j + 1].text === "as") as = list[j + 2].value ?? list[j + 2].text, (j += 2);
            pairs.push([as, name]);
            j++;
            if (list[j].text === ",") j++;
          }
          if (list[j + 1]?.text === "from") {
            const other = scan(resolve(list[j + 2].value, file, npm), npm, new Set(seen));
            for (const [as, name] of pairs) out.set(as, other.get(name) ?? { is: "value" });
          } else names.push(...pairs);
        } else if (next) {
          const [name, it] = declared(i + 1);
          if (name) decls.set(name, it), out.set(name, it);
        }
      }
    }
    if (t.kind === "sign") {
      if (/^[({[]$/.test(t.text)) depth++;
      if (/^[)}\]]$/.test(t.text)) depth--;
    }
  }
  for (const [as, name] of names) out.set(as, { ...(decls.get(name) ?? { is: "value" }), name });
  return out;
}

/** The name an import binds, for texts: `chart` for `./lib/chart.js`. */
const stem = (target) => local(target.split("/").pop().split(".")[0]);

/** The packages of npm that hold `files`, for the bill of materials. */
function packagesOf(files) {
  const out = new Map();
  for (const file of files) {
    let dir = path.dirname(file);
    while (!isFile(path.join(dir, "package.json")) || !readJson(path.join(dir, "package.json")).version) {
      const up = path.dirname(dir);
      if (up === dir) break;
      dir = up;
    }
    if (!dir.includes(`${path.sep}node_modules${path.sep}`)) continue;
    const { name, version, license } = readJson(path.join(dir, "package.json"));
    out.set(`${name} ${version}`, { name, version, license: typeof license === "string" ? license : "" });
  }
  return [...out.values()].sort((a, b) => (a.name + " " + a.version < b.name + " " + b.version ? -1 : 1));
}

function bind({ imports, npm, out }) {
  const copies = new Modules(npm, path.join(out, "modules"));
  const library = new Library(npm);
  const modules = [];
  for (const { target, package: name, from } of imports) {
    const file = resolve(target, path.join(from, "x"), npm);
    const copy = copies.add(file);
    if (!modules.includes(copy)) modules.push(copy);
    const beside = file.replace(/\.(m?)js$/, ".d.$1ts");
    const at = isFile(beside) ? beside : declarationsOf(target, path.join(from, "x"), npm);
    const binding = new Binding(library, target, { name: copy, path: file }, stem(target));
    writeNew(path.join(out, `${name}.dovy`), binding.write(at && library.file(at)));
  }
  return { modules, files: [...copies.taken], packages: packagesOf(copies.names.keys()) };
}

// --------------------------------------------------------------------- npm

function npmCommand(args, cwd) {
  const windows = process.platform === "win32";
  const r = spawnSync(windows ? "npm.cmd" : "npm", args, { cwd, encoding: "utf8", shell: windows, maxBuffer: 1 << 28 });
  if (r.error) refuse(`npm is needed for packages of npm, and it does not run: ${r.error.message}`);
  if (r.status !== 0) {
    const said = r.stderr.split("\n").filter((l) => /^npm (error|ERR!)/.test(l) && !/complete log|^npm (error|ERR!) *$/.test(l)).slice(0, 6);
    const missing = /'([^' ]+)' (could not be found|is not in this registry)/.exec(r.stderr);
    if (missing) refuse(`npm has no package \`${missing[1].replace(/@[^@/]*$/, "")}\``);
    refuse("npm: " + (said.map((l) => l.replace(/^npm (error|ERR!) (code \w+$|notarget |\d+ )?/, "")).filter(Boolean).join("\n") || `status ${r.status}`));
  }
  return r.stdout;
}

const versionAt = (dir) => readJson(path.join(dir, "package.json")).version ?? "0.0.0";

function install({ dependencies, locked, npm, offline }) {
  fs.mkdirSync(npm, { recursive: true });
  const project = (wants) => writeNew(path.join(npm, "package.json"), JSON.stringify({ name: "dovy-js", version: "0.0.0", private: true, dependencies: wants }, null, 2) + "\n");
  const flags = ["--ignore-scripts", "--no-audit", "--no-fund", "--loglevel=error", "--fetch-retry-mintimeout=500", "--fetch-retry-maxtimeout=5000", ...(offline ? ["--offline"] : [])];
  const lock = path.join(npm, "package-lock.json");
  const stamp = path.join(npm, "stamp");
  const wanted = (list) => JSON.stringify([dependencies, list]);
  if (locked.length && isFile(stamp) && fs.readFileSync(stamp, "utf8") === wanted(locked)) return { locked };
  if (locked.length) {
    // Exactly these first, each one asked for by the folder it lies in;
    // one for another system is left out.
    const top = {};
    const packages = { "": { name: "dovy-js", version: "0.0.0", optionalDependencies: top } };
    const place = (name) => name.split(">").map((n) => `node_modules/${n}`).join("/");
    // A folder of the project's is linked again below.
    const fetched = locked.filter((l) => l.checksum);
    for (const l of fetched) packages[place(l.name)] = { version: l.version, resolved: l.source, integrity: l.checksum, optional: true, optionalDependencies: {} };
    for (const l of fetched) {
      const cut = l.name.lastIndexOf(">");
      const by = cut < 0 ? top : packages[place(l.name.slice(0, cut))]?.optionalDependencies;
      // One under another name is asked for by its address.
      const as = l.name.slice(cut + 1);
      if (by) by[as] = l.source.includes(`/${as}/-/`) ? l.version : l.source;
    }
    const wholeLock = () => fs.writeFileSync(lock, JSON.stringify({ name: "dovy-js", version: "0.0.0", lockfileVersion: 3, requires: true, packages }, null, 2));
    writeNew(path.join(npm, "package.json"), JSON.stringify({ name: "dovy-js", version: "0.0.0", private: true, optionalDependencies: top }, null, 2) + "\n");
    wholeLock();
    npmCommand(["ci", ...flags], npm);
    // Now what each of them asks for is known.
    for (const [at, p] of Object.entries(packages)) {
      delete p.optional;
      delete p.optionalDependencies;
      const own = path.join(npm, at, "package.json");
      if (at === "") p.dependencies = dependencies;
      else if (isFile(own)) {
        const about = readJson(own);
        if (!at.endsWith(`node_modules/${about.name}`)) p.name = about.name;
        for (const k of ["dependencies", "optionalDependencies", "peerDependencies", "peerDependenciesMeta", "bin", "engines", "os", "cpu"]) if (about[k]) p[k] = about[k];
      }
    }
    fs.rmSync(path.join(npm, "node_modules", ".package-lock.json"), { force: true });
    wholeLock();
  } else {
    fs.rmSync(path.join(npm, "node_modules"), { recursive: true, force: true });
    fs.rmSync(lock, { force: true });
  }
  // Then what the manifest asks for and those don't give; npm keeps the rest.
  project(dependencies);
  // No script of a package runs.
  npmCommand(["install", ...flags], npm);
  const now = [];
  for (const [at, p] of Object.entries(readJson(lock).packages)) {
    if (!at.startsWith("node_modules/")) continue;
    const name = at.slice("node_modules/".length).replaceAll("/node_modules/", ">");
    now.push({ name, version: p.version ?? versionAt(path.join(npm, at)), source: p.resolved ?? "", checksum: p.integrity ?? "" });
  }
  now.sort((a, b) => (a.name < b.name ? -1 : 1));
  fs.writeFileSync(stamp, wanted(now));
  return { locked: now };
}

function find({ name }) {
  const at = name.indexOf("@", 1);
  const [own, range] = at < 0 ? [name, "latest"] : [name.slice(0, at), name.slice(at + 1)];
  const ask = (what) => {
    const text = npmCommand(["view", what, "name", "version", "types", "typings", "exports", "--json"]);
    const r = JSON.parse(text || "null") ?? refuse(`npm has no version of \`${own}\` that fits \`${range}\``);
    return Array.isArray(r) ? r.at(-1) : r;
  };
  const p = ask(`${own}@${range}`);
  const typed = p.types || p.typings || JSON.stringify(p.exports ?? "").includes(".d.");
  let types = null;
  if (!typed && !own.startsWith("@types/")) {
    try {
      const t = ask(`@types/${own.replace(/^@/, "").replace("/", "__")}@latest`);
      types = { name: t.name, version: t.version };
    } catch (e) {
      if (!(e instanceof Refused)) throw e;
    }
  }
  return { name: p.name, version: p.version, types };
}

const request = JSON.parse(fs.readFileSync(0, "utf8"));
let answer;
try {
  answer = { bind, install, find, page }[request.do](request);
} catch (e) {
  if (!(e instanceof Refused)) throw e;
  answer = { error: e.message };
}
process.stdout.write(JSON.stringify(answer));

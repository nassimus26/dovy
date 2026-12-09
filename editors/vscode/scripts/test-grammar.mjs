// Tokenizes Dovy samples with the shared TextMate grammar through the same
// engine VS Code uses (vscode-textmate over Oniguruma) and checks the
// scopes of chosen tokens. Every regex of the grammar is compiled on the
// way, so a pattern Oniguruma rejects fails here too.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vsctm from "vscode-textmate";
import oniguruma from "vscode-oniguruma";

const require = createRequire(import.meta.url);
const here = dirname(fileURLToPath(import.meta.url));
const grammarPath = join(here, "..", "..", "grammar", "dovy.tmLanguage.json");

const wasm = readFileSync(join(dirname(require.resolve("vscode-oniguruma")), "onig.wasm")).buffer;
await oniguruma.loadWASM(wasm);
const registry = new vsctm.Registry({
  onigLib: Promise.resolve({
    createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
    createOnigString: (s) => new oniguruma.OnigString(s),
  }),
  loadGrammar: async (scope) =>
    scope === "source.dovy" ? vsctm.parseRawGrammar(readFileSync(grammarPath, "utf8"), grammarPath) : null,
});
const grammar = await registry.loadGrammar("source.dovy");

const sample = `/// A point.
@Derive(Eq)
value Point(x: Int, y: f64) {
    pub fun sum(): f64 { x + y }
}
/* outer /* inner */ still comment */
fun main() {
    let name = "Dovy \${1 + 2} and $name\\n"
    let raw = r"C:\\temp\\$file"
    let wait = 250ms
    let hex = 0xFF_FF
    let c = '\\u{1F600}'
    if name != null and true { print(name.count) }
    const MAX_RETRIES = 3
}
`;

const scopesOf = new Map();
let state = vsctm.INITIAL;
const lines = sample.split("\n");
lines.forEach((line, n) => {
  const r = grammar.tokenizeLine(line, state);
  for (const t of r.tokens) {
    const text = line.slice(t.startIndex, t.endIndex);
    const key = `${n + 1}:${text}`;
    scopesOf.set(key, t.scopes);
  }
  state = r.ruleStack;
});

let failed = 0;
function expect(line, text, scope) {
  const scopes = scopesOf.get(`${line}:${text}`);
  if (scopes?.some((s) => s.startsWith(scope))) {
    console.log(`ok - ${JSON.stringify(text)} on line ${line} is ${scope}`);
  } else {
    failed++;
    console.log(`not ok - ${JSON.stringify(text)} on line ${line}: expected ${scope}, got ${JSON.stringify(scopes)}`);
  }
}

expect(1, " A point.", "comment.line.documentation");
expect(2, "@Derive", "storage.type.annotation");
expect(3, "value", "keyword.declaration.type");
expect(3, "Point", "entity.name.type");
expect(3, "Int", "support.type.primitive");
expect(4, "pub", "storage.modifier");
expect(4, "sum", "entity.name.function");
expect(6, " still comment ", "comment.block");
expect(7, "main", "entity.name.function");
expect(8, "let", "keyword.declaration");
expect(8, "${", "punctuation.section.interpolation.begin");
expect(8, "1", "constant.numeric");
expect(8, "name", "variable.other.interpolated");
expect(8, "\\n", "constant.character.escape");
expect(9, 'r"', "string.quoted.double.raw");
expect(10, "250ms", "constant.numeric.duration");
expect(11, "0xFF_FF", "constant.numeric.hex");
expect(12, "'\\u{1F600}'", "constant.character");
expect(13, "if", "keyword.control");
expect(13, "null", "constant.language.null");
expect(13, "and", "keyword.operator.word");
expect(13, "print", "entity.name.function.call");
expect(14, "MAX_RETRIES", "variable.other.constant");

if (failed > 0) {
  console.log(`${failed} grammar check(s) failed`);
  process.exit(1);
}
console.log("grammar checks passed");

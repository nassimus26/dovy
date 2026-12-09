// Copies the files shared by both editor plugins into the extension:
// the TextMate grammar and language configuration of editors/grammar,
// the file icon of editors/icons and the logo of assets/logo. The copies
// are build outputs, ignored by git, so there is one source of each.
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const ext = join(here, "..");
const editors = join(ext, "..");
const repo = join(editors, "..");

const copies = [
  [join(editors, "grammar", "dovy.tmLanguage.json"), join(ext, "syntaxes", "dovy.tmLanguage.json")],
  [join(editors, "grammar", "language-configuration.json"), join(ext, "language-configuration.json")],
  [join(editors, "icons", "dovy.svg"), join(ext, "images", "file-icon.svg")],
  [join(repo, "assets", "logo", "dovy-app-icon-512.png"), join(ext, "images", "icon.png")],
  [join(repo, "LICENSE-MIT"), join(ext, "LICENSE")],
];
for (const [from, to] of copies) {
  mkdirSync(dirname(to), { recursive: true });
  copyFileSync(from, to);
}

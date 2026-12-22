// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Checks the toolchain list and download of the extension (src/toolchain.ts):
// versions and dovy.toml requirements, the GitHub answer recorded from the
// real releases and the dovy.cc mirror's index (editors/test/fixtures,
// shared with the IntelliJ plugin's test), and a download from a local
// server standing in for both: a checksum that fits, one that does not, a
// source that fails and the next one that works.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(os.tmpdir(), `dovy-toolchain-${process.pid}.mjs`);
execFileSync(path.join(here, "..", "node_modules", ".bin", process.platform === "win32" ? "esbuild.cmd" : "esbuild"), [
  path.join(here, "..", "src", "toolchain.ts"),
  "--bundle",
  "--format=esm",
  "--platform=node",
  `--outfile=${out}`,
  "--log-level=warning",
], { shell: process.platform === "win32" });
const t = await import(`file://${out}`);
fs.rmSync(out);

const v = (s) => t.parseVersion(s);
const fmt = (r) => t.formatVersion(r.version ?? r);

// Versions and requirements, as the IntelliJ plugin reads them.
assert.equal(t.compareVersions(v("0.4.0-rc.1"), v("0.4.0")), -1);
assert.equal(t.compareVersions(v("0.4.0-rc.10"), v("0.4.0-rc.9")), 1);
assert.equal(t.compareVersions(v("0.4.0-rc.1"), v("0.3.9")), 1);
assert.deepEqual(v("dovy 0.4.0 (abc 2026-12-20)"), { major: 0, minor: 4, patch: 0, pre: "" });
assert.equal(v("soon"), undefined);
const compat = t.parseReq("0.1");
assert.ok(compat.matches(v("0.1.9")) && !compat.matches(v("0.2.0")));
assert.ok(t.parseReq("1.4").matches(v("1.9.0")) && !t.parseReq("1.4").matches(v("2.0.0")));
const range = t.parseReq(">=0.1.1, <0.3");
assert.ok(range.matches(v("0.2.5")) && !range.matches(v("0.1.0")) && !range.matches(v("0.3.0")));
assert.ok(t.parseReq("~0.1.2").matches(v("0.1.7")));
assert.ok(!t.parseReq("=0.1.2").matches(v("0.1.3")));
assert.ok(!t.parseReq("0.4").matches(v("0.4.0-rc.1")), "a pre-release never fits");
assert.equal(t.parseReq("soon"), undefined);
assert.equal(t.parseReq("0.1,"), undefined);
assert.equal(t.requirementIn('[package]\nname = "a"\ndovy = "0.1"  # pinned\n\n[dependencies]\ndovy = "9"\n').text, "0.1");
assert.equal(t.requirementIn('[package]\nname = "a"\n'), undefined);

// The recorded GitHub answer and the mirror's index.
const fixtures = path.join(here, "..", "..", "test", "fixtures");
const github = t.parseGitHub(fs.readFileSync(path.join(fixtures, "github-releases.json"), "utf8"));
assert.deepEqual(github.map(fmt), ["0.4.0-rc.1", "0.3.0", "0.2.0", "0.1.1", "0.1.0"]);
assert.equal(github[0].channel, "prerelease");
const r030 = github[1];
assert.equal(r030.date, "2026-12-18");
const linux = r030.assets.find((a) => a.name === "dovy-linux-x64.tar.gz");
assert.ok(linux.size > 1_000_000);
assert.equal(linux.sha256.length, 64);
assert.ok(!r030.assets.some((a) => a.name === "SHA256SUMS"));
assert.deepEqual(r030.sumsUrls, ["https://github.com/nassimus26/dovy/releases/download/v0.3.0/SHA256SUMS"]);
const mirror = t.parseMirror(fs.readFileSync(path.join(fixtures, "mirror-index.json"), "utf8"), "https://dovy.cc/releases/index.json");
assert.equal(mirror.find((r) => r.version.pre).channel, "nightly");
assert.deepEqual(mirror[0].assets[0].urls, ["https://dovy.cc/releases/v0.3.0/dovy-linux-x64.tar.gz"]);
const all = t.mergeReleases(github, mirror);
assert.equal(fmt(all[0]), "0.5.0-nightly.20261222");
const both = all.find((r) => fmt(r) === "0.3.0");
assert.deepEqual(both.sources, ["GitHub", "dovy.cc"]);
const urls = both.assets.find((a) => a.name === "dovy-linux-x64.tar.gz").urls;
assert.equal(urls.length, 2);
assert.ok(urls[0].startsWith("https://github.com/"));
assert.equal(t.mergeReleases([], mirror).length, 2, "the mirror alone still lists");

// The picker's lines.
const installed = [{ version: v("0.2.0"), path: "/t/0.2.0/dovy" }, { version: v("0.0.9"), path: "/t/0.0.9/dovy" }];
const lines = t.rows(all, installed, t.parseReq("0.2"), "dovy-linux-x64.tar.gz", false);
assert.deepEqual(lines.map((l) => fmt(l.release)), ["0.3.0", "0.2.0", "0.1.1", "0.1.0", "0.0.9"]);
assert.equal(lines[1].installed, "/t/0.2.0/dovy");
assert.deepEqual(lines.map((l) => l.matches), [false, true, false, false, false]);
assert.equal(lines[4].asset, undefined);
const withPre = t.rows(all, installed, undefined, "dovy-linux-x64.tar.gz", true);
assert.deepEqual(withPre.slice(0, 3).map((l) => fmt(l.release)), ["0.5.0-nightly.20261222", "0.4.0-rc.1", "0.3.0"]);
assert.ok(t.rows(all, [], undefined, "dovy-freebsd-x64.tar.gz", false).every((l) => l.asset === undefined));
assert.equal(t.sizeLabel(1_572_864), "1.5 MB");
assert.equal(t.assetFor("darwin", "arm64"), "dovy-macos-arm64.tar.gz");
assert.equal(t.assetFor("linux", "x64"), "dovy-linux-x64.tar.gz");
assert.equal(t.assetFor("win32", "arm64"), "dovy-windows-arm64.zip");
assert.equal(t.assetFor("linux", "riscv64"), undefined);
assert.equal(t.sha256In(`${"AB".repeat(32)} *dovy-windows-x64.zip\n`, "dovy-windows-x64.zip"), "ab".repeat(32));

// A download from a local server: GitHub's URL fails, the mirror's works.
const work = fs.mkdtempSync(path.join(os.tmpdir(), "dovy-toolchain-test-"));
const asset = t.assetFor() ?? "dovy-linux-x64.tar.gz";
const exe = t.exeName();
const top = path.join(work, "pack", asset.replace(/\.(tar\.gz|zip)$/, ""));
fs.mkdirSync(top, { recursive: true });
fs.writeFileSync(path.join(top, exe), process.platform === "win32" ? "" : "#!/bin/sh\necho 'dovy 0.9.1'\n", { mode: 0o755 });
fs.writeFileSync(path.join(top, "LICENSE"), "MIT");
const archive = path.join(work, asset);
if (asset.endsWith(".zip")) {
  execFileSync("tar", ["-a", "-cf", archive, "-C", path.join(work, "pack"), path.basename(top)]);
} else {
  execFileSync("tar", ["-czf", archive, "-C", path.join(work, "pack"), path.basename(top)]);
}
const bytes = fs.readFileSync(archive);
const sum = createHash("sha256").update(bytes).digest("hex");
const server = http.createServer((req, res) => {
  if (req.url === "/gh/fail") { res.writeHead(503); res.end(); return; }
  if (req.url === "/redirect") { res.writeHead(302, { Location: "/mirror/archive" }); res.end(); return; }
  if (req.url === "/mirror/archive") { res.writeHead(200, { "Content-Length": bytes.length }); res.end(bytes); return; }
  if (req.url === "/sums") { res.writeHead(200); res.end(`${sum}  ${asset}\n`); return; }
  if (req.url === "/index.json") {
    res.writeHead(200);
    res.end(JSON.stringify({ releases: [{ version: "0.9.1", date: "2026-12-22", channel: "stable", assets: [{ name: asset, size: bytes.length, sha256: sum, url: "redirect" }] }] }));
    return;
  }
  res.writeHead(404); res.end();
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}`;
try {
  const home = path.join(work, "toolchains");
  const release = {
    version: v("0.9.1"), date: "2026-12-22", channel: "stable", sources: ["GitHub", "dovy.cc"], sumsUrls: [`${base}/sums`],
    assets: [{ name: asset, size: bytes.length, urls: [`${base}/gh/fail`, `${base}/redirect`] }],
  };
  const messages = [];
  const bin = await t.install(release, { home, asset, progress: (m) => messages.push(m) });
  assert.equal(bin, path.join(home, "0.9.1", exe));
  assert.ok(fs.existsSync(path.join(home, "0.9.1", "LICENSE")));
  assert.ok(messages.some((m) => m.includes("SHA-256")));
  if (process.platform !== "win32") assert.deepEqual(await t.versionOf(bin), v("0.9.1"));
  assert.deepEqual(t.downloaded(home).map(fmt), ["0.9.1"]);

  // A checksum that does not fit leaves nothing behind.
  const bad = { ...release, version: v("0.9.2"), assets: [{ ...release.assets[0], sha256: "00".repeat(32) }] };
  await assert.rejects(t.install(bad, { home, asset }), /checksum mismatch/);
  assert.ok(!fs.existsSync(path.join(home, "0.9.2")));
  // No archive for this machine, no checksum anywhere.
  await assert.rejects(t.install(release, { home, asset: "dovy-plan9-x64.tar.gz" }), /has no dovy-plan9/);
  await assert.rejects(t.install({ ...release, version: v("0.9.3"), sumsUrls: [`${base}/missing`] }, { home, asset }), /no checksum/);

  // Both sources at once, one of them failing.
  const fetched = await t.fetchReleases({ github: `${base}/gh/fail`, mirror: `${base}/index.json` });
  assert.deepEqual(fetched.releases.map(fmt), ["0.9.1"]);
  assert.equal(fetched.releases[0].assets[0].urls[0], `${base}/redirect`);
  assert.equal(fetched.errors.length, 1);
  assert.match(fetched.errors[0], /^GitHub: .*503/);

  // Local checkouts above the workspace.
  fs.mkdirSync(path.join(work, "repo", "target", "release"), { recursive: true });
  fs.writeFileSync(path.join(work, "repo", "target", "release", exe), "");
  fs.mkdirSync(path.join(work, "repo", "examples", "hello"), { recursive: true });
  assert.deepEqual(t.checkouts(path.join(work, "repo", "examples", "hello")), [path.join(work, "repo", "target", "release", exe)]);

  assert.ok(t.removeToolchain(v("0.9.1"), home));
  assert.ok(!t.removeToolchain(v("0.9.1"), home));
  assert.deepEqual(t.downloaded(home), []);
} finally {
  server.close();
  fs.rmSync(work, { recursive: true, force: true });
}
console.log("toolchain: ok");

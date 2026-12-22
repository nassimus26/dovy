// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The Dovy toolchains, without VS Code: versions and `[package] dovy`
// requirements, the releases listed by GitHub and the dovy.cc mirror, and
// the store of downloaded toolchains (`~/.dovy/toolchains/VERSION`), shared
// with the IntelliJ plugin. Tested by scripts/test-toolchain.mjs.

import { execFile, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import os from "node:os";
import path from "node:path";

export interface Version {
  major: number;
  minor: number;
  patch: number;
  /** The pre-release part (`rc.1`, `nightly.20261222`), empty for a release. */
  pre: string;
}

const versionPattern = /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/;

/** `1.4.2`, `v1.4.2`, `0.5.0-rc.1`, or the version in `dovy 1.4.2 (...)`. */
export function parseVersion(text: string): Version | undefined {
  const word = text.trim().replace(/^dovy\s+/, "").split(/\s+/)[0] ?? "";
  const m = versionPattern.exec(word);
  if (m === null) return undefined;
  return { major: +m[1], minor: +m[2], patch: +m[3], pre: m[4] ?? "" };
}

export function formatVersion(v: Version): string {
  return `${v.major}.${v.minor}.${v.patch}${v.pre ? `-${v.pre}` : ""}`;
}

/** Semver order: a release comes after its own pre-releases. */
export function compareVersions(a: Version, b: Version): number {
  const core = a.major - b.major || a.minor - b.minor || a.patch - b.patch;
  if (core !== 0) return Math.sign(core);
  if (a.pre === b.pre) return 0;
  if (a.pre === "") return 1;
  if (b.pre === "") return -1;
  const x = a.pre.split(".");
  const y = b.pre.split(".");
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    const nx = /^\d+$/.test(x[i]) ? Number(x[i]) : undefined;
    const ny = /^\d+$/.test(y[i]) ? Number(y[i]) : undefined;
    let c: number;
    if (nx !== undefined && ny !== undefined) c = nx - ny;
    else if (nx !== undefined) c = -1;
    else if (ny !== undefined) c = 1;
    else c = x[i] < y[i] ? -1 : x[i] > y[i] ? 1 : 0;
    if (c !== 0) return Math.sign(c);
  }
  return Math.sign(x.length - y.length);
}

export interface VersionReq {
  text: string;
  matches(v: Version): boolean;
}

/**
 * A requirement as `[package] dovy` writes it (spec 12.3): `0.1` and `^0.1`
 * (compatible), `~0.1.2`, `=0.1.2`, `>=`, `>`, `<=`, `<`, joined by commas.
 * A pre-release never satisfies one.
 */
export function parseReq(text: string): VersionReq | undefined {
  const bounds: ((v: Version) => boolean)[] = [];
  const v3 = (a: number, b: number, c: number): Version => ({ major: a, minor: b, patch: c, pre: "" });
  const range = (lo: Version, hi: Version) => (v: Version) => compareVersions(v, lo) >= 0 && compareVersions(v, hi) < 0;
  for (const raw of text.split(",")) {
    const part = raw.trim();
    if (part === "") return undefined;
    const op = [">=", "<=", ">", "<", "=", "~", "^"].find((o) => part.startsWith(o)) ?? "^";
    const nums = part.slice(part.startsWith(op) ? op.length : 0).trim().split(".");
    if (nums.length === 0 || nums.length > 3 || nums.some((n) => !/^\d+$/.test(n))) return undefined;
    const n = nums.map(Number);
    const lo = v3(n[0], n[1] ?? 0, n[2] ?? 0);
    switch (op) {
      case ">=": bounds.push((v) => compareVersions(v, lo) >= 0); break;
      case ">": bounds.push((v) => compareVersions(v, lo) > 0); break;
      case "<=": bounds.push((v) => compareVersions(v, lo) <= 0); break;
      case "<": bounds.push((v) => compareVersions(v, lo) < 0); break;
      case "=":
        bounds.push((v) => v.major === lo.major && (n.length < 2 || v.minor === lo.minor) && (n.length < 3 || v.patch === lo.patch));
        break;
      case "~":
        bounds.push(range(lo, n.length === 1 ? v3(lo.major + 1, 0, 0) : v3(lo.major, lo.minor + 1, 0)));
        break;
      default: {
        const hi = lo.major > 0 || n.length === 1 ? v3(lo.major + 1, 0, 0)
          : lo.minor > 0 || n.length === 2 ? v3(0, lo.minor + 1, 0)
          : v3(0, 0, lo.patch + 1);
        bounds.push(range(lo, hi));
      }
    }
  }
  return { text: text.trim(), matches: (v) => v.pre === "" && bounds.every((b) => b(v)) };
}

/** `[package] dovy` of a `dovy.toml`'s text. */
export function requirementIn(manifest: string): VersionReq | undefined {
  let inPackage = false;
  for (const line of manifest.split(/\r?\n/)) {
    const t = line.replace(/#.*$/, "").trim();
    if (t.startsWith("[")) {
      inPackage = t === "[package]";
      continue;
    }
    if (!inPackage) continue;
    const m = /^dovy\s*=\s*"([^"]*)"$/.exec(t);
    if (m !== null) return parseReq(m[1]);
  }
  return undefined;
}

export type Channel = "stable" | "prerelease" | "nightly";
export type Source = "GitHub" | "dovy.cc";

export interface ReleaseAsset {
  name: string;
  size: number;
  /** Tried in order: GitHub first, then the mirror. */
  urls: string[];
  sha256?: string;
}

export interface Release {
  version: Version;
  /** `yyyy-mm-dd`, empty when unknown. */
  date: string;
  channel: Channel;
  assets: ReleaseAsset[];
  sources: Source[];
  sumsUrls: string[];
}

export const REPO = "nassimus26/dovy";
export const GITHUB_API = `https://api.github.com/repos/${REPO}/releases?per_page=100`;

/** The mirror's index; `DOVY_RELEASES_MIRROR` names another. */
export function mirrorIndex(): string {
  return process.env.DOVY_RELEASES_MIRROR?.trim() || "https://dovy.cc/releases/index.json";
}

function channelOf(v: Version, prerelease: boolean, tag: string): Channel {
  if (/nightly/i.test(tag) || v.pre.startsWith("nightly")) return "nightly";
  if (prerelease || v.pre !== "") return "prerelease";
  return "stable";
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Json = any;

/** The answer of `GET /repos/OWNER/REPO/releases`; drafts and tags that are not versions are left out. */
export function parseGitHub(json: string): Release[] {
  const list: Json = JSON.parse(json);
  if (!Array.isArray(list)) return [];
  const out: Release[] = [];
  for (const r of list) {
    if (r?.draft || typeof r?.tag_name !== "string") continue;
    const version = parseVersion(r.tag_name);
    if (version === undefined) continue;
    const assets: ReleaseAsset[] = [];
    let sums: string[] | undefined;
    for (const a of Array.isArray(r.assets) ? r.assets : []) {
      if (typeof a?.name !== "string" || typeof a?.browser_download_url !== "string") continue;
      if (a.name === "SHA256SUMS") {
        sums = [a.browser_download_url];
        continue;
      }
      const digest = typeof a.digest === "string" && a.digest.startsWith("sha256:") ? a.digest.slice(7) : undefined;
      assets.push({ name: a.name, size: typeof a.size === "number" ? a.size : 0, urls: [a.browser_download_url], sha256: digest });
    }
    out.push({
      version,
      date: String(r.published_at ?? r.created_at ?? "").slice(0, 10),
      channel: channelOf(version, r.prerelease === true, r.tag_name),
      assets,
      sources: ["GitHub"],
      sumsUrls: sums ?? [`https://github.com/${REPO}/releases/download/${r.tag_name}/SHA256SUMS`],
    });
  }
  return out;
}

/**
 * The mirror's `releases/index.json` (tools/site/release_index.py); relative
 * URLs are read against [indexUrl].
 */
export function parseMirror(json: string, indexUrl: string): Release[] {
  const root: Json = JSON.parse(json);
  const base = indexUrl.slice(0, indexUrl.lastIndexOf("/") + 1);
  const abs = (u: string) => (/^[a-z]+:\/\//.test(u) ? u : base + u.replace(/^\//, ""));
  const out: Release[] = [];
  for (const r of Array.isArray(root?.releases) ? root.releases : []) {
    const version = typeof r?.version === "string" ? parseVersion(r.version) : undefined;
    if (version === undefined) continue;
    const assets: ReleaseAsset[] = [];
    for (const a of Array.isArray(r.assets) ? r.assets : []) {
      if (typeof a?.name !== "string") continue;
      const urls = [a.url, ...(Array.isArray(a.mirrors) ? a.mirrors : [])].filter((u): u is string => typeof u === "string").map(abs);
      if (urls.length === 0) continue;
      assets.push({ name: a.name, size: typeof a.size === "number" ? a.size : 0, urls, sha256: typeof a.sha256 === "string" ? a.sha256 : undefined });
    }
    const channel: Channel = r.channel === "nightly" || r.channel === "prerelease" || r.channel === "stable"
      ? r.channel
      : channelOf(version, r.prerelease === true, r.version);
    out.push({
      version,
      date: String(r.date ?? "").slice(0, 10),
      channel,
      assets,
      sources: ["dovy.cc"],
      sumsUrls: typeof r.sums === "string" ? [abs(r.sums)] : [],
    });
  }
  return out;
}

/** One list, newest first, one entry per version, the sources' URLs and checksums merged. */
export function mergeReleases(...lists: Release[][]): Release[] {
  const byVersion = new Map<string, Release>();
  for (const r of lists.flat()) {
    const key = formatVersion(r.version);
    const had = byVersion.get(key);
    if (had === undefined) {
      byVersion.set(key, { ...r, assets: r.assets.map((a) => ({ ...a, urls: [...a.urls] })) });
      continue;
    }
    for (const b of r.assets) {
      const a = had.assets.find((x) => x.name === b.name);
      if (a === undefined) {
        had.assets.push({ ...b });
      } else {
        a.urls = [...new Set([...a.urls, ...b.urls])];
        a.sha256 ??= b.sha256;
        if (!a.size) a.size = b.size;
      }
    }
    had.date ||= r.date;
    had.sources = [...new Set([...had.sources, ...r.sources])];
    had.sumsUrls = [...new Set([...had.sumsUrls, ...r.sumsUrls])];
  }
  return [...byVersion.values()].sort((a, b) => compareVersions(b.version, a.version));
}

/** The checksum `SHA256SUMS` gives [asset]. */
export function sha256In(sums: string, asset: string): string | undefined {
  for (const line of sums.split(/\r?\n/)) {
    const parts = line.trim().split(/\s+/);
    if (parts.length === 2 && parts[1].replace(/^\*/, "") === asset) return parts[0].toLowerCase();
  }
  return undefined;
}

/** The release asset for a machine, as `site/install.sh` and `install.ps1` name it. */
export function assetFor(platform: string = process.platform, arch: string = process.arch): string | undefined {
  const a = arch === "x64" || arch === "amd64" ? "x64" : arch === "arm64" || arch === "aarch64" ? "arm64" : undefined;
  if (a === undefined) return undefined;
  if (platform === "darwin") return `dovy-macos-${a}.tar.gz`;
  if (platform === "linux") return `dovy-linux-${a}.tar.gz`;
  if (platform === "win32") return `dovy-windows-${a}.zip`;
  return undefined;
}

export function exeName(platform: string = process.platform): string {
  return platform === "win32" ? "dovy.exe" : "dovy";
}

/** `~/.dovy/toolchains`, or `$DOVY_HOME/toolchains` as for `dovy toolchain`. */
export function defaultHome(): string {
  const dovyHome = process.env.DOVY_HOME?.trim();
  return dovyHome ? path.join(dovyHome, "toolchains") : path.join(os.homedir(), ".dovy", "toolchains");
}

/** The downloaded toolchains under [home], newest first. */
export function downloaded(home: string = defaultHome()): { version: Version; path: string }[] {
  let names: string[];
  try {
    names = fs.readdirSync(home);
  } catch {
    return [];
  }
  const out: { version: Version; path: string }[] = [];
  for (const name of names) {
    const version = parseVersion(name);
    if (version === undefined) continue;
    const bin = path.join(home, name, exeName());
    if (fs.existsSync(bin) && fs.statSync(bin).isFile()) out.push({ version, path: bin });
  }
  return out.sort((a, b) => compareVersions(b.version, a.version));
}

/** Deletes a downloaded toolchain; false when there was none. */
export function removeToolchain(version: Version, home: string = defaultHome()): boolean {
  const dir = path.join(home, formatVersion(version));
  if (!fs.existsSync(dir)) return false;
  fs.rmSync(dir, { recursive: true, force: true });
  return true;
}

/** `target/release/dovy` and `target/debug/dovy` in [dir] and its parents. */
export function checkouts(dir: string | undefined): string[] {
  const found: string[] = [];
  let d = dir === undefined ? undefined : path.resolve(dir);
  for (let depth = 0; d !== undefined && depth < 6; depth++) {
    for (const profile of ["release", "debug"]) {
      const bin = path.join(d, "target", profile, exeName());
      if (fs.existsSync(bin)) found.push(bin);
    }
    const parent = path.dirname(d);
    d = parent === d ? undefined : parent;
  }
  return found;
}

export interface Row {
  release: Release;
  asset?: ReleaseAsset;
  installed?: string;
  /** Whether it fits the project's `[package] dovy`; undefined when none. */
  matches?: boolean;
}

/** The picker's lines, newest first, as the IntelliJ dialog builds them. */
export function rows(
  releases: Release[],
  installed: { version: Version; path: string }[],
  req: VersionReq | undefined,
  assetName: string | undefined,
  showPrereleases: boolean,
): Row[] {
  const have = new Map(installed.map((i) => [formatVersion(i.version), i.path]));
  const listed = new Set(releases.map((r) => formatVersion(r.version)));
  const local: Release[] = installed
    .filter((i) => !listed.has(formatVersion(i.version)))
    .map((i) => ({ version: i.version, date: "", channel: i.version.pre ? "prerelease" : "stable", assets: [], sources: [], sumsUrls: [] }));
  return [...releases, ...local]
    .filter((r) => showPrereleases || r.channel === "stable" || have.has(formatVersion(r.version)))
    .sort((a, b) => compareVersions(b.version, a.version))
    .map((r) => ({
      release: r,
      asset: r.assets.find((a) => a.name === assetName),
      installed: have.get(formatVersion(r.version)),
      matches: req?.matches(r.version),
    }));
}

export function sizeLabel(bytes: number): string {
  if (!bytes || bytes <= 0) return "";
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** GET with redirects; the body as a Buffer, or written to [file] with [progress]. */
export function fetchUrl(
  url: string,
  opts: { file?: string; progress?: (done: number, total: number) => void; signal?: AbortSignal; headers?: Record<string, string> } = {},
  redirects = 0,
): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const lib = url.startsWith("http://") ? http : https;
    const req = lib.get(url, { headers: { "User-Agent": "dovy-vscode", ...opts.headers }, signal: opts.signal }, (res) => {
      const status = res.statusCode ?? 0;
      if (status >= 300 && status < 400 && res.headers.location && redirects < 10) {
        res.resume();
        resolve(fetchUrl(new URL(res.headers.location, url).toString(), opts, redirects + 1));
        return;
      }
      if (status !== 200) {
        res.resume();
        reject(new Error(`${url}: HTTP ${status}`));
        return;
      }
      const total = Number(res.headers["content-length"] ?? 0);
      let done = 0;
      const chunks: Buffer[] = [];
      const out = opts.file ? fs.createWriteStream(opts.file) : undefined;
      res.on("data", (c: Buffer) => {
        done += c.length;
        opts.progress?.(done, total);
        if (out) out.write(c);
        else chunks.push(c);
      });
      res.on("end", () => {
        if (out) out.end(() => resolve(Buffer.alloc(0)));
        else resolve(Buffer.concat(chunks));
      });
      res.on("error", reject);
    });
    req.on("error", reject);
  });
}

/** GitHub and the mirror at once; one failing does not hide the other. */
export async function fetchReleases(
  sources: { github?: string; mirror?: string } = {},
  signal?: AbortSignal,
): Promise<{ releases: Release[]; errors: string[] }> {
  const github = sources.github ?? GITHUB_API;
  const mirror = sources.mirror ?? mirrorIndex();
  const errors: string[] = [];
  const [g, m] = await Promise.all([
    fetchUrl(github, { signal, headers: { Accept: "application/vnd.github+json" } })
      .then((b) => parseGitHub(b.toString("utf8")))
      .catch((e) => (errors.push(`GitHub: ${e.message ?? e}`), [] as Release[])),
    fetchUrl(mirror, { signal })
      .then((b) => parseMirror(b.toString("utf8"), mirror))
      .catch((e) => (errors.push(`dovy.cc mirror: ${e.message ?? e}`), [] as Release[])),
  ]);
  return { releases: mergeReleases(g, m), errors };
}

export function sha256File(file: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const h = createHash("sha256");
    fs.createReadStream(file)
      .on("data", (c) => h.update(c))
      .on("end", () => resolve(h.digest("hex")))
      .on("error", reject);
  });
}

function run(cmd: string, args: string[]): Promise<void> {
  return new Promise((resolve, reject) => {
    const p = spawn(cmd, args, { stdio: ["ignore", "ignore", "pipe"] });
    let err = "";
    p.stderr.on("data", (d) => (err += d));
    p.on("error", reject);
    p.on("close", (code) => (code === 0 ? resolve() : reject(new Error(`${cmd} ${args.join(" ")}: ${err.trim() || `exit ${code}`}`))));
  });
}

/** Unpacks a `.tar.gz` or `.zip` with the system's `tar` (bsdtar reads zips on Windows 10+ and macOS), else PowerShell. */
async function unpack(archive: string, dest: string): Promise<void> {
  fs.mkdirSync(dest, { recursive: true });
  if (archive.endsWith(".zip") && process.platform !== "win32" && process.platform !== "darwin") {
    await run("unzip", ["-q", archive, "-d", dest]);
    return;
  }
  try {
    await run("tar", ["-xf", archive, "-C", dest]);
  } catch (e) {
    if (process.platform !== "win32") throw e;
    await run("powershell", ["-NoProfile", "-Command", `Expand-Archive -LiteralPath '${archive}' -DestinationPath '${dest}' -Force`]);
  }
}

/**
 * Downloads [release]'s archive for this machine (each URL in turn), checks
 * its SHA-256 (the source's, else the release's SHA256SUMS), and unpacks it
 * into [home]/VERSION. Returns the binary.
 */
export async function install(
  release: Release,
  opts: { home?: string; asset?: string; progress?: (message: string, fraction?: number) => void; signal?: AbortSignal } = {},
): Promise<string> {
  const home = opts.home ?? defaultHome();
  const name = opts.asset ?? assetFor();
  if (name === undefined) throw new Error(`no prebuilt dovy for ${process.platform} on ${process.arch}`);
  const asset = release.assets.find((a) => a.name === name);
  const version = formatVersion(release.version);
  if (asset === undefined) throw new Error(`dovy ${version} has no ${name}`);
  let expected = asset.sha256?.toLowerCase();
  for (const url of expected ? [] : release.sumsUrls) {
    try {
      expected = sha256In((await fetchUrl(url, { signal: opts.signal })).toString("utf8"), name);
      if (expected) break;
    } catch {
      // The next source.
    }
  }
  if (!expected) throw new Error(`no checksum for ${name} of dovy ${version}: SHA256SUMS could not be read or does not list it`);
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "dovy-download-"));
  try {
    const archive = path.join(tmp, name);
    let lastError: unknown;
    for (const url of asset.urls) {
      try {
        opts.progress?.(`Downloading dovy ${version} from ${new URL(url).host}`, 0);
        await fetchUrl(url, {
          file: archive,
          signal: opts.signal,
          progress: (done, total) => opts.progress?.(`Downloading dovy ${version} (${sizeLabel(done)} of ${sizeLabel(total || asset.size)})`, (total || asset.size) ? done / (total || asset.size) : undefined),
        });
        lastError = undefined;
        break;
      } catch (e) {
        if (opts.signal?.aborted) throw e;
        lastError = e;
      }
    }
    if (lastError !== undefined) throw new Error(`could not download ${name}: ${(lastError as Error).message ?? lastError}`);
    opts.progress?.(`Checking the SHA-256 of ${name}`);
    const actual = await sha256File(archive);
    if (actual !== expected) throw new Error(`checksum mismatch for ${name} of dovy ${version}: expected ${expected}, got ${actual}`);
    opts.progress?.(`Unpacking ${name}`);
    const unpacked = path.join(tmp, "unpacked");
    await unpack(archive, unpacked);
    return place(version, unpacked, home);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

/** Puts an unpacked archive in [home]/VERSION (its single top folder if it has one); returns the binary. */
export function place(version: string, unpacked: string, home: string = defaultHome()): string {
  const exe = exeName();
  const top = fs.readdirSync(unpacked);
  const single = top.length === 1 ? path.join(unpacked, top[0]) : undefined;
  const source = single !== undefined && fs.statSync(single).isDirectory() ? single : unpacked;
  fs.mkdirSync(home, { recursive: true });
  const staging = path.join(home, `.${version}.partial`);
  fs.rmSync(staging, { recursive: true, force: true });
  fs.cpSync(source, staging, { recursive: true });
  const bin = path.join(staging, exe);
  if (!fs.existsSync(bin)) {
    fs.rmSync(staging, { recursive: true, force: true });
    throw new Error(`the archive of dovy ${version} does not contain ${exe}`);
  }
  fs.chmodSync(bin, 0o755);
  const dest = path.join(home, version);
  fs.rmSync(dest, { recursive: true, force: true });
  fs.renameSync(staging, dest);
  return path.join(dest, exe);
}

/** What `dovy --version` prints, or undefined when it does not run. */
export function versionOf(executable: string): Promise<Version | undefined> {
  return new Promise((resolve) => {
    execFile(executable, ["--version"], { timeout: 10000 }, (err, stdout) => {
      resolve(err ? undefined : parseVersion(stdout.split(/\r?\n/)[0] ?? ""));
    });
  });
}

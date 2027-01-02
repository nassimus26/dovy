// Dovy website: code highlighting, copy buttons and the theme switch,
// shared by every page.

// ------------------------------------------------------------ highlighting

const words = (s) => new Set(s.split(" "));
const KEYWORDS = {
  dovy: words("fun let var if else match for in while return enum value class trait const mut inout static super self " +
    "shared async await import pub protected internal extend override where true false null not and or is as any some " +
    "unsafe use break continue then weak assert"),
  sql: words("select from where and or not null is in as on set insert into values update delete create alter drop table " +
    "index view collection key space replication publication subscription join left right inner outer group order by having limit offset " +
    "primary references foreign unique default check constraint with using returning begin commit rollback if exists " +
    "asc desc distinct union all case when then else end add column to for grant revoke subscribe between like true false"),
  code: words("import from export const let var function return if else for while class interface extends implements public private " +
    "protected static final void int long char double float struct new def with as in is not and or None True False true false null async await try except"),
  go: words("package import func return var const type struct interface if else for range go defer map chan switch case module require nil true false"),
  sh: words("git cd cargo export dovy curl docker podman pip npm brew sudo"),
};
// Words that are keywords only where the next word is the name of what they
// declare: `type Port = ...`, but `x.type` and `type = 1`.
const DECLARES = /^(?:type|open|annotation|comptime|seq|get|set|init|lazy|blocking)(?=\s+(?:@?[A-Za-z_]))/;
const NAMED = /^(?:(?:test|bench)(?=\s+")|(?:init|get|set)(?=\s*\{))/;

function highlight(el) {
  const src = el.textContent;
  const lang = el.classList[0] || "";
  const dovy = lang === "dovy";
  const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const span = (cls, s) => `<span class="tok-${cls}">${esc(s)}</span>`;
  if (lang === "" || lang === "plain") return;
  if (lang === "out" || lang === "console") {
    // What a program or the compiler prints: only the marks that help to
    // read it, since its words are not code.
    el.innerHTML = src.split("\n").map((line) => {
      const m = line.match(/^(\s*)(error(?:\[\w+\])?|failure|warning|help|note|FAIL)(?=[: ])/);
      if (m) return m[1] + span(/^(warning|help|note)/.test(m[2]) ? "warn" : "err", m[2]) + esc(line.slice(m[0].length));
      const cmd = line.match(/^(\S*\$ )(.*?)(\s+#\s.*)?$/);
      if (cmd) return span("com", cmd[1]) + `<b class="tok-cmd">${esc(cmd[2])}</b>` + (cmd[3] ? span("com", cmd[3]) : "");
      return esc(line);
    }).join("\n");
    return;
  }
  const hash = lang === "sh" || lang === "conf";
  const comment = hash ? /^#[^\n]*/ : lang === "sql" ? /^--[^\n]*/ : lang === "markup" ? /^(?:<!--[\s\S]*?-->|\{#[\s\S]*?#\})/ :
    lang === "ebnf" ? /^\(\*[\s\S]*?\*\)/ : /^(?:\/\/[^\n]*|\/\*[\s\S]*?\*\/)/;
  const known = KEYWORDS[lang];
  let out = "";
  let i = 0;
  let before = "";
  while (i < src.length) {
    const rest = src.slice(i);
    let m;
    if ((m = rest.match(comment)) && (!hash || /^$|\s/.test(src[i - 1] || ""))) {
      out += span("com", m[0]);
    } else if ((m = rest.match(/^r?"""[\s\S]*?"""/)) || (m = rest.match(dovy ? /^r?"(?:[^"\\\n]|\\.)*"/ : /^"(?:[^"\\\n]|\\.)*"/))) {
      out += span("str", m[0]);
    } else if ((lang === "sql" || lang === "code" || lang === "ebnf") && (m = rest.match(/^'(?:[^'\\\n]|\\.)*'/))) {
      out += span("str", m[0]);
    } else if ((dovy || lang === "code") && (m = rest.match(/^@[A-Za-z]\w*/))) {
      out += span("ann", m[0]);
    } else if (lang === "markup" && (m = rest.match(/^<\/?[A-Za-z][\w-]*|^\/?>/)) && !(m[0] === ">" && src[i - 1] === " ")) {
      out += span("kw", m[0]);
    } else if (lang === "conf" && /(^|\n)[ \t]*$/.test(src.slice(0, i)) && (m = rest.match(/^\[[^\]\n]+\]+|^[\w."-]+(?=\s*[=:])/))) {
      out += span(m[0][0] === "[" ? "kw" : "ty", m[0]);
    } else if (dovy && (m = rest.match(DECLARES) || rest.match(NAMED)) && !/[\w.]/.test(src[i - 1] || "")) {
      out += span("kw", m[0]);
    } else if ((m = rest.match(/^(?:0[xXbo][\dA-Fa-f_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?[A-Za-z%]*)/))) {
      out += span("num", m[0]);
    } else if ((m = rest.match(/^[A-Za-z_]\w*/))) {
      const w = m[0];
      const after = src[i - 1] === ".";
      if (known && !after && known.has(lang === "sql" ? w.toLowerCase() : w)) out += span("kw", w);
      else if ((dovy || lang === "code" || lang === "go") && (/^[A-Z]/.test(w) || (dovy && /^[iuf](?:8|16|32|64|128)$/.test(w)))) out += span("ty", w);
      else if (dovy && before === "fun") out += span("fn", w);
      else if (lang === "ebnf" && /^\s*=/.test(rest.slice(w.length))) out += span("ty", w);
      else out += esc(w);
      before = w;
    } else {
      m = [rest[0]];
      out += esc(m[0]);
    }
    i += m[0].length;
  }
  el.innerHTML = out;
}

document.querySelectorAll("pre code").forEach(highlight);

// Get started, Containers: the registry the image names and commands use.
{
  const regs = [...document.querySelectorAll(".reg-tabs [data-reg]")];
  const prefix = { ghcr: "ghcr.io/nassimus26/", quay: "quay.io/dovynassim/", docker: "docker.io/nassimus2600/" };
  const pick = (reg, remember) => {
    regs.forEach((b) => b.setAttribute("aria-pressed", b.dataset.reg === reg));
    document.querySelectorAll(".reg-prefix").forEach((p) => { p.textContent = prefix[reg]; });
    document.querySelectorAll(".code-card[data-reg]").forEach((c) => { c.hidden = c.dataset.reg !== reg; });
    if (remember) { try { localStorage.setItem("dovy-registry", reg); } catch (e) {} }
  };
  if (regs.length) {
    regs.forEach((b) => b.addEventListener("click", () => pick(b.dataset.reg, true)));
    let saved = null;
    try { saved = localStorage.getItem("dovy-registry"); } catch (e) {}
    if (saved && prefix[saved]) pick(saved, false);
  }
}
// A copy button on every code block.
const COPY_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8" y="8" width="12" height="12" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" fill="none" stroke="currentColor" stroke-width="2"/></svg>';
document.querySelectorAll(".code-card").forEach((card) => {
  const code = card.querySelector("pre code");
  if (!code) return;
  const b = document.createElement("button");
  b.type = "button";
  b.className = "copy";
  b.setAttribute("aria-label", "Copy the code");
  b.innerHTML = COPY_ICON + "<span>Copy</span>";
  b.addEventListener("click", async () => {
    const text = code.textContent;
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      const area = document.createElement("textarea");
      area.value = text;
      document.body.appendChild(area);
      area.select();
      document.execCommand("copy");
      area.remove();
    }
    b.querySelector("span").textContent = "Copied";
    setTimeout(() => { b.querySelector("span").textContent = "Copy"; }, 1500);
  });
  card.appendChild(b);
});

// ------------------------------------------------------------ theme

const themeButton = document.getElementById("theme");
function showTheme() {
  const dark = document.documentElement.dataset.theme !== "light";
  if (themeButton.closest(".home-nav")) {
    themeButton.textContent = dark ? "☀" : "☾";
    themeButton.title = dark ? "Switch to light theme" : "Switch to dark theme";
    themeButton.setAttribute("aria-label", themeButton.title);
    return;
  }
  themeButton.textContent = dark ? "☀ Light" : "☾ Dark";
  themeButton.setAttribute("aria-pressed", String(!dark));
}
themeButton.addEventListener("click", () => {
  const next = document.documentElement.dataset.theme === "light" ? "dark" : "light";
  document.documentElement.dataset.theme = next;
  localStorage.setItem("dovy-theme", next);
  showTheme();
});
showTheme();

const navToggle = document.querySelector(".home-nav .nav-toggle");
if (navToggle) {
  const nav = navToggle.closest("nav");
  const setOpen = open => navToggle.setAttribute("aria-expanded", String(open));
  navToggle.hidden = false;
  navToggle.addEventListener("click", () => setOpen(navToggle.getAttribute("aria-expanded") !== "true"));
  document.addEventListener("click", event => {
    if (!nav.contains(event.target) || event.target.closest("a")) setOpen(false);
  });
  nav.addEventListener("keydown", event => {
    if (event.key === "Escape" && navToggle.getAttribute("aria-expanded") === "true") {
      setOpen(false);
      navToggle.focus();
    }
  });
}

// ------------------------------------------------------------ docs pages

// The left menu starts closed on narrow screens; the "On this page" list
// marks the heading being read.
{
  const menu = document.querySelector(".side-menu");
  if (menu && window.matchMedia("(max-width: 860px)").matches) menu.open = false;
  const links = [...document.querySelectorAll(".onpage li a")];
  const heads = links.map((a) => document.getElementById(decodeURIComponent(a.hash.slice(1)))).filter(Boolean);
  if (heads.length && "IntersectionObserver" in window) {
    const mark = (id) => links.forEach((a) => a.classList.toggle("active", a.hash === "#" + id));
    const seen = new Set();
    const watch = new IntersectionObserver((entries) => {
      for (const e of entries) e.isIntersecting ? seen.add(e.target.id) : seen.delete(e.target.id);
      const first = heads.find((h) => seen.has(h.id));
      if (first) mark(first.id);
    }, { rootMargin: "-70px 0px -60% 0px" });
    heads.forEach((h) => watch.observe(h));
    mark(heads[0].id);
  }
}

// The home page's example tabs: the one chosen stays chosen after a
// reload, from the address (#tab=cluster) or the last choice saved.
{
  const tabs = [...document.querySelectorAll(".taste-tabs [role=tab]")];
  const key = (t) => t.id.replace(/^tab-/, "");
  const show = (tab, remember) => {
    tabs.forEach((t) => {
      const on = t === tab;
      t.setAttribute("aria-selected", on);
      t.setAttribute("aria-pressed", on);
      document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
    });
    if (remember) {
      try { localStorage.setItem("dovy-tab", key(tab)); } catch (e) {}
      history.replaceState(null, "", "#tab=" + key(tab));
    }
  };
  tabs.forEach((t) => t.addEventListener("click", () => show(t, true)));
  let wanted = (location.hash.match(/^#tab=([\w-]+)/) || [])[1];
  if (!wanted) { try { wanted = localStorage.getItem("dovy-tab"); } catch (e) {} }
  const start = tabs.find((t) => key(t) === wanted);
  if (start) show(start, false);
  // A link of the page to one of the tabs (#tab=proofs) opens it there.
  const linked = () => {
    const name = (location.hash.match(/^#tab=([\w-]+)/) || [])[1];
    const tab = tabs.find((t) => key(t) === name);
    if (!tab) return;
    show(tab, false);
    document.getElementById("taste").scrollIntoView({ block: "start" });
  };
  document.querySelectorAll('a[href^="#tab="]').forEach((a) => a.addEventListener("click", () => setTimeout(linked)));
}

// Get started: the install tab of the visitor's system, or the one chosen.
{
  const tabs = [...document.querySelectorAll(".install-tabs [role=tab]")];
  if (tabs.length) {
    const show = (tab, remember) => {
      tabs.forEach((t) => {
        const on = t === tab;
        t.setAttribute("aria-selected", on);
        t.setAttribute("aria-pressed", on);
        document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
      });
      if (remember) { try { localStorage.setItem("dovy-os", tab.id); } catch (e) {} }
    };
    tabs.forEach((t) => t.addEventListener("click", () => show(t, true)));
    let wanted = null;
    try { wanted = localStorage.getItem("dovy-os"); } catch (e) {}
    if (!wanted) {
      const ua = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || navigator.userAgent || "";
      wanted = /win/i.test(ua) ? "os-windows" : /linux|x11|cros/i.test(ua) && !/android/i.test(navigator.userAgent) ? "os-linux" : "os-macos";
    }
    const start = tabs.find((t) => t.id === wanted);
    if (start) show(start, false);
  }
}

// ------------------------------------------------------------ run buttons

// Examples that draw in a window: their code (`data-window`) can be edited,
// and Run opens a dialog where site/ui-demo/sketch (built by
// tools/site/ui_demo.sh) runs what the visitor wrote, in the browser.
// Closing the dialog stops it.
{
  const dialog = document.getElementById("ui-dialog");
  const screen = dialog && dialog.querySelector(".ui-screen");
  const open = (source) => {
    // The frame's page reads the code from here.
    window.dovyCode = source;
    const frame = document.createElement("iframe");
    frame.src = "ui-demo/sketch/index.html";
    frame.title = "Your program's window";
    screen.replaceChildren(frame);
    if (!dialog.open) dialog.showModal();
  };
  if (dialog) for (const code of document.querySelectorAll("code[data-window]")) {
    const card = code.closest(".code-card");
    const reset = card.querySelector(".ui-reset");
    const original = code.textContent;
    code.contentEditable = "plaintext-only";
    if (code.contentEditable !== "plaintext-only") code.contentEditable = "true";
    code.spellcheck = false;
    code.setAttribute("role", "textbox");
    code.setAttribute("aria-multiline", "true");
    code.setAttribute("aria-label", "Dovy code, editable");
    card.classList.add("runnable");
    const text = () => code.innerText.replace(/\u00a0/g, " ").replace(/\r/g, "");
    const run = () => open(text());
    for (const b of (code.closest(".taste") || card).querySelectorAll(".ui-run")) b.addEventListener("click", run);
    code.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); run(); }
    });
    code.addEventListener("input", () => { reset.hidden = false; });
    // The colours again, once the editing is over.
    code.addEventListener("blur", () => { code.textContent = text(); highlight(code); });
    reset.addEventListener("click", () => { code.textContent = original; highlight(code); reset.hidden = true; });
  }
  if (dialog) {
    dialog.querySelector(".ui-close").addEventListener("click", () => dialog.close());
    dialog.addEventListener("click", (e) => { if (e.target === dialog) dialog.close(); });
    dialog.addEventListener("close", () => screen.replaceChildren());
  }
}

// Dovy blocks the playground can run get a Run button and can be edited;
// the code runs on dovy.cc's own hosting, in Dovy's script sandbox
// (playground.html; the address /demo/play/run). run-snippets.json lists the blocks that run as written
// in the server alone (dovy-serve --runnable site/ writes it), and
// run-snippets-full.json those that run with the full engine beside it
// (the same command with DOVY_SCRIPT_WORKER set); the others are marked
// as needing the compiler.
{
  const blocks = [...document.querySelectorAll(".code-card pre code.dovy:not(.frag, [data-window])")];
  const fnv = (text) => {
    let h = 0xcbf29ce484222325n;
    for (const b of new TextEncoder().encode(text)) {
      h = ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn;
    }
    return h.toString(16).padStart(16, "0");
  };
  const RUN_URL = "/demo/play/run";
  const addRun = (code) => {
    const card = code.closest(".code-card");
    const pre = code.parentElement;
    code.contentEditable = "plaintext-only";
    code.spellcheck = false;
    code.setAttribute("aria-label", "Dovy code, editable");
    const bar = document.createElement("div");
    bar.className = "run-bar";
    const b = document.createElement("button");
    b.type = "button";
    b.className = "run";
    b.innerHTML = "▶ <span>Run</span>";
    const note = document.createElement("small");
    note.textContent = "Edit the code and run it on dovy.cc";
    // A block that already shows its output (`$ dovy run` and what it
    // printed) shows the new output there; others get a box under the code.
    const shown = card.querySelector(".code-out");
    const out = shown || document.createElement("pre");
    out.setAttribute("aria-live", "polite");
    // Run is in the block's title bar, beside Copy, in sight before the code.
    const head = card.querySelector(".code-head");
    if (head) head.append(b); else bar.append(b);
    bar.append(note);
    if (shown) {
      pre.after(bar);
    } else {
      out.className = "run-out";
      out.hidden = true;
      pre.after(bar, out);
    }
    const prompt = shown && shown.querySelector(".prompt");
    const show = (text, failed) => {
      out.hidden = false;
      if (shown) {
        out.textContent = "";
        if (prompt) out.append(prompt, "\n");
        out.append(text);
        out.classList.toggle("run-err", !!failed);
      } else {
        out.className = "run-out" + (failed ? " run-err" : "");
        out.textContent = text;
      }
    };
    b.addEventListener("click", async () => {
      b.disabled = true;
      b.querySelector("span").textContent = "Running";
      show("…", false);
      try {
        const r = await fetch(RUN_URL, { method: "POST", headers: { "Content-Type": "text/plain; charset=utf-8" }, body: code.textContent });
        const j = await r.json();
        const text = ((j.output || "") + (j.error ? (j.output ? "\n" : "") + j.error : "")).replace(/\n$/, "");
        show(text || "(no output)", !j.ok);
        out.scrollIntoView({ block: "nearest", behavior: "smooth" });
        note.textContent = j.ok ? "Ran on dovy.cc" : "Edit the code and run it again";
      } catch (e) {
        show("Could not reach the server: " + e.message, true);
      }
      b.disabled = false;
      b.querySelector("span").textContent = "Run";
    });
    card.classList.add("runnable");
  };
  const markCompiled = (code) => {
    const tag = document.createElement("span");
    tag.className = "compiled-only";
    tag.textContent = "compiled";
    tag.title = "This example needs the Dovy compiler (dovy run): it uses what the online script sandbox does not have, such as classes, servers, tasks, files or annotations.";
    code.closest(".code-card").appendChild(tag);
  };
  if (blocks.length && window.fetch && window.TextEncoder && typeof BigInt === "function") {
    const root = (document.querySelector('script[src*="common.js"]').getAttribute("src").match(/^((?:\.\.\/)*)/) || ["", ""])[1];
    // run-snippets-live.json is there only while the server on dovy.cc has
    // the full engine: the job that uploads the server puts it after a run
    // of the full engine on the live site, and takes it away when that run
    // fails. Without it, run-snippets.json lists what the server runs alone.
    const list = (name) => fetch(root + name).then((r) => r.ok ? r.json() : null).catch(() => null);
    list("run-snippets-live.json").then((m) => m && Array.isArray(m.runnable) ? m : list("run-snippets.json")).then((m) => {
      if (!m) return;
      const ok = new Set(m.runnable);
      blocks.forEach((code) => (ok.has(fnv(code.textContent)) ? addRun(code) : markCompiled(code)));
    }).catch(() => {});
  }
}

// The home page's example picker. The first example draws in a window and
// has a block of its own; the others share one, which shows the example
// chosen with what `dovy run` prints for it, and runs it on dovy.cc.
{
  const picks = [...document.querySelectorAll(".home-example")];
  const list = window.DOVY_HOME_EXAMPLES;
  const drawn = document.getElementById("home-window");
  const card = document.getElementById("home-text");
  if (picks.length === 2 && drawn && card && list && list.length) {
    const code = card.querySelector("pre code");
    const first = picks[0].options[0].text;
    const choose = (at) => {
      for (const p of picks) p.value = String(at);
      drawn.hidden = at >= 0;
      card.hidden = at < 0;
      if (at < 0) return;
      const e = list[at];
      code.textContent = e.code + "\n";
      highlight(code);
      card.querySelector("pre").scrollTop = 0;
      const out = card.querySelector(".code-out");
      if (out) {
        const prompt = out.querySelector(".prompt");
        out.textContent = "";
        if (prompt) out.append(prompt, "\n");
        out.append(e.output);
        out.classList.remove("run-err");
      }
      const note = card.querySelector(".run-bar small");
      if (note) note.textContent = "Edit the code and run it on dovy.cc";
    };
    for (const p of picks) {
      p.textContent = "";
      p.add(new Option(first, "-1"));
      list.forEach((e, i) => p.add(new Option(e.name, String(i))));
      p.addEventListener("change", () => {
        choose(Number(p.value));
        // The menu used is now in the hidden block: keep the keyboard there.
        (drawn.hidden ? picks[1] : picks[0]).focus({ preventScroll: true });
      });
    }
  }
}

// `#bench` on any page scrolls to that page's benchmark, whatever its own id
// is: the charts of the home page, the benchmark of GENTA, the figure of a
// product page. Images, charts and videos above it change the height of the
// page as they arrive, so the page is put back on the benchmark each time
// its height changes, for a few seconds or until the visitor scrolls.
{
  const benchTarget = () => document.querySelector("#bench, #benchmarks, #benchmark, #ai-benchmark, .bench-callout");
  let holding = false;
  const toBench = (smooth) => {
    const target = benchTarget();
    if (target) target.scrollIntoView({ behavior: smooth ? "smooth" : "instant", block: "start" });
  };
  const hold = (smooth) => {
    if (location.hash !== "#bench" || !benchTarget()) return;
    toBench(smooth);
    if (holding) return;
    holding = true;
    const again = () => toBench(false);
    const watcher = "ResizeObserver" in window ? new ResizeObserver(again) : null;
    if (watcher) watcher.observe(document.body);
    const timer = setInterval(again, 250);
    window.addEventListener("load", again);
    const events = ["wheel", "touchstart", "keydown", "mousedown"];
    const stop = () => {
      if (!holding) return;
      holding = false;
      clearInterval(timer);
      if (watcher) watcher.disconnect();
      window.removeEventListener("load", again);
      events.forEach((e) => window.removeEventListener(e, stop));
    };
    events.forEach((e) => window.addEventListener(e, stop, { passive: true }));
    const settle = () => setTimeout(stop, 4000);
    if (document.readyState === "complete") settle(); else window.addEventListener("load", settle);
  };
  hold(false);
  window.addEventListener("hashchange", () => hold(true));
}

// Cards in one row have one height. A card whose text runs well past its
// neighbours' is cut to their number of lines, with "More" to open it.
function clampCards() {
  const rowsOf = (cards) => {
    const rows = new Map();
    for (const c of cards) {
      const top = Math.round(c.getBoundingClientRect().top);
      if (!rows.has(top)) rows.set(top, []);
      rows.get(top).push(c);
    }
    return [...rows.values()];
  };
  const reset = (p) => {
    p.classList.remove("clamped");
    p.style.removeProperty("--lines");
    const next = p.nextElementSibling;
    if (next && next.classList.contains("more")) next.remove();
  };
  for (const grid of document.querySelectorAll(".cards, .caps, .libs, .lang-grid, .vs-list")) {
    const cards = [...grid.children].filter((c) => c.offsetParent !== null);
    const texts = cards.map((c) => [...c.children].filter((e) => e.tagName === "P" || e.tagName === "SPAN").pop());
    texts.forEach((p) => p && !p.dataset.open && reset(p));
    for (const row of rowsOf(cards)) {
      if (row.length < 2) continue;
      const lines = row.map((c) => {
        const p = texts[cards.indexOf(c)];
        if (!p) return 0;
        const style = getComputedStyle(p);
        const lh = parseFloat(style.lineHeight) || parseFloat(style.fontSize) * 1.5;
        return Math.round(p.getBoundingClientRect().height / lh);
      });
      const sorted = [...lines].sort((a, b) => a - b);
      const limit = Math.max(4, sorted[sorted.length - 2]);
      row.forEach((c, i) => {
        const p = texts[cards.indexOf(c)];
        if (!p || p.dataset.open || lines[i] < limit + 3) return;
        p.style.setProperty("--lines", String(limit));
        p.classList.add("clamped");
        const more = document.createElement("button");
        more.type = "button";
        more.className = "more";
        more.textContent = "More";
        more.setAttribute("aria-expanded", "false");
        more.addEventListener("click", () => {
          const open = p.classList.toggle("clamped") === false;
          if (open) p.dataset.open = "1"; else delete p.dataset.open;
          more.textContent = open ? "Less" : "More";
          more.setAttribute("aria-expanded", String(open));
        });
        p.after(more);
      });
    }
  }
}
{
  let timer = 0;
  const run = () => { clearTimeout(timer); timer = setTimeout(clampCards, 120); };
  if (document.readyState === "complete") clampCards(); else window.addEventListener("load", clampCards);
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(run);
  window.addEventListener("resize", run);
}

// The dove beside the home page's headline: it takes the room at the right of
// the two shorter lines, never closer than GAP pixels to any text, and hides
// where that room is too small or the headline wraps.
{
  const GAP = 10, MIN = 48;
  // Where the bird itself sits in the picture; around it is only its soft light.
  const BOX = { x0: 0.30, y0: 0.24, x1: 0.92, y1: 0.87 }, ARC = 0.80;
  const textBox = el => { const r = document.createRange(); r.selectNodeContents(el); return r.getBoundingClientRect(); };
  const placeDove = () => {
    const title = document.querySelector(".hero-title"), dove = title && title.querySelector(".hero-dove");
    if (!dove) return;
    dove.style.visibility = "hidden";
    const lines = [...title.querySelectorAll("h1 .line")];
    if (lines.length !== 3 || lines.some(l => l.getClientRects().length !== 1)) return;
    const [l1, l2, l3] = lines.map(textBox), box = title.getBoundingClientRect();
    const grid = title.closest(".hero-grid"), next = title.parentElement.nextElementSibling;
    const side = next && grid && next.getBoundingClientRect().top < box.bottom ? next.getBoundingClientRect().left : document.documentElement.clientWidth;
    const left = Math.max(l2.right, l3.right) + GAP, right = side - GAP;
    const top = Math.max(l1.bottom, l2.top) + GAP;
    let bottom = l3.bottom;
    for (let el = title.nextElementSibling; el; el = el.nextElementSibling) {
      const r = el.getBoundingClientRect();
      if (r.width && r.height) { bottom = textBox(el).right + GAP > left ? r.top - GAP : Math.max(bottom, Math.min(r.bottom, bottom + (r.top - bottom) + GAP)); break; }
    }
    const ratio = dove.naturalWidth / dove.naturalHeight || 760 / 507;
    const bw = BOX.x1 - BOX.x0, bh = BOX.y1 - BOX.y0;
    let h = bottom - top, w = h * ratio * bw / bh;
    if (w > right - left) { w = right - left; h = w * bh / (ratio * bw); }
    if (h < MIN) return;
    const full = w / bw, tall = full / ratio;
    dove.style.width = full + "px";
    // The thin arc above the bird's head rises beside the first line: it starts
    // ARC of the way across the picture and must clear that line's end too.
    let x = left - BOX.x0 * full;
    if (x + ARC * full < l1.right + GAP) x = Math.min(l1.right + GAP - ARC * full, right - BOX.x1 * full);
    if (x + ARC * full < l1.right + GAP) dove.classList.add("no-arc"); else dove.classList.remove("no-arc");
    dove.style.left = x - box.left + "px";
    dove.style.top = top - box.top + (bottom - top - h) / 2 - BOX.y0 * tall + "px";
    dove.style.visibility = "visible";
  };
  let timer = 0;
  const run = () => { clearTimeout(timer); timer = setTimeout(placeDove, 60); };
  // The headline's width changes when its web font arrives or the window
  // changes size, so the dove is placed again each time.
  const watched = document.querySelector(".hero-title");
  if (watched && window.ResizeObserver) {
    const seen = new ResizeObserver(run);
    seen.observe(watched);
    for (const line of watched.querySelectorAll("h1, h1 .line")) seen.observe(line);
  }
  if (document.fonts && document.fonts.addEventListener) document.fonts.addEventListener("loadingdone", run);
  for (const wait of [300, 1000, 2500]) setTimeout(placeDove, wait);
  if (document.readyState === "complete") placeDove(); else window.addEventListener("load", placeDove);
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(placeDove);
  window.addEventListener("resize", run);
}

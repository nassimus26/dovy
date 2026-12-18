// Dovy website: code highlighting, copy buttons and the theme switch,
// shared by every page.

// ------------------------------------------------------------ highlighting

const KEYWORDS = new Set(("fun let var if else match for in while return enum value class trait " +
  "shared async await import pub internal extend where true false null not and or is as any some " +
  "unsafe use break continue then").split(" "));

function highlight(el) {
  const src = el.textContent;
  const lang = el.className;
  let out = "";
  let i = 0;
  const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const span = (cls, s) => `<span class="tok-${cls}">${esc(s)}</span>`;
  while (i < src.length) {
    const rest = src.slice(i);
    let m;
    if ((m = rest.match(lang === "sh" ? /^#[^\n]*/ : /^\/\/[^\n]*/))) {
      out += span("com", m[0]);
    } else if ((m = rest.match(/^"(?:[^"\\\n]|\\.)*"/))) {
      out += span("str", m[0]);
    } else if (lang === "dovy" && (m = rest.match(/^@[A-Za-z]+/))) {
      out += span("ann", m[0]);
    } else if ((m = rest.match(/^\d+(?:\.\d+)?[a-z]?/))) {
      out += span("num", m[0]);
    } else if ((m = rest.match(/^[A-Za-z_]\w*/))) {
      const w = m[0];
      if (lang === "dovy" && KEYWORDS.has(w)) out += span("kw", w);
      else if (lang === "dovy" && /^[A-Z]/.test(w)) out += span("ty", w);
      else if (lang === "sh" && /^(git|cd|cargo|export|dovy)$/.test(w)) out += span("kw", w);
      else out += esc(w);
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
  const prefix = { ghcr: "ghcr.io/nassimus26/", quay: "quay.io/nassimus26/", docker: "docker.io/nassimus26/" };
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

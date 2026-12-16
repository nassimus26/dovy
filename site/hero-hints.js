// Home hero: hover, focus or tap `async`, `await` or `parMap` in shapes.dovy
// for what happens at run time. The code itself stays as it is.
(function () {
  const code = document.querySelector('.hero .code-card pre code, .code-card pre code.dovy');
  if (!code || !code.textContent.includes('async { load("wheel")')) return;
  const GUIDE = "docs/09-concurrency.html#every-way-a-task-can-end";
  const PAR = "docs/09-concurrency.html#parallel-work-on-every-core";
  const TIPS = {
    async: "<b>async</b> starts the load as a task and goes on at once, so the wheel and the door load at the same time. Both tasks belong to <b>main</b>, the call that started them: if one fails, the other is cancelled, and main cannot return before they end.",
    await: "<b>await</b> waits for a task's result. The two loads overlap, so both are in after 50 ms, not 100. If a load failed, its error comes out here.",
    parMap: "<b>parMap</b> runs <b>area()</b> for every shape at once, spread over the CPU cores, and keeps the results in order. <b>.sum()</b> then adds them up.",
  };
  // Wrap each keyword where the highlighter left it as its own text.
  const walker = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
  const nodes = [];
  while (walker.nextNode()) nodes.push(walker.currentNode);
  nodes.forEach((n) => {
    if (n.parentElement.closest(".tok-com, .tok-str")) return;
    const parts = n.textContent.split(/\b(async|await|parMap)\b/);
    if (parts.length === 1) return;
    const frag = document.createDocumentFragment();
    parts.forEach((p, i) => {
      if (i % 2 === 0) { if (p) frag.appendChild(document.createTextNode(p)); return; }
      const s = document.createElement("span");
      s.className = "hint"; s.tabIndex = 0; s.dataset.tip = p; s.textContent = p;
      s.setAttribute("aria-label", p + ": " + TIPS[p].replace(/<[^>]+>/g, ""));
      frag.appendChild(s);
    });
    n.replaceWith(frag);
  });
  let tip = null, owner = null, hideTimer = 0;
  const hide = () => { if (tip) tip.remove(); tip = owner = null; };
  const show = (el) => {
    clearTimeout(hideTimer);
    if (owner === el) return;
    hide();
    owner = el;
    tip = document.createElement("div");
    tip.className = "hint-tip"; tip.setAttribute("role", "tooltip");
    const par = el.dataset.tip === "parMap";
    tip.innerHTML = TIPS[el.dataset.tip] + '<br><a href="' + (par ? PAR : GUIDE) + '">' + (par ? "Parallel work on every core →" : "How tasks start and end →") + "</a>";
    tip.addEventListener("mouseenter", () => clearTimeout(hideTimer));
    tip.addEventListener("mouseleave", () => { hideTimer = setTimeout(hide, 150); });
    document.body.appendChild(tip);
    const r = el.getBoundingClientRect(), w = tip.offsetWidth;
    const left = Math.max(8, Math.min(window.scrollX + r.left - 12, window.scrollX + document.documentElement.clientWidth - w - 8));
    tip.style.left = left + "px";
    tip.style.top = (window.scrollY + r.bottom + 8) + "px";
  };
  code.querySelectorAll(".hint").forEach((el) => {
    el.addEventListener("mouseenter", () => show(el));
    el.addEventListener("mouseleave", () => { hideTimer = setTimeout(hide, 150); });
    el.addEventListener("focus", () => show(el));
    el.addEventListener("blur", () => { hideTimer = setTimeout(hide, 150); });
    el.addEventListener("click", (e) => { e.stopPropagation(); owner === el ? hide() : show(el); });
  });
  document.addEventListener("click", (e) => { if (tip && !tip.contains(e.target)) hide(); });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") hide(); });
})();

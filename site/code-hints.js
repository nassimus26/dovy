// Home page: hover, focus or tap a dotted word in the code examples (the hero
// and each example tab) for what happens there at run time, with a link to
// the guide. The code itself is unchanged.
(function () {
  const D = "docs/", C9 = D + "09-concurrency.html#";
  const H = (word, tip, href, more, nth) => ({ word, tip, href, more, nth });
  const ENDS = [C9 + "every-way-a-task-can-end", "How tasks start and end"];
  const PAR = [C9 + "parallel-work-on-every-core", "Parallel work on every core"];
  const SETS = [
    [".hero .code-card", [
      H("async", "<b>async</b> starts the load as a task and goes on at once, so the wheel and the door load at the same time. Both tasks belong to <b>main</b>, the call that started them: if one fails, the other is cancelled, and main cannot return before they end.", ...ENDS),
      H("await", "<b>await</b> waits for a task's result. The two loads overlap, so both are in after 50 ms, not 100. If a load failed, its error comes out here.", ...ENDS),
      H("parMap", "<b>parMap</b> runs <b>area()</b> for every shape at once, spread over the CPU cores, and keeps the results in order. <b>.sum()</b> then adds them up.", ...PAR),
    ]],
    ["#panel-ai", [
      H("@Differentiable", "<b>@Differentiable</b> asks the compiler to write this function's gradient at build time, as ordinary Dovy code. There is no tape and no backward pass at run time.", D + "13-ai-and-numbers.html#gradients-the-compiler-writes", "Gradients the compiler writes"),
      H("grad", "<b>grad(loss)</b> gives a function that returns the gradient for each weight: <b>g1</b> for <b>w1</b>, <b>g2</b> for <b>w2</b>. Each step moves the weights a little against it.", D + "13-ai-and-numbers.html#gradients-the-compiler-writes", "Gradients the compiler writes", 2),
      H("Tensor", "<b>Tensor&lt;f64&gt;</b> is an n-dimensional array of 64-bit floats. <b>@</b> is the matrix product, and arithmetic broadcasts like NumPy's.", D + "13-ai-and-numbers.html#tensors", "Tensors", 2),
    ]],
    ["#panel-web", [
      H("@Length", "<b>@Length(1..200)</b> is validation: a title must have 1 to 200 characters. The empty title is rejected with a 400 before <b>add()</b> runs, the third status printed.", D + "11-application-services.html#validation", "Validation"),
      H("@Controller", "<b>@Controller</b> turns the class into routes under <b>/todos</b>; <b>@Get</b> and <b>@Post</b> map its methods to HTTP verbs. Routes and JSON are generated at build time, not found by reflection.", D + "10-web-services.html#controllers", "Controllers"),
      H("shared", "A <b>shared class</b> can be used by many fibers at once: each method runs under the object's lock, taken by the compiler, so the three requests cannot corrupt the list.", C9 + "shared-state-shared-classes", "Shared classes"),
      H("parMap", "<b>parMap</b> sends the three requests at the same time, each on its own fiber, and keeps the statuses in order.", ...PAR),
    ]],
    ["#panel-fibers", [
      H("sleep", "<b>sleep</b> parks only this fiber for 10 ms. Its thread runs other fibers in the meantime.", C9 + "fibers-and-threads", "Fibers and threads"),
      H("Channel", "A <b>Channel</b> is a queue between fibers. With <b>capacity = 4</b>, <b>send()</b> waits while 4 pages are queued (backpressure); <b>for p in pages</b> reads until <b>close()</b>.", C9 + "channels-and-select", "Channels and select"),
      H("Counter", "<b>Counter</b> is a thread-safe counter: the four consumers add to it at the same time with no lock of their own.", D + "22-thread-safe-collections.html", "Thread-safe collections", 2),
      H("async", "Each <b>async</b> starts a consumer as a task owned by <b>main</b>. The four read the channel at the same time; if one fails, the others are cancelled.", ...ENDS),
      H("await", "<b>await</b> waits for each consumer to finish, once the channel is closed and empty.", ...ENDS),
      H("timeout", "<b>timeout</b> runs the block with a deadline. When time runs out, every fiber started inside is cancelled and the result is <b>null</b>: 5 ms is shorter than one 10 ms fetch.", C9 + "cancellation-timeouts-and-races", "Cancellation, timeouts and races"),
      H("parMap", "<b>parMap</b> fetches the three pages at the same time, each on its own fiber.", ...PAR),
    ]],
    ["#panel-cluster", [
      H("simulate", "<b>cluster.simulate</b> starts a 3-node cluster inside this one process, for tests, with nodes you can crash on demand.", D + "16-distributed-systems.html#testing-a-cluster", "Testing a cluster"),
      H("distributed", "<b>distributed</b> splits the list into partitions over the cluster's nodes. What follows reads like list code, but each partition runs on its own node.", D + "16-distributed-systems.html#distributed-collections", "Distributed collections"),
      H("groupBy", "<b>groupBy</b> sends each product's sales to one node, where <b>map</b> adds them up.", D + "16-distributed-systems.html#distributed-collections", "Distributed collections"),
      H("crash", "<b>crash(2)</b> stops node 2. Its partitions run again on the nodes left, so the second <b>collect()</b> prints the same totals.", D + "16-distributed-systems.html#failure-is-a-value", "Failure is a value"),
    ]],
    ["#panel-db", [
      H("live", "<b>s.live(...)</b> subscribes to a live query: the loop gets the rows that match now, then an event for every committed change to them.", "dovy-db/reactive.html", "Reactive queries", 2),
      H("async", "<b>async</b> runs the writer on another fiber while the loop waits. Each statement commits on its own and reaches the loop as an event.", ...ENDS),
      H("next", "<b>live.next()</b> waits for the next event. Only this fiber parks, never a thread; <b>?? break</b> leaves the loop if the stream ends.", "dovy-db/reactive.html", "Reactive queries"),
      H("LiveEvent", "The four kinds of event: the first <b>Snapshot</b>, then rows <b>Added</b>, <b>Changed</b> or <b>Removed</b>. <b>match</b> must handle all four.", "dovy-db/reactive.html", "Reactive queries", 1),
    ]],
    ["#panel-c", [
      H("c", "<b>import c</b> reads C's <b>stdlib.h</b> and gives its functions, types and constants to Dovy as <b>stdlib.*</b>, with no bindings to write.", D + "15-interoperability.html#calling-c", "Calling C", 1),
      H("unsafe", "Code that touches raw memory sits inside <b>unsafe</b>; everything outside it stays checked.", D + "15-interoperability.html#structs-function-pointers-and-memory", "Structs, pointers and memory"),
      H("qsort", "C's own <b>qsort</b>, called directly. <b>descending</b>, a Dovy function, is passed as its comparator, so C calls back into Dovy.", D + "15-interoperability.html#callbacks", "Callbacks"),
    ]],
  ];
  const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const tips = new Map();
  let id = 0;
  SETS.forEach(([sel, hints]) => {
    const code = document.querySelector(sel + " pre code");
    if (!code) return;
    hints.forEach((h) => {
      let seen = 0;
      const nodes = [];
      const walker = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
      while (walker.nextNode()) nodes.push(walker.currentNode);
      nodes.forEach((n) => {
        if (n.parentElement.closest(".tok-com, .tok-str, .hint")) return;
        const text = n.textContent, parts = [];
        let last = 0, m;
        const rx = new RegExp("(?<![\\w@])" + esc(h.word) + "(?!\\w)", "g");
        while ((m = rx.exec(text))) {
          seen += 1;
          if (h.nth && seen !== h.nth) continue;
          parts.push([m.index, m[0]]);
        }
        if (!parts.length) return;
        const frag = document.createDocumentFragment();
        parts.forEach(([at, w]) => {
          frag.appendChild(document.createTextNode(text.slice(last, at)));
          const s = document.createElement("span");
          s.className = "hint"; s.tabIndex = 0; s.textContent = w; s.dataset.tip = String(++id);
          s.setAttribute("aria-label", w + ": " + h.tip.replace(/<[^>]+>/g, ""));
          tips.set(s.dataset.tip, h);
          frag.appendChild(s);
          last = at + w.length;
        });
        frag.appendChild(document.createTextNode(text.slice(last)));
        n.replaceWith(frag);
      });
    });
  });
  if (!tips.size) return;

  let tip = null, owner = null, hideTimer = 0;
  const hide = () => { if (tip) tip.remove(); tip = owner = null; };
  const later = () => { hideTimer = setTimeout(hide, 150); };
  const show = (el) => {
    clearTimeout(hideTimer);
    if (owner === el) return;
    hide();
    owner = el;
    const h = tips.get(el.dataset.tip);
    tip = document.createElement("div");
    tip.className = "hint-tip"; tip.setAttribute("role", "tooltip");
    tip.innerHTML = h.tip + '<br><a href="' + h.href + '">' + h.more + " →</a>";
    tip.addEventListener("mouseenter", () => clearTimeout(hideTimer));
    tip.addEventListener("mouseleave", later);
    document.body.appendChild(tip);
    const r = el.getBoundingClientRect(), w = tip.offsetWidth;
    tip.style.left = Math.max(8, Math.min(window.scrollX + r.left - 12, window.scrollX + document.documentElement.clientWidth - w - 8)) + "px";
    tip.style.top = (window.scrollY + r.bottom + 8) + "px";
  };
  document.querySelectorAll(".hint").forEach((el) => {
    el.addEventListener("mouseenter", () => show(el));
    el.addEventListener("mouseleave", later);
    el.addEventListener("focus", () => show(el));
    el.addEventListener("blur", later);
    el.addEventListener("click", (e) => { e.stopPropagation(); owner === el ? hide() : show(el); });
  });
  document.addEventListener("click", (e) => { if (tip && !tip.contains(e.target)) hide(); });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") hide(); });
})();

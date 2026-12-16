// Home hero: plays the shapes.dovy program as it runs. One line is lit at a
// time; two bars show both loads running at once, then parMap uses two cores.
// With reduced motion, the finished state is shown and nothing moves.
(function () {
  const viz = document.getElementById("run-viz");
  if (!viz) return;
  const pre = viz.parentElement.querySelector("pre");
  const out = viz.parentElement.querySelector(".code-out");
  const $ = (id) => document.getElementById(id);
  const cap = $("rv-caption"), b1 = $("rv-b1"), b2 = $("rv-b2"), c1 = $("rv-c1"), c2 = $("rv-c2"), sum = $("rv-sum"), clock = $("rv-clock");
  const lines = pre.textContent.split("\n");
  const lineOf = (text) => lines.findIndex((l) => l.includes(text));
  const L = {
    wheel: lineOf('async { load("wheel")'), door: lineOf('async { load("door")'),
    await: lineOf("await wheel"), par: lineOf("parMap"), print: lineOf("print("),
  };
  viz.hidden = false;
  pre.classList.add("rv-on");
  const bar = document.createElement("div");
  bar.className = "rv-line";
  pre.appendChild(bar);
  const style = getComputedStyle(pre);
  const lh = parseFloat(style.lineHeight), top0 = parseFloat(style.paddingTop);
  const light = (n) => { bar.style.top = (top0 + n * lh) + "px"; bar.style.height = lh + "px"; bar.style.opacity = n < 0 ? 0 : 1; };
  const say = (t) => { cap.textContent = t; };

  const LOAD_MS = 1500;                 // how long 50 ms of sleep takes on screen
  const finalState = () => {
    light(-1);
    b1.style.width = b2.style.width = "100%";
    b1.classList.add("done"); b2.classList.add("done");
    [c1, c2, sum].forEach((e) => e.classList.add("on"));
    clock.textContent = "≈ 50 ms";
    out.classList.remove("rv-wait");
    say("The wheel and the door loaded at the same time (50 ms, not 100), then their areas were computed on two cores.");
  };
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) { finalState(); return; }

  let timers = [], raf = 0, playing = false;
  const at = (ms, f) => timers.push(setTimeout(f, ms));
  const grow = (el, from, dur) => {
    const t0 = performance.now() + from;
    const step = (now) => {
      const k = Math.min(1, Math.max(0, (now - t0) / dur));
      el.style.width = (k * 100) + "%";
      if (k < 1) requestAnimationFrame(step); else el.classList.add("done");
    };
    requestAnimationFrame(step);
  };
  function play() {
    playing = true;
    timers.forEach(clearTimeout); timers = []; cancelAnimationFrame(raf);
    b1.style.width = b2.style.width = "0"; b1.classList.remove("done"); b2.classList.remove("done");
    [c1, c2, sum].forEach((e) => e.classList.remove("on"));
    out.classList.add("rv-wait"); clock.textContent = "0 ms";
    const start = performance.now() + 300;
    const tick = (now) => {
      const ms = Math.max(0, Math.min(50, ((now - start) / LOAD_MS) * 50));
      clock.textContent = Math.round(ms) + " ms";
      if (ms < 50) raf = requestAnimationFrame(tick);
    };
    at(0, () => { light(L.wheel); say("async starts task 1, loading the wheel, and main goes on at once."); grow(b1, 0, LOAD_MS); raf = requestAnimationFrame(tick); });
    at(300, () => { light(L.door); say("async starts task 2: the wheel and the door now load at the same time."); grow(b2, 0, LOAD_MS); });
    at(1100, () => { light(L.await); say("await parks main until each task is done. If one failed, the other would be cancelled."); });
    at(300 + LOAD_MS + 200, () => { light(L.par); say("parMap runs area() for each shape on its own core."); c1.classList.add("on"); });
    at(300 + LOAD_MS + 500, () => c2.classList.add("on"));
    at(300 + LOAD_MS + 1300, () => { say(".sum() adds the results: 3.14159 + 6.0."); sum.classList.add("on"); });
    at(300 + LOAD_MS + 2200, () => { light(L.print); say("Total ≈ 50 ms: the two loads overlapped."); out.classList.remove("rv-wait"); });
    at(300 + LOAD_MS + 6500, () => { playing = false; if (visible) play(); });
  }
  let visible = false;
  new IntersectionObserver((es) => {
    visible = es[0].isIntersecting;
    if (visible && !playing) play();
  }, { threshold: 0.4 }).observe(viz.parentElement);
})();

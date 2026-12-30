// The books on the home page: one panel that shows each book in turn.
// It waits while the pointer or the keyboard is on it, and stops for good once the visitor picks a book.
(() => {
  const show = document.querySelector(".books-show");
  const list = show && show.querySelector(".books");
  const books = list ? [...list.querySelectorAll(".book")] : [];
  if (books.length < 2) return;

  const EVERY = 6000;
  const bar = document.createElement("div");
  const dots = document.createElement("div");
  bar.className = "books-bar";
  dots.className = "books-dots";
  let now = 0, timer = 0, chosen = false, over = false, inside = false, seen = false;

  const select = n => {
    now = n;
    books.forEach((book, i) => book.classList.toggle("on", i === n));
    [...dots.children].forEach((dot, i) => dot.setAttribute("aria-pressed", String(i === n)));
  };
  const plan = () => {
    clearTimeout(timer);
    if (chosen || over || inside || !seen || document.hidden) return;
    timer = setTimeout(() => { select((now + 1) % books.length); plan(); }, EVERY);
  };

  const button = (label, text, book) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = text;
    b.setAttribute("aria-label", label);
    b.addEventListener("click", () => { chosen = true; select((book() + books.length) % books.length); plan(); });
    return b;
  };
  books.forEach((book, i) => dots.append(button("Show " + book.querySelector("h3").textContent, "", () => i)));
  bar.append(button("Previous book", "\u2039", () => now - 1), dots, button("Next book", "\u203a", () => now + 1));
  show.append(bar);
  list.classList.add("one");
  select(0);

  if (!("IntersectionObserver" in window) || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  list.addEventListener("click", () => { chosen = true; plan(); });
  show.addEventListener("pointerenter", e => { if (e.pointerType !== "touch") { over = true; plan(); } });
  show.addEventListener("pointerleave", () => { over = false; plan(); });
  show.addEventListener("focusin", () => { inside = true; plan(); });
  show.addEventListener("focusout", () => { inside = false; plan(); });
  document.addEventListener("visibilitychange", plan);
  new IntersectionObserver(entries => { seen = entries[entries.length - 1].isIntersecting; plan(); }, { threshold: .4 }).observe(list);
})();

// An address that names the books (/#books, which books.html leads to) opens the page there at once. The
// charts above are drawn a little later: the page stays on the books until then, or until the visitor moves.
(() => {
  const place = document.getElementById("books");
  if (!place || location.hash !== "#books") return;
  const go = () => place.scrollIntoView({ behavior: "instant" });
  const watch = "ResizeObserver" in window ? new ResizeObserver(go) : null;
  const moves = ["wheel", "touchstart", "pointerdown", "keydown"];
  const stop = () => {
    if (watch) watch.disconnect();
    window.removeEventListener("load", go);
    moves.forEach(m => window.removeEventListener(m, stop));
  };
  moves.forEach(m => window.addEventListener(m, stop, { passive: true }));
  window.addEventListener("load", go);
  if (watch) watch.observe(document.body);
  go();
  setTimeout(stop, 4000);
})();

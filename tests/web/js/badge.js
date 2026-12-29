// A module that makes elements of the page (`badge.d.ts`).
export function badge(text, into) {
  const b = document.createElement("b");
  b.textContent = text;
  into.append(b);
  return b;
}

// Dovy website: several videos in one place, a button for each. Leaving a video pauses it. Where the group has
// data-video-tour (the home page), it first shows each of them for 3 seconds, once.
"use strict";

document.querySelectorAll("[data-video-switch]").forEach((group) => {
  const buttons = [...group.querySelectorAll("button")];
  const boxOf = (button) => document.getElementById(button.dataset.shows);
  const show = (button) => {
    for (const b of buttons) {
      const on = b === button, box = boxOf(b);
      b.setAttribute("aria-pressed", String(on));
      box.hidden = !on;
      if (!on) box.querySelectorAll("video").forEach((v) => v.pause());
    }
  };
  let stopTour = () => {};
  buttons.forEach((button) => button.addEventListener("click", () => { stopTour(); show(button); }));
  group.hidden = false;

  // An address that names a video (/#video-dovy-db, which dovy-db-video.html leads to) opens it.
  const named = () => buttons.find((b) => location.hash === "#" + b.dataset.shows);
  const open = () => {
    const button = named();
    if (!button) return;
    button.click();
    const scroll = () => group.parentElement.scrollIntoView({ behavior: "instant" });
    scroll();
    if (document.readyState !== "complete") window.addEventListener("load", scroll, { once: true });
  };
  open();
  window.addEventListener("hashchange", open);

  if (!("videoTour" in group.dataset)) return;
  const place = group.parentElement;

  // The texts under the videos differ in length: all get the height of the longest, so that the page never jumps.
  let width = 0;
  const level = () => {
    if (place.clientWidth === width) return;
    width = place.clientWidth;
    const boxes = buttons.map(boxOf), hidden = boxes.map((box) => box.hidden);
    boxes.forEach((box) => { box.style.minHeight = ""; box.hidden = false; });
    const height = Math.max(...boxes.map((box) => box.offsetHeight));
    boxes.forEach((box, i) => { box.style.minHeight = height + "px"; box.hidden = hidden[i]; });
  };
  level();
  window.addEventListener("resize", level);
  window.addEventListener("load", () => { width = 0; level(); }, { once: true });

  if (named() || !("IntersectionObserver" in window) || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  let at = 0, timer = 0;
  const seen = new IntersectionObserver((entries) => {
    if (!entries.some((e) => e.isIntersecting)) return;
    seen.disconnect();
    // The pictures are fetched before their turn. The videos are not.
    buttons.forEach((b) => { new Image().src = boxOf(b).querySelector("video").poster; });
    timer = setInterval(() => {
      if (document.hidden) return;
      at = (at + 1) % buttons.length;
      show(buttons[at]);
      if (at === 0) stopTour();
    }, 3000);
  }, { threshold: 0.6 });
  // Anything the visitor does here ends it: a press, the keyboard's focus, a video that starts.
  const ends = ["pointerdown", "focusin", "play"];
  stopTour = () => {
    seen.disconnect();
    clearInterval(timer);
    ends.forEach((name) => place.removeEventListener(name, stopTour, true));
  };
  ends.forEach((name) => place.addEventListener(name, stopTour, true));
  seen.observe(place);
});

// Dovy website: two videos in one place (the home page), a button for each. Leaving a video pauses it.
"use strict";

document.querySelectorAll("[data-video-switch]").forEach((group) => {
  const buttons = [...group.querySelectorAll("button")];
  buttons.forEach((button) => button.addEventListener("click", () => {
    for (const b of buttons) {
      const on = b === button, box = document.getElementById(b.dataset.shows);
      b.setAttribute("aria-pressed", String(on));
      box.hidden = !on;
      if (!on) box.querySelectorAll("video").forEach((v) => v.pause());
    }
  }));
  group.hidden = false;
});

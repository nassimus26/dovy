// Dovy website: a video hosted on YouTube, shown as a picture with a play button. Nothing is asked of YouTube
// until the reader presses it; then the player takes the picture's place. Without scripts it is a plain link.
"use strict";

document.querySelectorAll("a.yt-player").forEach((link) => {
  link.addEventListener("click", (e) => {
    if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return; // open the link itself, in a tab
    e.preventDefault();
    const player = document.createElement("iframe");
    player.className = "yt-player";
    player.src = `https://www.youtube-nocookie.com/embed/${link.dataset.video}?autoplay=1&rel=0&playsinline=1`;
    player.title = link.dataset.title;
    player.allow = "autoplay; encrypted-media; fullscreen; picture-in-picture";
    player.allowFullscreen = true;
    player.referrerPolicy = "strict-origin-when-cross-origin";
    link.replaceWith(player);
    player.focus();
  });
});

// Two videos in one place (the home page): a button for each. Leaving a video stops it.
document.querySelectorAll("[data-video-switch]").forEach((group) => {
  const buttons = [...group.querySelectorAll("button")];
  const links = new Map(buttons.map((b) => [b, document.getElementById(b.dataset.shows).querySelector("a.yt-player")]));
  buttons.forEach((button) => button.addEventListener("click", () => {
    for (const b of buttons) {
      const on = b === button, box = document.getElementById(b.dataset.shows);
      b.setAttribute("aria-pressed", String(on));
      box.hidden = !on;
      if (on) continue;
      box.querySelectorAll("video").forEach((v) => v.pause());
      const player = box.querySelector("iframe.yt-player");
      if (player) player.replaceWith(links.get(b));
    }
  }));
  group.hidden = false;
});

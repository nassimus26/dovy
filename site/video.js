// Dovy website: a video shown as a picture with a play button. Nothing is loaded until the reader presses it;
// then the player takes the picture's place: the file named by data-src, and YouTube's player if that file does
// not play. Without scripts the picture is a plain link to YouTube.
"use strict";

document.querySelectorAll("a.yt-player").forEach((link) => {
  const youtube = () => {
    const player = document.createElement("iframe");
    player.className = "yt-player";
    player.src = `https://www.youtube-nocookie.com/embed/${link.dataset.video}?autoplay=1&rel=0&playsinline=1`;
    player.title = link.dataset.title;
    player.allow = "autoplay; encrypted-media; fullscreen; picture-in-picture";
    player.allowFullscreen = true;
    player.referrerPolicy = "strict-origin-when-cross-origin";
    return player;
  };
  const file = () => {
    const player = document.createElement("video");
    player.className = "yt-player";
    player.controls = player.playsInline = true;
    player.poster = link.querySelector("img").src;
    player.setAttribute("aria-label", link.dataset.title);
    const subtitles = document.createElement("track");
    Object.assign(subtitles, { kind: "subtitles", srclang: "en", label: "English", src: link.dataset.subtitles });
    player.append(subtitles);
    player.addEventListener("error", () => {
      if (player.isConnected) player.replaceWith(youtube());
    }, { once: true });
    player.src = link.dataset.src;
    return player;
  };
  link.addEventListener("click", (e) => {
    if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return; // open the link itself, in a tab
    e.preventDefault();
    const player = file();
    link.replaceWith(player);
    player.focus();
    player.play().catch(() => {}); // refused: the player's own button starts it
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

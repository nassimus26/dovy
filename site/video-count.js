// Dovy website: tells the site's own server that a video was started, once per video and page view, so that the
// admin page can show how often each is played. Only the video's name is sent.
"use strict";

document.querySelectorAll("video[data-video]").forEach((video) => {
  video.addEventListener("playing", () => {
    const data = new FormData();
    data.append("v", video.dataset.video);
    navigator.sendBeacon("/video-play.php", data);
  }, { once: true });
});

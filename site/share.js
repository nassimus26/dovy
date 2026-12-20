// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
// The home page's share band: copy the link, the phone's own share sheet,
// and a Google Analytics event per network (no third-party share scripts).
(function () {
  var box = document.querySelector('.share-buttons');
  if (!box) return;
  var url = box.getAttribute('data-url'), text = box.getAttribute('data-text');
  function track(net) {
    if (window.dataLayer) window.dataLayer.push({ event: 'share', share_network: net });
  }
  box.querySelectorAll('a.share-btn').forEach(function (a) {
    a.addEventListener('click', function () { track(a.getAttribute('data-net')); });
  });
  var copy = box.querySelector('.s-copy');
  copy.addEventListener('click', function () {
    var done = function () {
      var label = copy.querySelector('span'); label.textContent = 'Link copied';
      copy.classList.add('ok'); setTimeout(function () { label.textContent = 'Copy link'; copy.classList.remove('ok'); }, 2000);
    };
    if (navigator.clipboard) navigator.clipboard.writeText(url).then(done, function () { prompt('Copy this link:', url); });
    else prompt('Copy this link:', url);
    track('copy');
  });
  var native = box.querySelector('.s-native');
  if (navigator.share) {
    native.hidden = false;
    native.addEventListener('click', function () {
      navigator.share({ title: 'Dovy', text: text, url: url }).catch(function () {});
      track('native');
    });
  }
})();

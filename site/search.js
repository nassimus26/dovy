// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
// The search box: loads search-index.json (written by tools/site/search_index.py
// at deploy) on first use and lists matching pages and sections as you type.
(function () {
  var form = document.querySelector('.site-search');
  if (!form) return;
  var input = form.querySelector('input');
  var list = form.querySelector('.site-search-results');
  var index = null, loading = null, shown = [], active = -1;
  var base = form.getAttribute('data-base') || '';

  function load() {
    if (index || loading) return loading;
    loading = fetch(base + 'search-index.json').then(function (r) { return r.json(); })
      .then(function (d) {
        index = d.map(function (e) {
          return { e: e, p: e.p.toLowerCase(), h: e.h.toLowerCase(), t: e.t.toLowerCase() };
        });
      }).catch(function () { index = []; });
    return loading;
  }
  function esc(s) { return s.replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; }); }
  function mark(s, words) {
    var out = esc(s);
    words.forEach(function (w) {
      if (w.length < 2) return;
      out = out.replace(new RegExp('(' + w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + ')', 'ig'), '<mark>$1</mark>');
    });
    return out;
  }
  function snippet(t, words) {
    var lower = t.toLowerCase(), at = -1;
    for (var i = 0; i < words.length && at < 0; i++) at = lower.indexOf(words[i].toLowerCase());
    if (at < 60) return t.length > 170 ? t.slice(0, 170).replace(/\s+\S*$/, '') + '…' : t;
    var start = t.lastIndexOf(' ', at - 50) + 1, end = Math.min(t.length, start + 170);
    return '…' + t.slice(start, end).replace(/\s+\S*$/, '') + (end < t.length ? '…' : '');
  }
  function search(q) {
    var words = q.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length || !index) return [];
    var res = [];
    for (var i = 0; i < index.length; i++) {
      var x = index[i], score = 0, ok = true;
      for (var j = 0; j < words.length; j++) {
        var w = words[j], s = 0;
        if (x.h.indexOf(w) >= 0) s += x.h.indexOf(w) === 0 ? 12 : 8;
        if (x.p.indexOf(w) >= 0) s += 5;
        if (x.t.indexOf(w) >= 0) s += 2;
        if (!s) { ok = false; break; }
        score += s;
      }
      if (ok) {
        if (!x.e.h) score += 3;
        if (x.e.u.indexOf('spec/') === 0) score -= 1;
        res.push([score, x.e]);
      }
    }
    res.sort(function (a, b) { return b[0] - a[0]; });
    return res.slice(0, 10).map(function (r) { return r[1]; });
  }
  function render() {
    var q = input.value.trim();
    if (!q) { list.hidden = true; list.innerHTML = ''; return; }
    shown = search(q); active = -1;
    var words = q.split(/\s+/);
    if (!shown.length) {
      list.innerHTML = '<li class="none">No page matches “' + esc(q) + '”.</li>';
    } else {
      list.innerHTML = shown.map(function (e, i) {
        return '<li><a href="' + base + esc(e.u) + '" data-i="' + i + '"><span class="sr-title">' +
          mark(e.h || e.p, words) + '</span>' + (e.h ? '<span class="sr-page">' + esc(e.p) + '</span>' : '') +
          (e.t ? '<span class="sr-text">' + mark(snippet(e.t, words), words) + '</span>' : '') + '</a></li>';
      }).join('');
    }
    list.hidden = false;
  }
  function highlight(i) {
    var links = list.querySelectorAll('a');
    if (!links.length) return;
    active = (i + links.length) % links.length;
    links.forEach(function (a, k) { a.classList.toggle('active', k === active); });
    links[active].scrollIntoView({ block: 'nearest' });
  }
  input.addEventListener('focus', function () { load().then(render); });
  input.addEventListener('input', function () { load().then(render); });
  input.addEventListener('keydown', function (ev) {
    if (ev.key === 'ArrowDown') { ev.preventDefault(); highlight(active + 1); }
    else if (ev.key === 'ArrowUp') { ev.preventDefault(); highlight(active - 1); }
    else if (ev.key === 'Escape') { list.hidden = true; input.blur(); }
  });
  form.addEventListener('submit', function (ev) {
    ev.preventDefault();
    load().then(function () {
      render();
      var pick = shown[active >= 0 ? active : 0];
      if (pick) location.href = base + pick.u;
    });
  });
  document.addEventListener('click', function (ev) { if (!form.contains(ev.target)) list.hidden = true; });
  document.addEventListener('keydown', function (ev) {
    if (ev.key === '/' && document.activeElement !== input && !/INPUT|TEXTAREA|SELECT/.test(document.activeElement.tagName)) {
      ev.preventDefault(); input.focus();
    }
  });
})();

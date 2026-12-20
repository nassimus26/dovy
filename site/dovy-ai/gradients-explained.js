// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
// The live charts of gradients-explained.html.
(function () {
  var NS = 'http://www.w3.org/2000/svg';
  function el(tag, attrs, parent) {
    var e = document.createElementNS(NS, tag);
    for (var k in attrs) e.setAttribute(k, attrs[k]);
    if (parent) parent.appendChild(e);
    return e;
  }
  function plot(svg, f, x0, x1, y0, y1, ticks) {
    var W = 520, H = 300, L = 40, R = 12, T = 12, B = 28;
    var sx = function (x) { return L + (x - x0) / (x1 - x0) * (W - L - R); };
    var sy = function (y) { return H - B - (y - y0) / (y1 - y0) * (H - T - B); };
    svg.innerHTML = '';
    ticks.y.forEach(function (v) {
      el('line', { x1: L, x2: W - R, y1: sy(v), y2: sy(v), class: 'ge-grid' }, svg);
      el('text', { x: L - 6, y: sy(v) + 4, 'text-anchor': 'end', class: 'ge-tick' }, svg).textContent = v;
    });
    ticks.x.forEach(function (v) {
      el('text', { x: sx(v), y: H - 8, 'text-anchor': 'middle', class: 'ge-tick' }, svg).textContent = v;
    });
    var d = '';
    for (var i = 0; i <= 200; i++) {
      var x = x0 + (x1 - x0) * i / 200, y = f(x);
      d += (i ? 'L' : 'M') + sx(x).toFixed(1) + ' ' + sy(Math.min(y, y1 + 5)).toFixed(1);
    }
    el('path', { d: d, class: 'ge-curve' }, svg);
    return { sx: sx, sy: sy };
  }

  // 1. The tangent of x².
  var tsvg = document.getElementById('tangent');
  if (tsvg) {
    var tx = document.getElementById('tx');
    var drawT = function () {
      var x = parseFloat(tx.value), s = plot(tsvg, function (v) { return v * v; }, -4, 4, -1, 16, { x: [-4, -3, -2, -1, 0, 1, 2, 3, 4], y: [0, 4, 8, 12, 16] });
      var m = 2 * x, a = x - 1.2, b = x + 1.2;
      el('line', { x1: s.sx(a), y1: s.sy(x * x + m * (a - x)), x2: s.sx(b), y2: s.sy(x * x + m * (b - x)), class: 'ge-tan' }, tsvg);
      el('circle', { cx: s.sx(x), cy: s.sy(x * x), r: 6, class: 'ge-dot' }, tsvg);
      document.getElementById('txv').textContent = x.toFixed(1);
      document.getElementById('tval').textContent = (x * x).toFixed(2);
      document.getElementById('tder').textContent = m.toFixed(2);
      document.getElementById('tmean').textContent = Math.abs(m) < 0.05 ? 'flat (a minimum)' : m > 0 ? 'rising' : 'falling';
    };
    tx.addEventListener('input', drawT); drawT();
  }

  // 2. Gradient descent on (w − 3)².
  var dsvg = document.getElementById('descent');
  if (dsvg) {
    var w = 8, steps = 0, trail = [8], lr = document.getElementById('lr');
    var loss = function (v) { return (v - 3) * (v - 3); };
    var drawD = function () {
      var s = plot(dsvg, loss, -4, 10, -2, 50, { x: [-4, -2, 0, 2, 3, 4, 6, 8, 10], y: [0, 10, 20, 30, 40, 50] });
      el('circle', { cx: s.sx(3), cy: s.sy(0), r: 5, class: 'ge-target' }, dsvg);
      el('text', { x: s.sx(3), y: s.sy(0) - 12, 'text-anchor': 'middle', class: 'ge-tlabel' }, dsvg).textContent = 'best: w = 3';
      for (var i = 1; i < trail.length; i++) {
        var p = trail[i - 1], q = trail[i];
        if (Math.abs(p) > 40 || Math.abs(q) > 40) continue;
        el('line', { x1: s.sx(Math.max(-4, Math.min(10, p))), y1: s.sy(Math.min(50, loss(p))), x2: s.sx(Math.max(-4, Math.min(10, q))), y2: s.sy(Math.min(50, loss(q))), class: 'ge-trail' }, dsvg);
      }
      var vw = Math.max(-4, Math.min(10, w));
      el('circle', { cx: s.sx(vw), cy: s.sy(Math.min(50, loss(w))), r: 7, class: 'ge-dot' }, dsvg);
      var fmt = function (v) { return Math.abs(v) > 1e6 ? v.toExponential(2) : v.toFixed(3); };
      document.getElementById('dw').textContent = fmt(w);
      document.getElementById('dl').textContent = fmt(loss(w));
      document.getElementById('dd').textContent = fmt(2 * (w - 3));
      document.getElementById('ds').textContent = steps;
      document.getElementById('lrv').textContent = parseFloat(lr.value).toFixed(2);
      var h = document.getElementById('dhint');
      if (Math.abs(w - 3) > 12) h.textContent = 'The learning rate is too large: each step jumps past the valley and lands higher up, so the weight runs away. Lower it and start again.';
      else if (steps && Math.abs(w - 3) < 0.001) h.textContent = 'Arrived: the derivative is almost zero, so the steps have become tiny. The weight found 3 by following slopes only.';
      else h.textContent = 'Each step moves w against the slope, towards 3. Try a learning rate above 1: the steps overshoot and the weight runs away. Choosing it well is part of training.';
    };
    var step = function (n) { for (var i = 0; i < n; i++) { w = w - parseFloat(lr.value) * 2 * (w - 3); steps++; trail.push(w); } drawD(); };
    document.getElementById('step1').onclick = function () { step(1); };
    document.getElementById('step10').onclick = function () { step(10); };
    document.getElementById('reset').onclick = function () { w = 8; steps = 0; trail = [8]; drawD(); };
    lr.addEventListener('input', drawD); drawD();
  }

  // 3. Reverse and forward mode pictures.
  function fan(g, many, oneLabel, manyLabel, down) {
    if (!g) return;
    var yOne = down ? 40 : 130, yMany = down ? 130 : 40;
    for (var i = 0; i < many; i++) {
      var x = 30 + i * 45;
      el('line', { x1: 120, y1: yOne, x2: x, y2: yMany, class: 'ge-edge' }, g);
      el('circle', { cx: x, cy: yMany, r: 11, class: 'ge-node' }, g);
    }
    el('circle', { cx: 120, cy: yOne, r: 16, class: 'ge-node big' }, g);
    el('path', { d: down ? 'M120 62 L120 100 M112 92 L120 102 L128 92' : 'M120 108 L120 70 M112 78 L120 68 L128 78', class: 'ge-arrow' }, g);
    el('text', { x: 120, y: down ? 18 : 162, 'text-anchor': 'middle', class: 'ge-tick' }, g).textContent = oneLabel;
    el('text', { x: 120, y: down ? 162 : 18, 'text-anchor': 'middle', class: 'ge-tick' }, g).textContent = manyLabel;
  }
  fan(document.getElementById('rev'), 5, 'one loss', 'many parameters', false);
  fan(document.getElementById('fwd'), 5, 'one input', 'many outputs', true);

  // 4. The XOR network: 2 inputs, 8 hidden, 1 output.
  var net = document.getElementById('xornet');
  if (net) {
    var ins = [95, 165], hid = [], out = [130];
    for (var h = 0; h < 8; h++) hid.push(25 + h * 28);
    ins.forEach(function (y) { hid.forEach(function (z) { el('line', { x1: 90, y1: y, x2: 260, y2: z, class: 'ge-edge' }, net); }); });
    hid.forEach(function (z) { el('line', { x1: 260, y1: z, x2: 430, y2: out[0], class: 'ge-edge' }, net); });
    ins.forEach(function (y, k) { el('circle', { cx: 90, cy: y, r: 17, class: 'ge-node big' }, net); el('text', { x: 90, y: y + 5, 'text-anchor': 'middle', class: 'ge-tick' }, net).textContent = k ? 'B' : 'A'; });
    hid.forEach(function (z) { el('circle', { cx: 260, cy: z, r: 10, class: 'ge-node' }, net); });
    el('circle', { cx: 430, cy: out[0], r: 17, class: 'ge-node big' }, net);
    [['input: 2', 90], ['hidden, tanh: 8', 260], ['output: 1', 430]].forEach(function (t) { el('text', { x: t[1], y: 252, 'text-anchor': 'middle', class: 'ge-tick' }, net).textContent = t[0]; });
  }

  // 5. Gradient memory.
  var mp = document.getElementById('mp');
  if (mp) {
    var bytes = 4;
    var drawM = function () {
      var p = parseInt(mp.value, 10), all = p * bytes, one = all / 32;
      document.getElementById('mpv').textContent = p + ' billion';
      document.getElementById('mall').textContent = all.toFixed(1) + ' GB';
      document.getElementById('mone').textContent = (one < 1 ? Math.round(one * 1000) + ' MB' : one.toFixed(1) + ' GB') + ' (if 32 layers)';
    };
    document.querySelectorAll('.seg').forEach(function (b) {
      b.onclick = function () {
        document.querySelectorAll('.seg').forEach(function (o) { o.classList.toggle('on', o === b); });
        bytes = parseInt(b.getAttribute('data-b'), 10); drawM();
      };
    });
    mp.addEventListener('input', drawM); drawM();
  }
})();

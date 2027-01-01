'use strict';
const at = JSON.parse(document.getElementById('studio').textContent);
const by = id => document.getElementById(id);
const WIDE = 176, HIGH = 56, NL = '\n';
const S = { name: at.name, base: at.base, live: at.live, version: at.version, design: at.design, problems: [], steps: [], picked: null, line: null, trial: null, painted: false, dirty: false, checked: false, versions: at.versions, input: 'null', panel: '', missing: [], ask: [], code: '' };

function el(tag, props, ...inside) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k === 'class') e.className = v;
    else if (k in e && typeof v !== 'string') e[k] = v;
    else if (v !== false && v != null) e.setAttribute(k, v);
  }
  for (const x of inside.flat()) if (x != null && x !== '') e.append(x);
  return e;
}
const SVG = 'http://www.w3.org/2000/svg';
function draw(tag, props) {
  const e = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(props)) e.setAttribute(k, v);
  return e;
}
function icon(paths) {
  const s = draw('svg', { width: 18, height: 18, viewBox: '0 0 18 18', fill: 'none', stroke: 'currentColor', 'stroke-width': 1.5, 'stroke-linecap': 'round', 'stroke-linejoin': 'round', 'aria-hidden': 'true' });
  for (const d of paths) s.append(draw('path', { d }));
  return s;
}
const ICONS = {
  service: ['M9 2 a7 7 0 1 0 .01 0', 'M2.5 9 H15.5', 'M9 2 C5.5 6 5.5 12 9 16 C12.5 12 12.5 6 9 2'],
  query: ['M3 4.5 C3 2.5 15 2.5 15 4.5 C15 6.5 3 6.5 3 4.5', 'M3 4.5 V13.5 C3 15.5 15 15.5 15 13.5 V4.5', 'M3 9 C3 11 15 11 15 9'],
  ask: ['M9 9 a3 3 0 1 0 -.01 0', 'M3.5 15.5 C4 11.5 14 11.5 14.5 15.5'],
  script: ['M6 5 L2.5 9 L6 13', 'M12 5 L15.5 9 L12 13', 'M10 3.5 L8 14.5'],
  run: ['M2.5 3.5 H15.5 V14.5 H2.5 Z', 'M5.5 7 L8 9.2 L5.5 11.4', 'M9.5 11.8 H12.5'],
  task: ['M9 2.2 L15 5.5 V12.5 L9 15.8 L3 12.5 V5.5 Z', 'M3 5.5 L9 9 L15 5.5', 'M9 9 V15.8'],
};

// ------------------------------------------------------- kinds of steps

const kindOf = kind => kind.split(':')[0];
const KINDS = [];
if (at.services.length) KINDS.push({ kind: 'service', name: 'Service call', about: 'Read from a service, or send to it', first: 'call' });
if (at.databases.length) KINDS.push({ kind: 'query', name: 'Database query', about: 'Run one SQL statement', first: 'query' });
for (const t of at.tasks) KINDS.push({ kind: 'task:' + t.name, name: t.title, about: t.about, first: t.name.replace(/[^A-Za-z0-9_]/g, '_') });
KINDS.push({ kind: 'ask', name: 'Question', about: 'Wait until someone says yes', first: 'ask' });
if (at.may.write) KINDS.push({ kind: 'script', name: 'Dovy script', about: 'Any logic, in a few lines', first: 'script' });
if (at.may.command) for (const r of at.runners) KINDS.push({ kind: 'run:' + r.name, name: r.name, about: r.about || 'A program of the server', first: r.name.toLowerCase().replace(/[^a-z0-9_]/g, '_') });
const titleOf = kind => (KINDS.find(k => k.kind === kind) || { name: { script: 'Dovy script' }[kind] || kind.replace(/^(task|run):/, '') }).name;

// --------------------------------------------------------- the design

const steps = () => S.design.steps;
const find = name => steps().find(s => s.name === name);
const waitsFor = s => s.each && !s.after.includes(s.each) ? s.after.concat(s.each) : s.after;
const past = [], ahead = [];
let kept = JSON.stringify(S.design);

// Every change ends here: it can be taken back, and is looked at.
function changed(quiet) {
  const now = JSON.stringify(S.design);
  if (now === kept) return;
  if (!quiet || !past.length || Date.now() - changed.last > 900) past.push(kept);
  changed.last = Date.now();
  if (past.length > 200) past.shift();
  ahead.length = 0;
  kept = now;
  touched();
}
changed.last = 0;
function touched() {
  S.ask = [];
  S.dirty = true; S.painted = false; S.checked = false;
  drawAll();
  soon();
}
function undo(from, to) {
  if (!from.length) return;
  to.push(kept);
  kept = from.pop();
  S.design = JSON.parse(kept);
  if (S.picked && !find(S.picked)) pick(null);
  touched();
  showPanel();
  mode(S.design.mode);
}

function freeName(first) {
  const taken = n => steps().some(s => s.name.toLowerCase() === n.toLowerCase());
  let n = 1;
  if (first !== 'ask' && !/_?\d$/.test(first) && first.length > 8 && !taken(first)) return first;
  while (taken(first + '_' + n)) n++;
  return first + '_' + n;
}
function add(kind, x, y) {
  const k = KINDS.find(k => k.kind === kind);
  const fields = {};
  if (kind === 'service') { const s = at.services[0]; fields.service = at.services.length === 1 ? s.name : ''; fields.method = s.methods.includes('GET') ? 'GET' : s.methods[0]; }
  if (kind === 'query' && at.databases.length === 1) fields.database = at.databases[0].name;
  if (kind === 'script') fields.script = 'return 1';
  const s = { name: freeName(k.first), kind, after: [], each: '', whenever: 'Succeeded', onlyIf: '', attempts: 3, seconds: 0, x: Math.max(0, Math.round(x / 10) * 10), y: Math.max(0, Math.round(y / 10) * 10), fields };
  steps().push(s);
  S.picked = s.name; S.line = null; S.panel = 'step';
  changed();
  showPanel();
  reveal();
  return s;
}
function remove(name) {
  S.design.steps = steps().filter(s => s.name !== name);
  for (const s of steps()) { s.after = s.after.filter(a => a !== name); if (s.each === name) s.each = ''; }
  pick(null);
  changed();
}
function rename(s, to) {
  const was = s.name;
  if (was === to) return;
  const word = new RegExp('(^|[^A-Za-z0-9_.])' + was + '(?![A-Za-z0-9_])', 'g');
  for (const o of steps()) {
    o.after = o.after.map(a => a === was ? to : a);
    if (o.each === was) o.each = to;
    if (!was || !follows(o.name, to)) continue;
    o.onlyIf = o.onlyIf.replace(word, '$1' + to);
    for (const f of Object.keys(o.fields)) o.fields[f] = o.kind === 'script' ? o.fields[f].replace(word, '$1' + to) : o.fields[f].replace(/\{\{[^}]*\}\}/g, m => m.replace(word, '$1' + to));
  }
  s.name = to;
  if (S.picked === was) S.picked = to;
  changed(true);
}
// Whether `a` comes after `b`, by any way.
function follows(a, b) {
  const seen = new Set(), next = [a];
  while (next.length) {
    const n = next.pop();
    if (n === b) return true;
    if (seen.has(n)) continue;
    seen.add(n);
    const s = find(n);
    if (s) next.push(...waitsFor(s));
  }
  return false;
}
const canJoin = (from, to) => from !== to && find(to) && !waitsFor(find(to)).includes(from) && !follows(from, to);
function join(from, to) {
  if (!canJoin(from, to)) return;
  find(to).after.push(from);
  S.line = null;
  changed();
  showPanel();
}
function cut(from, to) {
  const s = find(to);
  s.after = s.after.filter(a => a !== from);
  if (s.each === from) s.each = '';
  S.line = null;
  changed();
  showPanel();
}

// ------------------------------------------------------- the drawing

// How large it is drawn, 1 for as it is.
let size = 1;
function resize(to) {
  size = Math.max(0.4, Math.min(1.5, to));
  paper.style.transform = size === 1 ? '' : `scale(${size})`;
  drawAll();
}
function fit() {
  const list = shown();
  const wide = Math.max(1, ...list.map(s => s.x + WIDE + 12)), high = Math.max(1, ...list.map(s => s.y + HIGH + 12));
  resize(Math.min(1, field.clientWidth / wide, field.clientHeight / high));
  field.scrollTo(0, 0);
}

const field = by('field'), paper = by('paper'), lines = by('lines');

// Where a line leaves and arrives: the sides that face each other.
function route(a, b) {
  const right = b.x - (a.x + WIDE), left = a.x - (b.x + WIDE), down = b.y - (a.y + HIGH), up = a.y - (b.y + HIGH);
  const best = Math.max(right, left - 30, down, up);
  if (best === right || right > 24) return [side(a, 'right'), side(b, 'left')];
  if (best === down) return [side(a, 'bottom'), side(b, 'top')];
  if (best === up) return [side(a, 'top'), side(b, 'bottom')];
  return [side(a, 'left'), side(b, 'right')];
}
function side(s, which) {
  return { right: [s.x + WIDE, s.y + HIGH / 2, 1, 0], left: [s.x, s.y + HIGH / 2, -1, 0], top: [s.x + WIDE / 2, s.y, 0, -1], bottom: [s.x + WIDE / 2, s.y + HIGH, 0, 1] }[which];
}
function curve(p, q) {
  // Half the way between two sides that face each other, more around a corner.
  const dx = Math.abs(p[0] - q[0]), dy = Math.abs(p[1] - q[1]);
  const far = Math.max(26, Math.min(120, p[2] && q[2] ? dx / 2 : p[3] && q[3] ? dy / 2 : (dx + dy) / 3));
  const end = [q[0] + q[2] * 5, q[1] + q[3] * 5];
  return `M${p[0]} ${p[1]} C${p[0] + p[2] * far} ${p[1] + p[3] * far} ${end[0] + q[2] * far} ${end[1] + q[3] * far} ${end[0]} ${end[1]}`;
}

// A script's steps get their place from what they wait for.
function placed(list) {
  const column = {}, high = {};
  const all = list.map(s => {
    const c = Math.max(-1, ...s.after.map(a => column[a] ?? -1)) + 1;
    column[s.name] = c;
    high[c] = (high[c] ?? 0) + 1;
    return { ...s, c, row: high[c] - 1 };
  });
  const most = Math.max(0, ...Object.values(high));
  return all.map(s => ({ ...s, x: 24 + s.c * (WIDE + 64), y: 24 + (s.row + (most - high[s.c]) / 2) * (HIGH + 22) }));
}
// A step that was drawn before stays where it was.
function kept_places(list) {
  const out = [];
  for (const s of list) {
    const was = find(s.name);
    if (was) { out.push({ ...s, x: was.x, y: was.y }); continue; }
    const before = s.after.map(a => out.find(o => o.name === a) || find(a)).filter(Boolean);
    let x = before.length ? Math.max(...before.map(b => b.x)) + WIDE + 64 : 40, y = before.length ? before[0].y : 40;
    while (out.concat(steps()).some(o => Math.abs(o.x - x) < WIDE && Math.abs(o.y - y) < HIGH + 10)) y += HIGH + 24;
    out.push({ ...s, x, y });
  }
  return out;
}
const shown = () => S.design.mode !== 'script' ? steps() : S.steps.some(s => find(s.name)) ? kept_places(S.steps) : placed(S.steps);
// What a function of the script does first shows on its box.
function kindIn(s) {
  if (s.ask) return 'ask';
  if (s.kind.includes(':')) return kindOf(s.kind);
  const from = S.design.script.search(new RegExp('^fun ' + s.kind + '\\(', 'm'));
  const body = from < 0 ? '' : S.design.script.slice(from).split(/\n(?=\S)(?!\})/)[0];
  const does = body.match(/\bflow\.(get|send|query|task)\(/);
  return does ? { get: 'service', send: 'service', query: 'query', task: 'task' }[does[1]] : 'script';
}

function wrongs(name) { return S.problems.filter(p => p.step === name); }

function drawAll() {
  const list = shown(), own = S.design.mode !== 'script';
  const there = new Map([...paper.querySelectorAll('.box')].map(b => [b.dataset.name, b]));
  const names = new Set(list.map(s => s.name));
  for (const [n, b] of there) if (!names.has(n)) b.remove();
  for (const s of list) {
    let b = there.get(s.name);
    if (b && !b.isConnected) b = null;
    if (!b) {
      b = el('div', { class: 'box', tabindex: '0', role: 'button' }, el('i', { class: 'edge' }), el('span', { class: 'mark' }), el('span', { class: 'words' }, el('b'), el('small')), el('em'), ['top', 'right', 'bottom', 'left'].map(p => el('i', { class: 'port ' + p })));
      b.dataset.name = s.name;
      paper.append(b);
    }
    b.style.left = s.x + 'px';
    b.style.top = s.y + 'px';
    const state = S.painted && S.trial && S.trial.steps[s.name];
    const wrong = own ? wrongs(s.name) : [];
    const kind = own ? kindOf(s.kind) : kindIn(s);
    b.className = 'box k-' + kind + (state ? ' s-' + state.state : '') + (S.picked === s.name ? ' picked' : '') + (own ? ' own' : '') + (s.each ? ' many' : '') + (wrong.length && S.checked ? ' wrong' : '');
    const mark = b.querySelector('.mark');
    if (mark.dataset.kind !== kind) { mark.dataset.kind = kind; mark.replaceChildren(icon(ICONS[kind])); }
    b.querySelector('b').textContent = s.name || 'no name';
    b.querySelector('small').textContent = state ? state.items && !state.took ? `${state.over} of ${state.items} done` : (state.items ? state.items + ' items' : state.state === 'succeeded' && state.took ? 'done' : state.state) + (state.took ? ', ' + state.took : '') : own ? titleOf(s.kind) + (s.each ? ', each item' : '') : find(s.name) && kindOf(find(s.name).kind) === kind ? titleOf(find(s.name).kind) + (s.each ? ', each item' : '') : s.ask ? 'Question' : (/:|^script$/.test(s.kind) ? titleOf(s.kind) : s.kind + '()') + (s.each ? ', each item' : '');
    const em = b.querySelector('em');
    em.textContent = wrong.length && S.checked ? '!' : '';
    em.title = wrong.map(p => p.message).join(NL);
    b.setAttribute('aria-label', s.name + ', ' + b.querySelector('small').textContent + (wrong.length ? ', ' + wrong[0].message : ''));
  }
  const at = new Map(list.map(s => [s.name, s]));
  const drawn = [];
  for (const s of list) for (const a of waitsFor({ after: s.after, each: s.each })) {
    const from = at.get(a);
    if (!from) continue;
    const d = curve(...route(from, s));
    const on = S.line && S.line[0] === a && S.line[1] === s.name;
    const ran = S.painted && S.trial && S.trial.steps[s.name] && S.trial.steps[a] && S.trial.steps[a].state === 'succeeded' && !['waiting', 'blocked', 'skipped'].includes(S.trial.steps[s.name].state);
    const g = draw('g', { class: 'line' + (on ? ' picked' : '') + (s.each === a ? ' each' : '') + (ran ? ' ran' : ''), 'data-from': a, 'data-to': s.name });
    g.append(draw('path', { class: 'near', d }), draw('path', { class: 'way', d, 'marker-end': on ? 'url(#tip-on)' : ran ? 'url(#tip-ran)' : 'url(#tip)' }));
    drawn.push(g);
    if (on) {
      const p = draw('path', { d }), m = p.getPointAtLength(p.getTotalLength() / 2);
      const x = draw('g', { class: 'cut', transform: `translate(${m.x} ${m.y})` });
      x.append(draw('circle', { r: 10 }), draw('path', { d: 'M-3.5 -3.5 L3.5 3.5 M3.5 -3.5 L-3.5 3.5' }));
      g.append(x);
    }
  }
  lines.querySelectorAll('.line').forEach(g => g.remove());
  lines.append(...drawn);
  const w = Math.max((field.clientWidth - 2) / size, ...list.map(s => s.x + WIDE + 80)), h = Math.max((field.clientHeight - 2) / size, ...list.map(s => s.y + HIGH + 80));
  paper.style.width = lines.style.width = w + 'px';
  paper.style.height = lines.style.height = h + 'px';
  by('empty').hidden = !own || list.length > 0;
  drawBar();
}

function pick(name) {
  S.picked = name; S.line = null; S.panel = name ? 'step' : '';
  drawAll();
  showPanel();
  if (name) reveal();
}
function reveal() { paper.querySelector('.box.picked')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }); }

// --------------------------------------------- the pointer on the drawing

function spot(e) {
  const r = paper.getBoundingClientRect();
  return [(e.clientX - r.left) / size, (e.clientY - r.top) / size];
}
function follow(e, move, end) {
  const id = e.pointerId;
  const go = x => { if (x.pointerId === id) move(x); };
  const stop = x => {
    if (x.pointerId !== id) return;
    removeEventListener('pointermove', go); removeEventListener('pointerup', stop); removeEventListener('pointercancel', stop);
    end(x, x.type === 'pointercancel');
  };
  addEventListener('pointermove', go); addEventListener('pointerup', stop); addEventListener('pointercancel', stop);
}

paper.addEventListener('pointerdown', e => {
  if (e.button) return;
  const box = e.target.closest('.box'), port = e.target.closest('.port'), line = e.target.closest('.line');
  if (e.target.closest('.cut')) { cut(...S.line); return; }
  if (line && S.design.mode !== 'script') { S.line = [line.dataset.from, line.dataset.to]; S.picked = null; S.panel = ''; drawAll(); showPanel(); return; }
  if (!box) { if (S.picked || S.line) pick(null); return; }
  if (S.design.mode === 'script') { pick(box.dataset.name); return; }
  e.preventDefault();
  if (document.activeElement) document.activeElement.blur();
  if (port) pull(e, box, port); else move(e, box);
});
function move(e, box) {
  const s = find(box.dataset.name), [x, y] = spot(e), was = [s.x, s.y];
  let moved = false;
  follow(e, m => {
    const [a, b] = spot(m);
    if (!moved && Math.hypot(a - x, b - y) < 4) return;
    moved = true;
    box.classList.add('moving');
    s.x = Math.max(0, Math.round((was[0] + a - x) / 10) * 10);
    s.y = Math.max(0, Math.round((was[1] + b - y) / 10) * 10);
    drawAll();
    box.classList.add('moving');
  }, () => {
    box.classList.remove('moving');
    if (moved) { const p = S.painted; changed(); S.painted = p; drawAll(); }
    if (S.picked !== s.name || S.panel !== 'step') pick(s.name);
  });
}
// A line from a dot, which follows the pointer to the step it reaches.
function pull(e, box, port) {
  const from = box.dataset.name, start = side(find(from), port.classList[1]);
  const way = draw('path', { class: 'pull', 'marker-end': 'url(#tip-on)' });
  lines.append(way);
  let to = null;
  paper.classList.add('pulling');
  follow(e, m => {
    const [x, y] = spot(m);
    const over = document.elementsFromPoint(m.clientX, m.clientY).map(t => t.closest('.box')).find(b => b && b !== box);
    paper.querySelectorAll('.target, .refused').forEach(b => b.classList.remove('target', 'refused'));
    to = null;
    if (over) {
      const ok = canJoin(from, over.dataset.name);
      over.classList.add(ok ? 'target' : 'refused');
      if (ok) to = over.dataset.name;
    }
    const dx = x - start[0], dy = y - start[1], far = Math.min(90, Math.hypot(dx, dy) / 2);
    way.setAttribute('d', `M${start[0]} ${start[1]} C${start[0] + start[2] * far} ${start[1] + start[3] * far} ${x - Math.sign(dx) * far * (Math.abs(dx) > Math.abs(dy) ? 1 : 0)} ${y - Math.sign(dy) * far * (Math.abs(dx) > Math.abs(dy) ? 0 : 1)} ${x} ${y}`);
  }, () => {
    way.remove();
    paper.classList.remove('pulling');
    paper.querySelectorAll('.target, .refused').forEach(b => b.classList.remove('target', 'refused'));
    if (to) join(from, to);
  });
}

// ---------------------------------------------------------- the palette

function palette() {
  by('palette').append(el('h2', {}, 'Steps'), ...KINDS.map(k => {
    const b = el('button', { type: 'button', class: 'kind k-' + kindOf(k.kind), title: k.about }, el('span', { class: 'mark' }, icon(ICONS[kindOf(k.kind)])), el('span', { class: 'words' }, el('b', {}, k.name), el('small', {}, k.about)));
    b.dataset.kind = k.kind;
    b.addEventListener('pointerdown', e => {
      if (e.button) return;
      let ghost = null;
      const [x, y] = [e.clientX, e.clientY];
      if (e.pointerType !== 'mouse') return;
      e.preventDefault();
      follow(e, m => {
        if (!ghost) {
          if (Math.hypot(m.clientX - x, m.clientY - y) < 5) return;
          ghost = el('div', { class: 'box ghost k-' + kindOf(k.kind) }, el('i', { class: 'edge' }), el('span', { class: 'mark' }, icon(ICONS[kindOf(k.kind)])), el('span', { class: 'words' }, el('b', {}, k.name), el('small', {}, 'drop it on the drawing')));
          document.body.append(ghost);
        }
        ghost.style.left = m.clientX - WIDE / 2 + 'px';
        ghost.style.top = m.clientY - HIGH / 2 + 'px';
        const r = field.getBoundingClientRect();
        ghost.classList.toggle('over', m.clientX > r.left && m.clientX < r.right && m.clientY > r.top && m.clientY < r.bottom);
      }, (m, gone) => {
        if (!ghost) { if (!gone) beside(k.kind); return; }
        const over = ghost.classList.contains('over');
        ghost.remove();
        if (over && !gone) { const [a, c] = spot(m); add(k.kind, a - WIDE / 2, c - HIGH / 2); }
      });
    });
    b.addEventListener('click', e => { if (e.detail === 0 || e.pointerType !== 'mouse') beside(k.kind); });
    return b;
  }));
}
// Without dragging: beside the chosen step, joined to it, or where there is
// room.
function beside(kind) {
  const last = find(S.picked) || steps()[steps().length - 1];
  let x = last ? last.x + WIDE + 60 : 40, y = last ? last.y : 40;
  while (steps().some(s => Math.abs(s.x - x) < WIDE && Math.abs(s.y - y) < HIGH + 10)) y += HIGH + 24;
  const from = S.picked;
  const s = add(kind, x, y);
  if (from) join(from, s.name);
  reveal();
}

// ------------------------------------------------- the settings beside it

const panel = by('panel');
function close() { return el('button', { type: 'button', class: 'close', 'aria-label': 'Close', onclick: () => { S.panel = ''; pick(null); } }, icon(['M4 4 L14 14', 'M14 4 L4 14'])); }

function row(label, input, note, name) {
  const r = el('label', { class: 'field' }, el('span', {}, label), input, note ? el('small', {}, named(note)) : null, el('small', { class: 'error' }));
  if (name) r.dataset.field = name;
  return r;
}
function choice(options, now, set) {
  const s = el('select', { onchange: e => set(e.target.value) }, options.map(o => { const [v, t] = Array.isArray(o) ? o : [o, o]; return el('option', { value: v }, t); }));
  if (!options.some(o => (Array.isArray(o) ? o[0] : o) === now)) s.prepend(el('option', { value: now }, now || 'Choose'));
  s.value = now;
  return s;
}
function line(now, set, more) { return el('input', { value: now, autocomplete: 'off', spellcheck: 'false', oninput: e => set(e.target.value), ...more }); }

let looked = '';
function showPanel() {
  const s = S.panel === 'step' ? find(S.picked) : null;
  if (S.panel === 'step' && !s) S.panel = '';
  panel.hidden = !S.panel;
  by('edit').classList.toggle('with', !!S.panel);
  if (!S.panel) { panel.replaceChildren(); looked = ''; return; }
  const key = S.panel + '/' + (s ? s.kind + waitsFor(s).join() + '/' + s.each + '/' + steps().length : '');
  if (key === looked && s && panel.dataset.step === s.name) { showWrongs(); return; }
  looked = key;
  panel.dataset.step = s ? s.name : '';
  panel.replaceChildren(...(s ? stepPanel(s) : S.panel === 'flow' ? flowPanel() : versionsPanel()));
  showWrongs();
}
function again() { looked = ''; showPanel(); }

function stepPanel(s) {
  const kind = kindOf(s.kind), f = s.fields;
  const set = name => v => { f[name] = v; changed(true); };
  const text = (name, more) => line(f[name] || '', set(name), more);
  const main = [];
  const code = (name, lang) => { const c = coder(f[name] || '', lang, set(name)); return c.root; };
  const names = () => el('div', { class: 'names' }, ['input'].concat(steps().filter(o => o !== s && follows(s.name, o.name)).map(o => o.name), s.each ? ['item'] : []).map(n => {
    const was = S.trial && S.trial.steps[n] && S.trial.steps[n].result;
    return el('button', { type: 'button', title: was ? 'In the last trial: ' + was.slice(0, 300) : 'Put it where you type', onpointerdown: e => e.preventDefault(), onclick: () => put(kind === 'script' ? n : '{{ ' + n + ' }}') }, n);
  }));
  if (kind === 'service') {
    const of = at.services.find(x => x.name === f.service);
    main.push(row('Service', choice(at.services.map(x => x.name), f.service || '', v => { set('service')(v); again(); }), of && of.about, 'service'),
      el('div', { class: 'pair' }, row('Method', choice(of ? of.methods : ['GET', 'POST'], f.method || '', v => { set('method')(v); again(); }), '', 'method'), row('Path', text('path', { placeholder: '/orders?day={{ at }}' }), '', 'path')));
    if (f.method !== 'GET' || f.body) main.push(row('Body', code('body', 'json'), '', 'body'));
    main.push(names());
  } else if (kind === 'query') {
    main.push(row('Database', choice(at.databases.map(x => x.name), f.database || '', set('database')), '', 'database'), row('Statement', code('statement', 'sql'), 'A value in {{ }} is given beside the statement, never written in it.', 'statement'), names());
  } else if (kind === 'ask') {
    main.push(row('Question', code('question', 'text'), 'The steps after it go on when someone says yes.', 'question'), names(), el('div', { class: 'pair even' }, row('Who may answer', text('role', { placeholder: 'a role, or anyone' }), '', 'role'), row('Hours to answer', text('hours', { inputmode: 'numeric', placeholder: 'no limit' }), '', 'hours')));
  } else if (kind === 'script') {
    main.push(row('Script', code('script', 'dovy'), 'What it returns is the result of the step. What it prints is kept with the run.', 'script'), names());
  } else if (kind === 'run') {
    main.push(row('Program', code('text', 'text'), 'It reads `input` and `results` as JSON from its standard input. The last line it prints is the result.', 'text'));
  } else {
    const t = at.tasks.find(t => 'task:' + t.name === s.kind);
    if (t && t.about) main.push(el('p', { class: 'note' }, t.about));
    for (const x of t ? t.fields : []) main.push(row(x.label || x.name, x.choices.length ? choice(x.choices, f[x.name] || '', set(x.name)) : x.kind === 'long' ? code(x.name, 'text') : text(x.name), '', x.name));
    main.push(names());
  }
  const others = steps().filter(o => o !== s);
  const after = el('div', { class: 'ticks' }, others.map(o => el('label', {}, el('input', { type: 'checkbox', checked: waitsFor(s).includes(o.name), disabled: !waitsFor(s).includes(o.name) && !canJoin(o.name, s.name), onchange: e => e.target.checked ? join(o.name, s.name) : cut(o.name, s.name) }), o.name)));
  const more = el('details', { open: stepPanel.open || !!(s.each || s.onlyIf || s.whenever !== 'Succeeded'), ontoggle: e => { stepPanel.open = e.target.open; } }, el('summary', {}, 'When and how it runs'),
    others.length ? row('After these steps', after, '', 'after') : null,
    waitsFor(s).length ? row('Runs when', choice([['Succeeded', 'they all succeeded'], ['NoneFailed', 'none of them failed'], ['AnySucceeded', 'one of them succeeded'], ['AnyFailed', 'one of them failed'], ['Ended', 'they ended, well or not']], s.whenever, v => { s.whenever = v; changed(); }), '', 'whenever') : null,
    kind !== 'ask' && waitsFor(s).length ? row('Once for each item of', choice([['', 'no list: it runs once']].concat(waitsFor(s).map(a => [a, a])), s.each, v => { if (s.each && !s.after.includes(s.each)) s.after.push(s.each); s.each = v; changed(); again(); }), s.each ? 'The item is `item`.' : '', 'each') : null,
    row('Only if', line(s.onlyIf, v => { s.onlyIf = v; changed(true); }, { placeholder: 'orders.count > 0' }), 'Skipped when it is false.', 'onlyIf'),
    el('div', { class: 'pair even' }, row('Tries', line(String(s.attempts), v => { s.attempts = Number(v) || 0; changed(true); }, { type: 'number', min: '1', max: '100' }), '', 'attempts'), kind === 'ask' ? null : row('Seconds, at most', line(String(s.seconds), v => { s.seconds = Number(v) || 0; changed(true); }, { type: 'number', min: '0' }), '0 for no limit', 'seconds')));
  const out = [el('div', { class: 'head k-' + kind }, el('span', { class: 'mark' }, icon(ICONS[kind])), el('span', { class: 'words' }, el('small', {}, titleOf(s.kind))), close()),
    row('Name', line(s.name, v => { rename(s, v); panel.dataset.step = s.name; }), '', 'name'), ...main, more];
  const t = S.trial && S.trial.steps[s.name];
  if (t && (t.result || t.error)) out.push(el('div', { class: 'last' }, el('span', {}, 'In the last trial'), el('pre', { class: t.error ? 'error' : '' }, pretty(t.error || t.result))));
  out.push(el('button', { type: 'button', class: 'drop', onclick: () => remove(s.name) }, 'Delete this step'));
  return out;
}
function pretty(text) {
  try { return JSON.stringify(JSON.parse(text), null, 2).slice(0, 4000); } catch (e) { return text.slice(0, 4000); }
}
// Put `text` where someone typed last in the panel.
let typed = null;
document.addEventListener('focusin', e => { if (e.target.matches('#panel input, #panel textarea')) typed = e.target; });
function put(text) {
  const t = typed && typed.isConnected && typed.type !== 'number' ? typed : panel.querySelector('textarea') || panel.querySelector('.field input');
  if (!t) return;
  t.focus();
  t.setRangeText(text, t.selectionStart, t.selectionEnd, 'end');
  t.dispatchEvent(new Event('input', { bubbles: true }));
}

const USUAL = [['0 3 * * *', 'each day at 3:00'], ['0 8 * * 1-5', 'each weekday at 8:00'], ['0 8 * * 1', 'each Monday at 8:00'], ['0 * * * *', 'each hour'], ['0 6 1 * *', 'the first of each month at 6:00']];
function flowPanel() {
  const t = S.design.timing, set = (name, redo) => v => { t[name] = v; changed(true); if (redo) again(); };
  const num = name => line(String(t[name]), v => set(name)(Number(v) || 0), { type: 'number', min: '0' });
  const out = [el('div', { class: 'head' }, el('h2', {}, 'When it runs'), close()),
    row('It runs', choice([['asked', 'when someone starts it'], ['cron', 'at set times'], ['every', 'every so often'], ['after', 'after another flow']], t.mode, set('mode', true)), '', 'mode')];
  if (t.mode === 'cron') {
    const usual = USUAL;
    out.push(row('Usual times', choice([['', 'Choose, or write your own below']].concat(usual), usual.some(u => u[0] === t.cron) ? t.cron : '', v => { if (v) set('cron', true)(v); })), el('div', { class: 'pair even' }, row('Cron', line(t.cron, set('cron'), { placeholder: '0 3 * * *' }), 'minute, hour, day, month, weekday', 'cron'), row('Time zone', line(t.zone, set('zone'), { placeholder: 'Europe/Paris' }), '', 'zone')));
  }
  if (t.mode === 'every') out.push(row('Minutes', num('minutes'), '', 'minutes'));
  if (t.mode === 'after') out.push(row('Flow', choice(at.flows.filter(f => f !== S.name), t.follows, set('follows')), 'Each run of it that succeeds starts one; its id is the input.', 'follows'));
  out.push(el('div', { class: 'pair even' }, row('Runs at once', num('atOnce'), '', 'atOnce'), row('Days a run is kept', num('keep'), '0 for good', 'keep')));
  if (t.mode === 'cron' || t.mode === 'every') out.push(row('Times missed while no program ran', choice([['no', 'the last one is run'], ['yes', 'each of them is run']], t.catchUp ? 'yes' : 'no', v => { t.catchUp = v === 'yes'; changed(); })));
  out.push(row('Input of a trial, as JSON', line(S.input, v => { S.input = v; }), 'Steps read it as `input`.'));
  if (S.live && at.may.publish) out.push(el('button', { type: 'button', class: 'drop', onclick: e => { if (e.target.dataset.sure) act('off', { name: S.name }).then(() => { S.live = 0; S.panel = ''; again(); drawAll(); say('It starts no more runs. Publish a version to bring it back.'); }); else { e.target.dataset.sure = '1'; e.target.textContent = 'Press again to take it off'; } } }, 'Take this flow off'));
  return out;
}

function versionsPanel() {
  return [el('div', { class: 'head' }, el('h2', {}, 'Versions'), close()), el('p', { class: 'note' }, 'Each save makes one. A run that has started ends with the version it began with.'),
    ...S.versions.map(v => el('div', { class: 'version' + (v.version === S.version && !S.dirty ? ' here' : '') }, el('span', {}, el('b', {}, 'Version ' + v.version), v.version === S.live ? el('em', {}, 'live') : null, el('small', {}, v.by + ', ' + v.at), v.note ? el('small', {}, v.note) : null), el('span', { class: 'does' }, el('a', { class: 'button', href: at.root + '/make?name=' + encodeURIComponent(S.name) + '&version=' + v.version }, 'Open'), at.may.publish && v.version !== S.live ? el('button', { type: 'button', onclick: () => publish(v.version) }, S.live && v.version < S.live ? 'Go back to it' : 'Publish') : null)))];
}

function showWrongs() {
  if (panel.hidden) return;
  const mine = S.problems.filter(p => S.panel === 'step' ? p.step === S.picked : S.panel === 'flow' ? !p.step : false);
  for (const r of panel.querySelectorAll('[data-field]')) {
    const w = S.checked ? mine.filter(p => p.field === r.dataset.field) : [];
    r.classList.toggle('wrong', w.length > 0);
    r.querySelector('small.error').replaceChildren(...w.flatMap((p, i) => named((i ? NL : '') + (p.line && r.querySelector('.nums') ? 'Line ' + p.line + ': ' : '') + p.message)));
    const c = r.querySelector('.code');
    if (c) c.coder.mark(w.map(p => p.line));
  }
}

// ------------------------------------------------ the script beside it

// The lines of `now` that `was` does not have.
function newLines(was, now) {
  let a = 0, z = 0;
  while (a < was.length && a < now.length && was[a] === now[a]) a++;
  while (z < was.length - a && z < now.length - a && was[was.length - 1 - z] === now[now.length - 1 - z]) z++;
  const p = was.slice(a, was.length - z), q = now.slice(a, now.length - z), out = new Set();
  if (p.length * q.length > 250000) { q.forEach((_, i) => out.add(a + i)); return out; }
  const best = Array.from({ length: p.length + 1 }, () => new Uint16Array(q.length + 1));
  for (let i = p.length - 1; i >= 0; i--) for (let k = q.length - 1; k >= 0; k--) best[i][k] = p[i] === q[k] ? best[i + 1][k + 1] + 1 : Math.max(best[i + 1][k], best[i][k + 1]);
  for (let i = 0, k = 0; k < q.length;) if (i < p.length && p[i] === q[k]) { i++; k++; } else if (i < p.length && best[i + 1][k] >= best[i][k + 1]) i++; else out.add(a + k++);
  return out;
}
// The lines that make the step `name`, and those of its function.
function linesOf(name, all) {
  const out = new Set(), at = all.findIndex(l => new RegExp('^(let \\w+ = )?flow\\.\\w+\\("' + name + '"').test(l));
  if (at < 0) return out;
  const whole = i => { out.add(i); while (i + 1 < all.length && /^[ }]/.test(all[i + 1])) out.add(++i); };
  whole(at);
  const f = all[at].match(/flow\.step\("\w+", "(\w+)"/), from = f ? all.findIndex(l => l.startsWith('fun ' + f[1] + '(')) : -1;
  if (from >= 0) whole(from);
  return out;
}
// The script beside the drawing, open or only its title.
function fold(shut) {
  by('edit').classList.toggle('folded', shut);
  by('fold').setAttribute('aria-expanded', String(!shut));
  try { localStorage.setItem('dovy-flow-script', shut ? 'shut' : 'open'); } catch (e) { }
}
by('fold').addEventListener('click', () => fold(!by('edit').classList.contains('folded')));
try { if (localStorage.getItem('dovy-flow-script') === 'shut') fold(true); } catch (e) { }

let written = null;
function showCode(code) {
  if (code === written && showCode.of === S.picked) return;
  const box = by('code'), all = code.trimEnd().split(NL), was = written === null || !written ? null : written.trimEnd().split(NL);
  const fresh = code === written || !was ? new Set() : newLines(was, all), mine = S.picked ? linesOf(S.picked, all) : new Set();
  const moved = showCode.of !== S.picked;
  showCode.of = S.picked;
  if (!steps().length) { box.replaceChildren(el('p', {}, 'Each step you draw is written here, as a script that does the same.')); written = ''; return; }
  // Painted as a whole, then cut into its lines: a text may hold a sign of the language.
  box.replaceChildren(el('ol', {}, all.map((l, i) => { const p = painted(l, 'dovy'); p.lastChild.textContent = p.lastChild.textContent.replace(/\n$/, ''); return el('li', { 'data-n': i + 1, class: (mine.has(i) ? 'mine' : '') + (fresh.has(i) ? ' new' : '') }, p); })));
  written = code;
  const to = fresh.size ? [...fresh] : moved ? [...mine] : [];
  if (!to.length) return;
  // The last piece of what is new: the function, when it has one.
  // What is new of an older step: the line that makes it.
  if (fresh.size && !to.some(i => all[i].startsWith('fun '))) to.reverse();
  let first = to.length - 1;
  while (first > 0 && Math.abs(to[first - 1] - to[first]) === 1) first--;
  const top = Math.min(to[first], to[to.length - 1]) * 18, low = (Math.max(to[first], to[to.length - 1]) + 1) * 18;
  if (top < box.scrollTop || low > box.scrollTop + box.clientHeight) box.scrollTop = Math.max(0, Math.min(top - 36, low - box.clientHeight + 36 < top - 36 ? top - 36 : low - box.clientHeight + 36));
}
// From the drawing into the script that does the same, to go on there.
async function openCode() {
  if (steps().length) {
    const now = JSON.stringify(steps());
    if (!S.same || S.same.steps !== now) { await check(); S.same = { steps: now, script: S.code }; }
    // Its steps are known before the drawing gives way: nothing moves.
    const r = await act('check', { name: S.name || 'new', design: { ...S.design, mode: 'script', script: S.same.script } });
    S.design.script = S.same.script;
    mode('script');
    S.steps = r.steps;
    drawn = shown().map(s => `${s.x} ${s.y}`).join();
    drawAll();
  }
  mode('script');
  if (steps().length) say('This script does what you drew. The drawing follows it now, and Undo brings yours back.');
}

// From the script back to a drawing. What has no place in one is named
// first, and the script stays in a version when the flow has a name.
async function openDrawing() {
  if (S.same && S.same.script === S.design.script || !S.design.script.trim() || S.design.script === FIRST) { mode('steps'); return; }
  const script = S.design.script, r = await act('draw', { name: S.name || 'new', design: S.design });
  if (r.problems.some(p => p.field === 'script')) { say('Fix the script first: then its steps can be drawn.', true); return; }
  if (script !== S.design.script) return;
  const at = new Map(shown().map(s => [s.name, s]));
  const go = async () => {
    S.ask = [];
    if (r.lost.length && S.dirty && by('name').value.trim()) await save();
    for (const b of r.steps) { const p = at.get(b.name); if (p) { b.x = Math.round(p.x); b.y = Math.round(p.y); } }
    S.design.steps = r.steps;
    S.same = { steps: JSON.stringify(r.steps), script };
    S.design.mode = 'steps';
    S.picked = null; S.panel = '';
    changed();
    mode('steps');
    fit();
    say(!r.lost.length ? 'These are the steps of your script.' : S.dirty && !S.base ? 'Undo brings your script back.' : 'Your script is version ' + S.version + '. Undo brings it back too.');
  };
  if (!r.lost.length) { await go(); return; }
  S.ask = [el('span', { class: 'asks' }, el('b', {}, 'A drawing has no place for:'), el('span', {}, named(r.lost.join(', ') + '.')), el('button', { type: 'button', class: 'main', onclick: () => go().catch(() => { }) }, 'Draw it anyway'), el('button', { type: 'button', onclick: () => { S.ask = []; drawFoot(); } }, 'Stay in the script'))];
  drawFoot();
}

// ------------------------------------------------------ writing a script

const WORDS = { dovy: 'and|as|break|const|continue|else|enum|false|for|fun|if|import|in|is|let|match|not|null|or|return|then|true|value|var|while', sql: 'select|from|where|and|or|not|in|is|null|insert|into|values|update|set|delete|join|left|right|inner|outer|on|group|by|order|having|limit|offset|as|distinct|count|sum|min|max|avg|case|when|then|else|end|with|union|all|asc|desc|between|like|returning|exists', json: 'true|false|null', text: '' };
function painted(text, lang) {
  const out = document.createDocumentFragment();
  const re = new RegExp('(\\{\\{[^}]*(?:\\}\\})?)|(' + (lang === 'dovy' ? '\\/\\/[^\\n]*' : lang === 'sql' ? '--[^\\n]*' : '(?!)') + ')|(' + (lang === 'text' ? '(?!)' : lang === 'sql' ? "'[^'\\n]*'?" : '"(?:\\\\.|[^"\\\\\\n])*"?') + ')|(' + (lang === 'text' ? '(?!)' : '\\b\\d[\\d_.]*') + ')|\\b(' + (WORDS[lang] || '(?!)') + ')\\b|(' + (lang === 'dovy' ? '\\b[a-z]\\w*(?=\\()' : '(?!)') + ')', lang === 'sql' ? 'gi' : 'g');
  let from = 0;
  for (const m of text.matchAll(re)) {
    out.append(text.slice(from, m.index), el('span', { class: ['hole', 'said', 'string', 'number', 'word', 'call'][m.slice(1).findIndex(x => x !== undefined)] }, m[0]));
    from = m.index + m[0].length;
  }
  out.append(text.slice(from) + NL);
  return out;
}
function coder(text, lang, set) {
  const nums = el('div', { class: 'nums', 'aria-hidden': 'true' }), under = el('pre', { 'aria-hidden': 'true' }), area = el('textarea', { spellcheck: 'false', autocapitalize: 'off', autocomplete: 'off', wrap: lang === 'text' ? 'soft' : 'off', 'aria-label': 'Text of ' + lang }), list = el('ul', { class: 'offers', hidden: true });
  const root = el('div', { class: 'code ' + lang }, lang === 'text' ? null : nums, el('div', { class: 'sheet' }, under, area, list));
  let marks = [];
  const show = () => {
    under.replaceChildren(painted(area.value, lang));
    const n = area.value.split(NL).length;
    nums.replaceChildren(...Array.from({ length: n }, (_, i) => el('span', { class: marks.includes(i + 1) ? 'bad' : '' }, String(i + 1))));
  };
  area.value = text;
  show();
  area.addEventListener('input', () => { marks = []; show(); set(area.value); if (lang === 'dovy') offer(); });
  area.addEventListener('blur', () => { list.hidden = true; });
  // What may be written here.
  let turn = 0, offers = [], chosen = 0, start = 0;
  async function offer() {
    const mine = ++turn, end = area.selectionStart, before = area.value.slice(0, end);
    const word = before.match(/[A-Za-z_]\w*$/), dot = /[\w)\]]\.\w*$/.test(before);
    if (!dot && (!word || word[0].length < 2) || /\/\/[^\n]*$/.test(before)) { list.hidden = true; return; }
    await new Promise(r => setTimeout(r, 120));
    if (mine !== turn) return;
    let all = [];
    try { all = await send('complete', { source: area.value, offset: new TextEncoder().encode(before).length }); } catch (e) { }
    if (mine !== turn || document.activeElement !== area) return;
    const typed = word ? word[0].toLowerCase() : '';
    start = end - typed.length;
    offers = all.filter(o => o.label.toLowerCase().startsWith(typed) && o.label.toLowerCase() !== typed).slice(0, 8);
    chosen = 0;
    offered();
    const up = before.split(NL);
    list.style.left = 12 + (up[up.length - 1].length - typed.length) * 7.8 + 'px';
    list.style.top = 10 + up.length * 20 + 'px';
  }
  function offered() {
    list.hidden = !offers.length;
    list.replaceChildren(...offers.map((o, i) => el('li', { class: i === chosen ? 'on' : '', onpointerdown: e => { e.preventDefault(); take(i); } }, el('b', {}, o.label), el('small', {}, o.detail || o.kind))));
  }
  function take(i) {
    area.setRangeText(offers[i].label, start, area.selectionStart, 'end');
    list.hidden = true; offers = [];
    show(); set(area.value);
  }
  area.addEventListener('keydown', e => {
    if (!list.hidden) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); chosen = (chosen + (e.key === 'ArrowDown' ? 1 : offers.length - 1)) % offers.length; offered(); return; }
      if (e.key === 'Enter' || e.key === 'Tab') { e.preventDefault(); take(chosen); return; }
      if (e.key === 'Escape') { e.stopPropagation(); list.hidden = true; return; }
    }
    if (e.key === ' ' && e.ctrlKey) { e.preventDefault(); offer(); return; }
    if (lang === 'text') return;
    if (e.key === 'Tab' && !e.shiftKey && !e.ctrlKey) { e.preventDefault(); area.setRangeText('    ', area.selectionStart, area.selectionEnd, 'end'); area.dispatchEvent(new Event('input')); }
    if (e.key === 'Enter') {
      const l = area.value.slice(0, area.selectionStart).split(NL).pop(), pad = l.match(/^ */)[0] + (/[{\[(]\s*$/.test(l) ? '    ' : '');
      e.preventDefault(); area.setRangeText(NL + pad, area.selectionStart, area.selectionEnd, 'end'); area.dispatchEvent(new Event('input'));
    }
  });
  const me = { root, area, set: v => { area.value = v; marks = []; show(); }, mark: l => { marks = l; show(); }, go: l => { const all = area.value.split(NL), a = all.slice(0, l - 1).join(NL).length + (l > 1 ? 1 : 0); area.focus(); area.setSelectionRange(a, a + (all[l - 1] || '').length); root.scrollTop = (l - 4) * 20; } };
  root.coder = me;
  return me;
}

const FIRST = `import flow

// A step for each shop, then one that adds them up.
const SHOPS: List<String> = ["paris", "lyon", "nice"]

fun read(shop: String): Any {
    print("reading $shop")
    return shop.byteCount
}

for shop in SHOPS {
    flow.step(shop, "read").with(shop)
}

fun add(): Any {
    var sum = 0
    for shop in SHOPS {
        sum += flow.result(shop)
    }
    return sum
}

flow.step("total", "add").after(SHOPS)
`;
let writer = null;
function mode(to) {
  if (to === 'script' && !S.design.script) S.design.script = FIRST;
  if (S.design.mode !== to) {
    S.design.mode = to;
    S.picked = null; S.panel = ''; S.steps = [];
    changed();
  }
  const script = to === 'script';
  by('edit').classList.toggle('script', script);
  by('writer').hidden = !script;
  by('same').hidden = script;
  if (script && writer) writer.set(S.design.script);
  if (script && !writer) { writer = coder(S.design.script, 'dovy', v => { S.design.script = v; changed(true); }); by('writer').append(writer.root); }
  for (const b of document.querySelectorAll('.modes button')) b.setAttribute('aria-pressed', String(b.dataset.mode === to));
  drawAll();
  showPanel();
}

// ------------------------------------------------------ with the server

async function send(what, body) {
  const r = await fetch(at.root + '/make/' + what, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  const said = await r.json().catch(() => ({ error: 'the server answered ' + r.status }));
  if (!r.ok) throw new Error(said.error || 'the server answered ' + r.status);
  return said;
}
async function act(what, body) {
  try { return await send(what, body); } catch (e) { say(e.message, true); throw e; }
}
let later = 0, asked = 0;
function soon() { clearTimeout(later); later = setTimeout(check, 160); }
async function check() {
  clearTimeout(later);
  const mine = ++asked;
  let r;
  try { r = await send('check', { name: S.name || 'new', design: S.design }); } catch (e) { say(e.message, true); return; }
  if (mine === asked) checked(r);
}
let drawn = '';
function checked(r) {
  if (S.design.mode !== 'script' && r.code !== undefined) S.code = r.code;
  S.problems = r.problems; S.missing = r.missing; S.checked = true;
  // What was drawn stays while a script has a mistake.
  if (S.design.mode === 'script' && (r.steps.length || !S.problems.length || !S.design.script.trim())) S.steps = r.steps;
  if (writer && S.design.mode === 'script') writer.mark(S.problems.filter(p => p.field === 'script' && p.line).map(p => p.line));
  drawAll();
  showPanel();
  // The drawing of a script is made for whoever writes it, so it is kept in view.
  const now = S.design.mode === 'script' ? shown().map(s => `${s.x} ${s.y}`).join() : '';
  if (now && now !== drawn) fit();
  drawn = now;
}

// Text with the names between `` as code.
const named = text => text.split('`').map((t, i) => i % 2 ? el('code', {}, t) : t);

let words = null;
function say(text, bad) {
  words = text ? { text, bad } : null;
  drawFoot();
  clearTimeout(say.later);
  if (text && !bad) say.later = setTimeout(() => { words = null; drawFoot(); }, 6000);
}
function drawBar() {
  by('state').className = 'badge s-' + (S.live ? 'succeeded' : 'waiting');
  by('state').textContent = S.live ? 'version ' + S.live + ' is live' : 'not published';
  by('versions').hidden = by('export').hidden = !S.base;
  by('import').hidden = S.base > 0;
  const same = S.live && S.version === S.live && !S.dirty;
  by('publish').hidden = !at.may.publish;
  by('publish').disabled = !!same;
  by('publish').textContent = same ? 'Live' : 'Publish';
  by('save').disabled = !S.dirty && S.base > 0;
  by('undo').disabled = !past.length;
  by('redo').disabled = !ahead.length;
  const t = S.design.timing;
  by('when').textContent = { asked: 'Runs when asked', every: 'Every ' + t.minutes + ' min', cron: (USUAL.find(u => u[0] === t.cron) || ['', t.cron ? 'cron ' + t.cron : 'at set times'])[1].replace(/^./, c => c.toUpperCase()), after: 'After ' + (t.follows || 'a flow') }[t.mode];
  by('when').classList.toggle('wrong', S.checked && S.problems.some(p => !p.step && ['mode', 'cron', 'zone', 'minutes', 'follows', 'atOnce', 'keep'].includes(p.field)));
  if (S.design.mode !== 'script') showCode(S.code);
  drawFoot();
}
// What a trial asks, answered beside the drawing by those who may.
function question(step, s) {
  let text = s.result;
  try { text = JSON.parse(s.result); } catch (e) { }
  const answer = yes => async () => {
    const r = await fetch(at.root + '/answer', { method: 'POST', body: new URLSearchParams({ id: S.trial.id, step, answer: yes, note: '' }) });
    if (!r.ok) say(r.status === 403 ? 'You may not answer it.' : 'It was not answered: open the run to see why.', true);
    else { s.state = 'running'; drawAll(); }
  };
  return el('span', { class: 'asks' }, el('b', {}, text), el('button', { type: 'button', class: 'main', onclick: answer('yes') }, 'Approve'), el('button', { type: 'button', onclick: answer('no') }, 'Refuse'));
}
function drawFoot() {
  const foot = by('foot'), out = [...S.ask];
  if (words) out.push(el('p', { class: words.bad ? 'error' : 'well', role: 'status' }, named(words.text)));
  if (S.trial && S.painted) out.push(el('p', {}, el('span', { class: 'badge s-' + S.trial.state }, S.trial.state), ' Trial of version ' + S.trial.version + '. ' + '', el('a', { href: S.trial.link }, 'Open the run')));
  if (S.trial && S.painted) for (const [name, s] of Object.entries(S.trial.steps)) if (s.state === 'asking') out.push(question(name, s));
  if (S.checked && S.missing.length) out.push(el('p', { class: 'lacks' }, 'This program does not have ', named(S.missing.slice(0, 8).join(', ') + (S.missing.length > 8 ? ' and ' + (S.missing.length - 8) + ' more' : '') + '.')));
  if (S.checked && S.problems.length) {
    out.push(el('b', {}, S.problems.length === 1 ? '1 thing to fix' : S.problems.length + ' things to fix'));
    for (const p of S.problems.slice(0, 6)) out.push(el('button', { type: 'button', class: 'fix', onclick: () => go(p) }, el('b', {}, p.step && S.design.mode !== 'script' ? p.step : p.line ? 'Line ' + p.line : { flow: 'Name', steps: 'Drawing' }[p.field] || 'Flow'), ' ', named(p.message)));
  } else if (S.checked && !words && !(S.trial && S.painted)) out.push(el('p', { class: 'well' }, S.dirty || !S.base ? 'Nothing to fix. Not saved yet.' : 'Saved as version ' + S.version + '.'));
  foot.replaceChildren(...out);
}
function go(p) {
  if (S.design.mode === 'script' && p.field === 'script') { writer.go(p.line || 1); return; }
  if (p.field === 'flow') { by('name').focus(); return; }
  if (p.step) pick(p.step); else if (p.field !== 'steps') { S.panel = 'flow'; again(); }
  const r = panel.querySelector('[data-field="' + p.field + '"]');
  if (!r) return;
  const d = r.closest('details');
  if (d) d.open = true;
  const c = r.querySelector('.code');
  if (c && p.line) c.coder.go(p.line); else (r.querySelector('input, select, textarea') || r).focus();
}

async function save() {
  S.name = by('name').value.trim();
  if (!S.name) { by('name').focus(); say('Name the flow first.', true); throw new Error('no name'); }
  const text = JSON.stringify(S.design);
  const r = await act('save', { name: S.name, design: S.design, base: S.base });
  S.base = S.version = r.version;
  S.versions = r.versions;
  if (JSON.stringify(S.design) === text) S.dirty = false;
  by('name').readOnly = true;
  history.replaceState(null, '', at.root + '/make?name=' + encodeURIComponent(S.name));
  checked(r);
  if (S.panel === 'versions') again();
  return r;
}
async function saved() { return S.dirty || !S.base ? save() : { problems: S.problems }; }
// The file is made of what was saved: a draft on the screen is not in it.
async function carryOut() {
  const r = await fetch(at.root + '/make/export?' + new URLSearchParams({ name: S.name, version: S.version }));
  const text = await r.text();
  if (!r.ok) { say(JSON.parse(text).error, true); return; }
  const a = el('a', { href: URL.createObjectURL(new Blob([text], { type: 'application/json' })), download: S.name + '.flow.json' });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  say('Version ' + S.version + ' is in ' + S.name + '.flow.json.' + (S.dirty ? ' What you changed since is not.' : ''));
}
async function publish(version) {
  if (!version) {
    if ((await saved()).problems.length) { say('Fix what is below, then publish it.', true); return; }
    version = S.version;
  }
  await act('publish', { name: S.name, version });
  S.live = version;
  S.trial = null;
  if (S.panel === 'versions') again();
  drawAll();
  say('Version ' + version + ' is live: new runs start with it.');
}
async function tryIt() {
  if ((await saved()).problems.length) { say('Fix what is below, then try it.', true); return; }
  const r = await act('try', { name: S.name, version: S.version, input: S.input.trim() || 'null' });
  S.trial = { id: r.id, link: r.link, version: S.version, state: 'running', steps: {} };
  S.painted = true;
  say('');
  watch(S.trial);
}
async function watch(t) {
  while (S.trial === t) {
    let r;
    try { r = await send('state', { id: t.id }); } catch (e) { say(e.message, true); return; }
    t.state = r.state;
    t.asking = r.asking;
    t.steps = Object.fromEntries(r.steps.map(s => [s.step, s]));
    if (S.painted) drawAll();
    if (S.panel === 'step' && !panel.contains(document.activeElement)) again();
    if (r.over) return;
    await new Promise(x => setTimeout(x, r.asking ? 1200 : 400));
  }
}

const quiet = f => () => { f().catch(() => { }); };
by('save').addEventListener('click', quiet(async () => { await save(); say('Saved as version ' + S.version + '. What runs has not changed.'); }));
by('try').addEventListener('click', quiet(tryIt));
by('publish').addEventListener('click', quiet(() => publish(0)));
by('export').addEventListener('click', quiet(carryOut));
importer(at.root, out => { S.ask = out; drawFoot(); });
by('less').addEventListener('click', () => resize(size / 1.2));
by('more').addEventListener('click', () => resize(size * 1.2));
by('fit').addEventListener('click', fit);
by('undo').addEventListener('click', () => undo(past, ahead));
by('redo').addEventListener('click', () => undo(ahead, past));
const toggle = what => () => { S.picked = null; S.line = null; S.panel = S.panel === what ? '' : what; drawAll(); again(); };
by('when').addEventListener('click', toggle('flow'));
by('versions').addEventListener('click', toggle('versions'));
by('name').addEventListener('input', e => { S.name = e.target.value.trim(); S.dirty = true; soon(); });
for (const b of document.querySelectorAll('.modes button')) b.addEventListener('click', () => { if (b.dataset.mode === S.design.mode) return; (b.dataset.mode === 'script' ? openCode() : openDrawing()).catch(() => { }); });
if (by('open')) by('open').addEventListener('click', () => { openCode().catch(() => { }); });
document.addEventListener('keydown', e => {
  const typing = e.target.matches('input, textarea, select');
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') { e.preventDefault(); by('save').click(); return; }
  if (typing) { if (e.key === 'Escape') e.target.blur(); return; }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z') { e.preventDefault(); if (e.shiftKey) undo(ahead, past); else undo(past, ahead); return; }
  if (e.key === 'Escape') { pick(null); return; }
  if ((e.key === 'Delete' || e.key === 'Backspace') && S.design.mode !== 'script') {
    if (S.line) { e.preventDefault(); cut(...S.line); } else if (S.picked && !e.target.closest('#panel')) { e.preventDefault(); remove(S.picked); }
    return;
  }
  const box = e.target.closest && e.target.closest('.box') || paper.querySelector('.box.picked');
  if (!box || e.target.closest && e.target.closest('button, a')) return;
  if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick(box.dataset.name); }
  const way = { ArrowLeft: [-10, 0], ArrowRight: [10, 0], ArrowUp: [0, -10], ArrowDown: [0, 10] }[e.key], s = find(box.dataset.name);
  if (way && s && S.design.mode !== 'script') { e.preventDefault(); s.x = Math.max(0, s.x + way[0]); s.y = Math.max(0, s.y + way[1]); changed(true); }
});
addEventListener('beforeunload', e => { if (S.dirty) e.preventDefault(); });
addEventListener('resize', drawAll);
const root = document.documentElement;
by('look').addEventListener('click', () => {
  root.dataset.look = root.dataset.look === 'light' ? 'dark' : 'light';
  try { localStorage.setItem('dovy-flow-look', root.dataset.look); } catch (e) { }
});
palette();
mode(S.design.mode);
S.dirty = false;
kept = JSON.stringify(S.design);
if (S.base || steps().length || S.design.mode === 'script') check(); else drawAll();
if (steps().length && S.design.mode !== 'script') fit();
if (new URLSearchParams(location.search).has('imported')) {
  history.replaceState(null, '', at.root + '/make?name=' + encodeURIComponent(S.name));
  say('Imported as version ' + S.version + '. Nothing runs it until it is published.');
}

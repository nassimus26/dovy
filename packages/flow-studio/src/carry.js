
// Choosing the file of a flow, or dropping it on the page, and what is asked
// when there is one of its name. `show` puts elements where they are read.
function importer(root, show) {
  const make = (tag, text, props) => Object.assign(document.createElement(tag), { textContent: text }, props);
  const button = (text, onclick, main) => make('button', text, { type: 'button', className: main ? 'main' : '', onclick });
  const pick = make('input', '', { type: 'file', accept: '.json,application/json', hidden: true });
  document.body.append(pick);
  const wrong = text => show([make('p', text, { className: 'error' })]);
  async function bring(text, query) {
    let r, said;
    try {
      r = await fetch(root + '/make/import?' + new URLSearchParams(query), { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: text });
      said = await r.json();
    } catch (e) { return wrong('The file did not reach the server. Try again.'); }
    if (!r.ok) return wrong(said.error);
    if (said.version) { location.href = root + '/make?name=' + encodeURIComponent(said.flow) + '&imported=1'; return; }
    const name = make('input', '', { value: said.flow + '_2', maxLength: 100, spellcheck: false });
    name.setAttribute('aria-label', 'Another name');
    show([
      make('p', 'There is a flow ' + said.flow + ' here, at version ' + said.newest + '.'),
      button('Add it as version ' + (said.newest + 1), () => bring(text, { ...query, onto: said.newest }), true),
      make('span', 'or import it as'), name, button('Import', () => bring(text, { name: name.value.trim() })), button('Cancel', () => show([])),
    ]);
  }
  async function take(file) {
    if (!file) return;
    if (file.size > 4194304) return wrong('This file is too long for a flow.');
    bring(await file.text(), {});
  }
  pick.addEventListener('change', () => { take(pick.files[0]); pick.value = ''; });
  document.getElementById('import').addEventListener('click', () => pick.click());
  const files = e => e.dataTransfer && [...e.dataTransfer.types].includes('Files');
  document.addEventListener('dragover', e => { if (files(e)) e.preventDefault(); });
  document.addEventListener('drop', e => { if (files(e)) { e.preventDefault(); take(e.dataTransfer.files[0]); } });
}

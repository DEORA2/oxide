import { $, call, count, inert, downloadRow, downloadSign, extIcon, favicon, h, icon, listen, pretty, tell, updateDownload } from '/common.js';
import { FADE, flow, keyed, leave, play, RISE } from '/motion.js';

const app = $('#app');
const page = location.hostname;
const NAV = [['settings', 'gear', 'Settings'], ['history', 'history', 'History'], ['bookmarks', 'star', 'Bookmarks'], ['downloads', 'download', 'Downloads'], ['extensions', 'puzzle', 'Extensions']];
const refresh = {}; // what to redraw when Rust reports a change

function shell(title, tools, ...body) {
  document.title = title;
  const main = h('main', h('div.top', h('h1', title), tools), body);
  app.replaceChildren(h('div.shell',
    h('nav.side', { 'aria-label': 'Oxide pages' }, NAV.map(([id, ic, name]) => h('a', { href: `oxide://${id}/`, 'aria-current': id === page && 'page' }, icon(ic), name))),
    main));
  play(main, RISE, 180);
}

let toastTimer;
function toast(text, label, act) {
  const t = $('#toast');
  t.replaceChildren(text, ...(label ? [h('button', { onclick: () => { t.hidden = true; act(); } }, label)] : []));
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { t.hidden = true; }, Math.max(6000, text.length * 80));
}

const debounce = (f, ms) => { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => f(...a), ms); }; };

/** A link that always opens through the browser, which checks the address first. */
const link = (url, ...kids) => h('a', {
  href: url,
  onclick: (e) => { e.preventDefault(); tell('open', { url, where: e.ctrlKey ? 'back' : 'here' }); },
  onauxclick: (e) => { if (e.button === 1) { e.preventDefault(); tell('open', { url, where: 'back' }); } },
}, ...kids);

// ---- new tab

let clockTimer;
async function newtab() {
  document.title = 'New tab';
  const q = h('input.input', { type: 'text', 'aria-label': 'Search', autocomplete: 'off', spellcheck: false });
  const head = h('div.head');
  const box = h('div.sites');
  const note = h('p.note');
  let d;

  const drawHead = () => {
    const now = new Date();
    const hour = now.getHours();
    const hello = `Good ${hour >= 5 && hour < 12 ? 'morning' : hour >= 12 && hour < 18 ? 'afternoon' : 'evening'}${d.name ? `, ${d.name}` : ''}`;
    const kind = d.private ? 'private' : d.head;
    head.replaceChildren(...[
      kind === 'private' && h('div.brand', h('img', { src: '/logo.svg', alt: '' }), h('div.word', 'Private')),
      kind === 'name' && h('div.brand', h('img', { src: '/logo.svg', alt: '' }), h('div.word', 'Oxide')),
      (kind === 'clock' || kind === 'both') && h('time.clock', now.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })),
      kind === 'greeting' && h('div.word', hello),
      kind === 'both' && h('div.hello', hello)].filter(Boolean));
    clearTimeout(clockTimer);
    // Wakes up when the minute changes, not every second.
    if (kind !== 'name' && kind !== 'private' && kind !== 'none') clockTimer = setTimeout(drawHead, 60050 - now.getTime() % 60000);
  };

  const save = (change) => call('settings.set', change);
  const edit = (s) => {
    const title = h('input.input', { value: s?.title || '', placeholder: 'Name' });
    const address = h('input.input', { value: s?.url || '', placeholder: 'example.com', spellcheck: false });
    const dlg = h('dialog', h('form', { onsubmit: (e) => {
      e.preventDefault();
      const t = address.value.trim();
      const to = /^https?:\/\//i.test(t) ? t : `https://${t}`;
      if (!URL.canParse(to) || !t) { address.focus(); return; }
      const pins = d.pins.slice();
      const at = pins.findIndex((p) => p.url === s?.url);
      const pin = { title: title.value.trim() || new URL(to).host.replace(/^www\./, ''), url: new URL(to).href };
      if (at >= 0) pins[at] = pin; else pins.push(pin);
      save({ pins: pins.filter((p) => p === pin || p.url !== pin.url) }); // one tile per address
      dlg.close();
    } }, h('h2', s ? 'Edit shortcut' : 'Add shortcut'), h('label.f', 'Name', title), h('label.f', 'Address', address),
      h('div.line.end', h('button.btn', { type: 'button', onclick: () => dlg.close() }, 'Cancel'), h('button.btn.main', 'Save'))));
    dlg.onclose = () => dlg.remove();
    document.body.append(dlg);
    dlg.showModal();
    (s ? title : address).focus();
  };
  const hide = (s) => {
    const was = { pins: d.pins, ntp_hidden: d.hidden };
    save(s.pin ? { pins: d.pins.filter((p) => p.url !== s.url) } : { ntp_hidden: [...d.hidden, s.host] });
    toast('Shortcut removed', 'Undo', () => save(was));
  };
  const tile = (s) => {
    if (s.add) return h('button.site.add', { onclick: () => edit() }, h('span.fav', icon('plus')), h('span.cut', 'Add shortcut'));
    const a = link(s.url, favicon(s.host, s.url), h('span.cut', s.title));
    a.title = `${s.title}\n${pretty(s.url)}`;
    const b = (name, label, act) => h('button.tool', { title: label, 'aria-label': `${label}: ${s.title}`, onclick: act }, icon(name));
    const el = h('div.site', { draggable: s.pin }, a, h('div.site-tools',
      s.pin ? b('edit', 'Edit', () => edit(s)) : b('pin', 'Keep here', () => save({ pins: [...d.pins, { title: s.title, url: s.url }] })),
      b('close', 'Remove', () => hide(s))));
    if (s.pin) {
      a.draggable = false;
      el.ondragstart = (e) => { box.held = s.url; e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/plain', s.url); el.classList.add('drag'); };
      el.ondragend = () => { box.held = undefined; el.classList.remove('drag'); };
      el.ondragover = (e) => { if (box.held) e.preventDefault(); };
      el.ondrop = (e) => {
        e.preventDefault();
        const pins = d.pins.slice();
        const [from, to] = [pins.findIndex((p) => p.url === box.held), pins.findIndex((p) => p.url === s.url)];
        if (from < 0 || to < 0 || from === to) return;
        pins.splice(to, 0, ...pins.splice(from, 1));
        save({ pins });
      };
    }
    return el;
  };

  const draw = async () => {
    d = await call('newtab');
    document.documentElement.classList.toggle('private', d.private);
    q.placeholder = `Search ${d.search} or enter an address`;
    drawHead();
    note.textContent = d.private
      ? 'Oxide does not save history, cookies or form data from this window. Files you download and bookmarks you add are kept. Your network and the sites you visit can still see you.'
      : d.blocked ? `${count(d.blocked, 'ad and tracker request')} blocked so far` : '';
    note.hidden = !note.textContent;
    box.hidden = d.private || d.show === 'none';
    keyed(box, box.hidden ? [] : [...d.sites, { url: '+', add: true }], { id: (s) => s.url, sign: (s) => `${s.title}${s.pin}`, make: tile, gone: 'gone site' });
  };
  await draw();
  const fit = h('a.fit', { href: 'oxide://settings/#newtab', title: 'Change this page', 'aria-label': 'Change this page' }, icon('brush'));
  app.replaceChildren(h('div.new', head,
    h('form', { onsubmit: (e) => { e.preventDefault(); if (q.value.trim()) tell('go', { text: q.value }); } }, icon('search'), q),
    box, note, !d.private && fit));
  play($('.new > .head'), RISE, 200);
  play(q.form, RISE, 200);
  play(box, RISE, 260);
  refresh.settings = draw;
}

// ---- history

async function history() {
  const list = h('div.items');
  const more = h('button.btn', { hidden: true, onclick: () => load(true) }, 'Show older');
  const q = h('input.input', { type: 'search', placeholder: 'Search history', 'aria-label': 'Search history', oninput: debounce(() => load(false), 150) });
  shell('History', [q, h('button.btn', { onclick: () => { location.href = 'oxide://settings/#clear'; } }, 'Clear…')], list, more);
  let last;
  let day;
  let own = 0; // removals made here, which this page already shows
  let paged = false;
  const drop = (el) => flow(() => [...list.children].filter((e) => !e.inert), () => {
    // A day with nothing left loses its heading too.
    const [head, next] = [el.previousElementSibling, el.nextElementSibling];
    leave(el, list, 'gone item-gone');
    if (head?.matches('h2') && (!next || next.inert || next.matches('h2'))) leave(head, list, 'gone');
    if (!list.querySelector('.item')) list.prepend(h('p.empty', 'Pages you visit appear here.'));
  });
  async function load(older) {
    const text = q.value;
    const rows = await call('history.list', { query: text, before: older ? last : undefined });
    if (q.value !== text) return;
    paged = !!older;
    if (!older) { list.replaceChildren(); day = undefined; }
    for (const r of rows) {
      const d = new Date(r.last);
      const name = d.toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });
      if (name !== day) { day = name; list.append(h('h2.day', name === new Date().toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' }) ? 'Today' : name)); }
      const el = h('div.item', h('time', d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })), favicon(r.host, r.url),
        link(r.url, h('span.t.cut', r.title || pretty(r.url)), h('span.u.cut', pretty(r.url))),
        h('button.tool', { title: 'Remove from history', 'aria-label': `Remove ${r.title || r.url} from history`, onclick: () => { own++; call('history.forget', { url: r.url }); drop(el); } }, icon('close')));
      list.append(el);
      last = r.last;
    }
    if (!list.children.length) list.append(h('p.empty', text ? 'Nothing in your history matches.' : 'Pages you visit appear here.'));
    more.hidden = rows.length < 150;
  }
  await load(false);
  refresh.history = () => { if (own) own--; else load(false); };
  // Pages visited while this one was in the background. Someone who went far back keeps their place.
  document.addEventListener('visibilitychange', () => { if (!document.hidden && !paged && scrollY < 200) load(false); });
}

// ---- bookmarks

async function bookmarks() {
  const list = h('div.items');
  const q = h('input.input', { type: 'search', placeholder: 'Search bookmarks', 'aria-label': 'Search bookmarks', oninput: () => { list.kept = list.order = undefined; list.replaceChildren(); draw(); } });
  const file = h('input', { type: 'file', accept: '.html,.htm', hidden: true, onchange: async () => { if (file.files[0]) await importFile(await file.files[0].text()); file.value = ''; } });
  shell('Bookmarks', [q, h('button.btn', { onclick: () => file.click() }, 'Import file'), h('button.btn', { onclick: () => exportFile(all) }, 'Export'), file], fromBrowsers(), list);
  let all = [];
  let editing;
  const row = (b) => {
    if (editing === b.id) {
      const title = h('input.input', { value: b.title, 'aria-label': 'Name' });
      const address = h('input.input', { value: b.url, 'aria-label': 'Address', spellcheck: false });
      const folder = h('input.input', { value: b.folder, placeholder: 'Bookmarks bar', 'aria-label': 'Folder' });
      folder.setAttribute('list', 'folders');
      const end = () => { editing = undefined; draw(); };
      return h('form.item.edit', { onsubmit: (e) => { e.preventDefault(); tell('bookmark.edit', { id: b.id, title: title.value.trim() || b.title, url: address.value.trim(), folder: folder.value }); end(); } },
        title, address, folder, h('button.btn.main', 'Save'), h('button.btn', { type: 'button', onclick: end }, 'Cancel'));
    }
    return h('div.item', favicon(b.host, b.url), link(b.url, h('span.t.cut', b.title || pretty(b.url)), h('span.u.cut', pretty(b.url))),
      h('button.tool', { title: 'Edit', 'aria-label': `Edit ${b.title}`, onclick: () => { editing = b.id; draw(); list.querySelector('.edit .input')?.focus(); } }, icon('edit')),
      h('button.tool', { title: 'Remove', 'aria-label': `Remove ${b.title}`, onclick: () => { tell('bookmark.remove', { id: b.id }); toast('Bookmark removed', 'Undo', () => tell('bookmark.save', b)); } }, icon('trash')));
  };
  function draw() {
    const t = q.value.toLowerCase();
    const show = all.filter((b) => !t || b.title.toLowerCase().includes(t) || b.url.toLowerCase().includes(t));
    const folders = [...new Set(show.map((b) => b.folder))].sort();
    const lines = folders.flatMap((f) => [{ head: f || 'Bookmarks bar' }, ...show.filter((b) => b.folder === f)]);
    if (!lines.length) lines.push({ none: t ? 'No bookmark matches.' : 'Press the star in the address bar to bookmark a page, or bring your bookmarks over from another browser.' });
    keyed(list, lines, {
      id: (x) => (x.head ? `h${x.head}` : x.none || x.id),
      sign: (x) => (x.id ? `${x.title}\n${x.url}\n${editing === x.id}` : ''),
      make: (x) => (x.head ? h('h2.day', x.head) : x.none ? h('p.empty', x.none) : row(x)),
      gone: 'gone item-gone',
    });
  }
  document.body.append(h('datalist', { id: 'folders' }));
  refresh.bookmarks = async () => {
    all = await call('bookmarks.list');
    $('#folders').replaceChildren(...[...new Set(all.map((b) => b.folder))].filter(Boolean).map((f) => h('option', { value: f })));
    draw();
  };
  await refresh.bookmarks();
}

/** Offers to copy bookmarks and history from the other browsers on this computer. */
function fromBrowsers() {
  const box = h('div.import');
  call('import.sources').then((all) => {
    if (!all?.length) return;
    const from = h('select', { 'aria-label': 'Browser' }, all.map((b, i) => h('option', { value: i }, b.name)));
    const past = h('input', { type: 'checkbox', checked: true });
    const go = h('button.btn', { onclick: () => { go.disabled = true; go.textContent = 'Copying…'; tell('import.run', { index: +from.value, history: past.checked }); } }, 'Copy to Oxide');
    box.append(h('span', 'Bring your bookmarks over from'), from, h('label', past, 'History too'), go,
      h('button.btn', { onclick: () => tell('open', { url: 'oxide://settings/#import', where: 'here' }) }, 'Sign-ins too…'));
    play(box, FADE, 160);
    listen((m) => {
      if (m.type !== 'imported') return;
      go.disabled = false;
      go.textContent = 'Copy to Oxide';
      toast(m.error || `${count(m.bookmarks, 'bookmark')}${m.history ? ` and ${count(m.history, 'page')} of history` : ''} copied`);
    });
  });
  return box;
}

/** Reads the bookmarks file format every major browser exports. */
async function importFile(text) {
  const doc = new DOMParser().parseFromString(inert(text), 'text/html');
  const items = [...doc.querySelectorAll('a[href]')].map((a) => {
    const dl = a.closest('dl');
    const head = dl?.previousElementSibling?.matches('h3') ? dl.previousElementSibling : dl?.parentElement?.querySelector(':scope > h3');
    const bar = head?.hasAttribute('personal_toolbar_folder');
    return { url: a.getAttribute('href'), title: a.textContent.trim(), folder: bar || !head ? '' : head.textContent.trim() };
  });
  const n = await call('bookmarks.import', { items });
  toast(n ? `${count(n, 'bookmark')} imported` : 'That file has no bookmarks in it');
}
function exportFile(all) {
  const esc = (s) => s.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
  const line = (b) => `<DT><A HREF="${esc(b.url)}">${esc(b.title)}</A>\n`;
  let out = '<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META CHARSET="UTF-8">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n';
  for (const f of new Set(all.map((b) => b.folder))) {
    const rows = all.filter((b) => b.folder === f).map(line).join('');
    out += f ? `<DT><H3>${esc(f)}</H3>\n<DL><p>\n${rows}</DL><p>\n` : rows;
  }
  const a = h('a', { href: URL.createObjectURL(new Blob([`${out}</DL><p>\n`], { type: 'text/html' })), download: 'oxide-bookmarks.html' });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
}

// ---- downloads

async function downloads() {
  const list = h('div.items');
  shell('Downloads', h('button.btn', { onclick: () => tell('downloads.act', { id: 0, what: 'folder' }) }, 'Open folder'), list);
  refresh.downloads = async () => {
    const all = await call('downloads.list');
    keyed(list, all.length ? all : [{ none: true }], {
      id: (d) => d.id ?? 'none',
      sign: (d) => (d.none ? '' : downloadSign(d)),
      make: (d) => (d.none ? h('p.empty', 'Files you download appear here.') : downloadRow(d)),
      update: (el, d) => { if (!d.none) updateDownload(el, d); },
      gone: 'gone item-gone',
    });
  };
  await refresh.downloads();
}

// ---- extensions

async function extensions() {
  const list = h('div.items');
  const check = h('button.btn', { onclick: () => { check.busy = true; paint(); tell('ext.updateAll'); } }, 'Check for updates');
  const paint = () => { check.disabled = !!check.busy; check.textContent = check.busy ? 'Checking…' : 'Check for updates'; };
  shell('Extensions', [
    check,
    h('button.btn', { onclick: () => tell('ext.folder') }, 'Load from folder'),
    h('button.btn.main', { onclick: () => tell('open', { url: 'https://chromewebstore.google.com/category/extensions' }) }, 'Chrome Web Store'),
  ], h('p.muted', 'Find an extension or theme in the Chrome Web Store and press its own “Add” button. Oxide shows what it may do and adds it once you agree.'), list);
  const card = (x) => {
    if (x.none) return h('p.empty', 'No extensions installed.');
    const remove = h('button.btn.danger', { onclick: () => {
      // Ask in place: the same button now confirms.
      if (remove.sure) return tell('ext.remove', { id: x.id });
      remove.sure = true;
      remove.classList.add('sure');
      remove.textContent = 'Remove for good?';
      setTimeout(() => { remove.sure = false; remove.classList.remove('sure'); remove.textContent = 'Remove'; }, 4000);
    } }, 'Remove');
    return h('div.ext', extIcon(x.id),
      h('h2', x.name, h('span.muted', { style: 'font-weight:400' }, ` ${x.version}`)),
      h('input.switch', { type: 'checkbox', disabled: x.barred, 'aria-label': `Turn ${x.name} on or off`, onchange: (e) => tell('ext.enable', { id: x.id, on: e.target.checked }) }),
      h('div.body', x.mark && h('p.dl-bad', x.mark), x.description && h('p.muted', x.description),
        x.permissions.length > 0 && h('p.muted', `Can: ${x.permissions.map((p) => p[0].toLowerCase() + p.slice(1)).join('; ')}`),
        x.dir && h('p.muted.cut', { title: x.dir }, `Loaded from ${x.dir}`),
        x.newer && h('p.newer', `Version ${x.newer} is ready and asks for more access than you agreed to.`),
        h('div.line',
          x.newer && h('button.btn.main', { onclick: () => tell('ext.update', { id: x.id }) }, 'Look at the update'),
          x.options && h('button.btn.options', { onclick: () => tell('ext.options', { id: x.id }) }, 'Options'),
          remove)));
  };
  refresh.extensions = async () => {
    const all = await call('ext.list');
    check.hidden = !all.some((x) => x.from === 'store');
    keyed(list, all.length ? all : [{ none: true }], {
      id: (x) => x.id || 'none',
      sign: (x) => JSON.stringify({ ...x, enabled: 0 }),
      make: card,
      // Turning one on or off leaves its card alone, so the switch can finish its move.
      update: (el, x) => {
        if (x.none) return;
        el.classList.toggle('off', !x.enabled);
        $('.switch', el).checked = x.enabled;
        const o = $('.options', el);
        if (o) o.hidden = !x.enabled;
      },
      gone: 'gone ext',
    });
  };
  listen((m) => {
    if (m.type !== 'extsChecked') return;
    if (check.busy) toast(m.text || 'Extensions are up to date');
    check.busy = false;
    paint();
  });
  await refresh.extensions();
}

// ---- crashed page

function crash() {
  const url = h('p.note.cut');
  call('crash.get').then((d) => { url.textContent = pretty(d?.url || ''); });
  document.title = 'Page crashed';
  app.replaceChildren(h('div.new', h('h1', 'This page stopped working'), h('p.note', 'It may have run out of memory. Your other tabs are not affected.'),
    url, h('button.btn.main', { onclick: () => tell('crash.reload') }, 'Load it again')));
  play($('.new'), FADE, 160);
}

listen((m) => { if (m.type === 'changed') refresh[m.what]?.(); });
if (page === 'settings') import('/settings.js').then((m) => m.default({ shell, toast, refresh, debounce }));
else ({ newtab, history, bookmarks, downloads, extensions, crash })[page]?.();

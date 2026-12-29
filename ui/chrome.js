import { $, call, inert, parts, count, extIcon, favicon, h, icon, keyOf, listen, pretty, tell } from '/common.js';
import { during, FADE, flow, keyed, leave, play, POP, rate, swap } from '/motion.js';

const url = $('#url');
let state = { tabs: [], groups: [], nav: null, exts: [], downloads: {} };
let items = []; // address suggestions
let sel = 0;
let typed = false; // the user has edited the address
let asked = ''; // the text the suggestions are for

const cmd = (name) => tell('cmd', { name });
const rectOf = (el, end = false) => {
  const r = el.getBoundingClientRect();
  return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, end };
};
const at = (e) => ({ left: e.clientX, right: e.clientX, top: e.clientY, bottom: e.clientY });

// ---- fixed buttons

for (const [id, name] of [['add', 'plus'], ['alltabs', 'down'], ['back', 'back'], ['fwd', 'forward'], ['home', 'home'], ['shield', 'shield'], ['extmenu', 'puzzle'], ['downloads', 'download'],
  ['bookmarks', 'star'], ['history', 'history'], ['menu', 'menu'], ['star', 'star'], ['moremarks', 'more'], ['split', 'split'], ['read', 'book'], ['article', 'book'], ['small', 'back']]) $('#' + id).prepend(icon(name));
/** A tip with the shortcut the user has for it. */
const tip = (text, cmd) => (keyOf(cmd) ? `${text} (${keyOf(cmd)})` : text);
const drawTips = () => { for (const e of document.querySelectorAll('[data-tip]')) e.title = tip(e.dataset.tip, e.dataset.key) + (e.dataset.more || ''); };
drawTips();
$('#split').onclick = () => cmd('split.toggle');
$('#read').onclick = $('#article').onclick = () => cmd('page.read');
$('#small').onclick = () => cmd('tabs.small');
$('#add').onclick = () => cmd('tab.new');
$('#back').onclick = () => cmd('nav.back');
$('#fwd').onclick = () => cmd('nav.forward');
$('#reload').onclick = () => cmd(state.nav?.loading ? 'nav.stop' : 'nav.reload');
$('#home').onclick = () => cmd('nav.home');
$('#bookmarks').onclick = () => cmd('open.bookmarks');
$('#history').onclick = () => cmd('open.history');
$('#zoom').onclick = () => cmd('zoom.reset');
$('#renew').onclick = () => tell('engine.renew');
const [bmin, bmax, bclose] = document.querySelectorAll('#win button');
bmin.append(icon('wmin'));
bclose.append(icon('close'));
for (const b of [bmin, bmax, bclose]) b.onclick = () => cmd(b.dataset.cmd);

/** Shows that what a button stands for is on. `open` is for its menu. */
const lit = (b, on) => { b.classList.toggle('lit', on); b.setAttribute('aria-pressed', on); };

function menu(kind, el, { end = true, ...extra } = {}) {
  document.querySelectorAll('.tool.open').forEach((b) => b.classList.remove('open'));
  if (el.matches('.tool')) el.classList.add('open');
  tell('menu', { kind, rect: rectOf(el, end), ...extra });
}
for (const [id, kind, end] of [['menu', 'menu', true], ['shield', 'shield', true], ['extmenu', 'exts', true], ['downloads', 'downloads', true], ['star', 'bookmark', true], ['site', 'site', false], ['alltabs', 'tabs', true]]) {
  $('#' + id).onclick = () => menu(kind, $('#' + id), { end });
}
$('#install').onclick = () => tell('ext.store', { id: state.nav.storeExt.id });
$('#held').onclick = () => menu('held', $('#held'));

// Back and Forward list where they lead when held or right-clicked.
for (const id of ['back', 'fwd']) {
  const b = $('#' + id);
  let hold;
  const list = () => { b.held = true; menu('trail', b, { end: false, way: id }); };
  b.addEventListener('pointerdown', (e) => { b.held = false; if (!e.button) hold = setTimeout(list, 450); });
  for (const t of ['pointerup', 'pointerleave']) b.addEventListener(t, () => clearTimeout(hold));
  b.addEventListener('click', (e) => { if (b.held) { e.stopImmediatePropagation(); b.held = false; } }, true);
  b.addEventListener('contextmenu', () => { clearTimeout(hold); if (!b.disabled) list(); });
}

// ---- spaces

$('#space').onclick = () => menu('spaces', $('#space'), { end: false });
$('#space').oncontextmenu = () => menu('space', $('#space'), { end: false, id: state.space.id });
$('#space').append(icon('sound'));
/** The button is there once there is a choice. */
function drawSpace() {
  const [b, s] = [$('#space'), state.space];
  b.hidden = !s;
  if (!s) return;
  b.dataset.color = s.color;
  b.querySelector('span').textContent = s.name;
  b.classList.toggle('loud', s.audible);
  b.title = `Space: ${s.name}${s.audible ? '\nA tab in another space is playing' : ''}`;
  b.setAttribute('aria-label', `Spaces, now in ${s.name}`);
}

// ---- tabs

const tabEls = new Map();
function makeTab(t) {
  const fav = h('span.fav');
  const title = h('span.t.cut');
  const snd = h('button.snd', { onclick: (e) => { e.stopPropagation(); tell('tab.mute', { id: t.id, on: !el.data.muted }); } });
  const x = h('button.x', { onclick: (e) => { e.stopPropagation(); holdWidth(el); tell('tab.close', { id: t.id }); } }, icon('close'));
  const el = h('div.tab', { role: 'tab' }, h('i.reach'), fav, h('span.two', { title: 'Side by side with another tab' }, icon('split')), title, snd, x);
  Object.assign(el, { fav, titleEl: title, snd, x });
  el.addEventListener('pointerdown', (e) => {
    if (e.button || e.target.closest('button')) return;
    tell('tab.activate', { id: t.id });
    startDrag(e, el, t.id);
  });
  el.addEventListener('mousedown', (e) => { if (e.button === 1) e.preventDefault(); });
  el.addEventListener('auxclick', (e) => { if (e.button === 1) { holdWidth(el); tell('tab.close', { id: t.id }); } });
  el.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    tell('menu', { kind: 'tab', id: t.id, rect: at(e) });
  });
  return el;
}

function drawTab(el, t) {
  const old = el.data || {};
  el.data = t;
  el.className = `tab${t.id === state.active ? ' on' : ''}${t.pinned ? ' pin' : ''}${t.asleep ? ' asleep' : ''}${el.dragging ? ' drag' : ''}${el.out ? ' out' : ''}${t.group ? ' in' : ''}${t.beside ? ' duo' : ''}${t.beside === state.active ? ' beside' : ''}${folded(t) ? ' away' : ''}`;
  if (t.group) el.dataset.color = groupOf(t.group)?.color; else delete el.dataset.color;
  el.setAttribute('aria-selected', t.id === state.active);
  const name = t.title || (t.url.startsWith('oxide://newtab') ? 'New tab' : pretty(t.url)) || 'Loading…';
  if (el.titleEl.textContent !== name) el.titleEl.textContent = name;
  el.title = `${name}${t.asleep ? '\nAsleep to save memory' : ''}${t.volume < 100 ? `\nVolume ${t.volume}%` : ''}`;
  el.x.title = tip('Close tab', 'tab.close');
  el.x.setAttribute('aria-label', `Close ${name}`);
  if (old.loading !== t.loading || old.icon !== t.icon || old.url !== t.url) {
    const f = t.loading ? h('span.fav', h('span.spin')) : favicon(t.icon, t.url);
    // Sites that change their address all the time should not make the icon blink.
    if (!(old.loading === t.loading && old.icon === t.icon && !t.url.startsWith('oxide:') && !old.url?.startsWith('oxide:'))) {
      el.fav.replaceWith(f);
      el.fav = f;
      if (old.id) play(f.firstElementChild, POP, 130);
    }
  }
  el.snd.hidden = !(t.audible || t.muted);
  if (old.muted !== t.muted || !el.snd.firstChild) {
    el.snd.title = t.muted ? 'Unmute tab' : 'Mute tab';
    el.snd.setAttribute('aria-label', el.snd.title);
    swap(el.snd, String(t.muted), () => icon(t.muted ? 'mute' : 'sound'));
  }
}

// ---- groups of tabs

const groupEls = new Map();
let carried = 0; // the group being dragged, whose tabs are out of sight meanwhile
const groupOf = (id) => state.groups.find((g) => g.id === id);
/** A folded group shows only the tab on screen. */
const folded = (t) => !!t.group && (carried === t.group || !!groupOf(t.group)?.shut && t.id !== state.active);
function makeGroup(g) {
  const el = h('button.group', { onclick: () => { if (el.moved) el.moved = false; else tell('group.edit', { id: g.id, shut: !el.data.shut }); } }, h('span.cut'), h('i.reach'), h('b'));
  el.addEventListener('pointerdown', (e) => { if (!e.button) startGroupDrag(e, el, g.id); });
  el.addEventListener('contextmenu', (e) => { e.preventDefault(); tell('menu', { kind: 'group', id: g.id, rect: rectOf(el) }); });
  return el;
}
function drawGroup(el, g) {
  el.data = g;
  el.dataset.color = g.color;
  el.classList.toggle('drag', !!el.dragging);
  const n = state.tabs.filter((t) => t.group === g.id).length;
  el.firstChild.textContent = g.name;
  el.firstChild.hidden = !g.name;
  el.lastChild.textContent = g.shut || !g.name ? n : '';
  el.title = `${g.name || 'Group'}: ${count(n, 'tab')}. Click to ${g.shut ? 'unfold' : 'fold'}, right-click for more.`;
  el.setAttribute('aria-expanded', !g.shut);
}

let naming = 0; // a group that was just made, whose label may still be on its way
function nameGroup() {
  const el = groupEls.get(naming);
  if (!el) return;
  naming = 0;
  tell('menu', { kind: 'group', id: el.data.id, rect: rectOf(el) });
}

let order = '';
let rowOf; // the space the row was drawn for
const inRow = () => [...groupEls.values(), ...tabEls.values(), $('#add')].filter((e) => e.isConnected && !e.dragging && !e.classList.contains('away'));
const GROW = [{ opacity: 0, clipPath: 'inset(0 100% 0 0)' }, { opacity: 1, clipPath: 'inset(0 0 0 0)' }];
function drawTabs(moved) {
  const box = $('#tabs');
  const other = rowOf !== undefined && rowOf !== state.space?.id && !!order && !state.tabs.some((t) => tabEls.has(t.id));
  rowOf = state.space?.id;
  const key = state.tabs.map((t) => `${t.id}${t.pinned ? 'p' : ''}g${t.group}${folded(t) ? 'f' : ''}`).join();
  const place = () => {
    const layer = state.side ? $('#side') : $('#strip');
    const live = new Set(state.tabs.map((t) => t.id));
    for (const [id, el] of tabEls) if (!live.has(id)) { tabEls.delete(id); if (other) el.remove(); else leave(el, layer, 'gone was-tab'); }
    for (const [id, el] of groupEls) if (!groupOf(id)) { groupEls.delete(id); if (other) el.remove(); else leave(el, layer, 'gone was-group'); }
    let i = 0;
    let last = 0;
    const put = (el) => { if (box.children[i] !== el) box.insertBefore(el, box.children[i] || null); i++; };
    for (const t of state.tabs) {
      if (t.group && t.group !== last) {
        const g = groupOf(t.group);
        let el = groupEls.get(g.id);
        if (!el) groupEls.set(g.id, (el = makeGroup(g)));
        put(el);
        drawGroup(el, g);
      }
      last = t.group;
      let el = tabEls.get(t.id);
      if (!el) tabEls.set(t.id, (el = makeTab(t)));
      put(el);
      drawTab(el, t);
    }
    if (moved) tabEls.get(state.active)?.scrollIntoView({ inline: 'nearest', block: 'nearest' });
  };
  // Another space: the row is a different one, so nothing slides.
  if (other) { place(); play(box, FADE, 160); } else if ((key === order && !moved) || !order) place(); else flow(inRow, place, 180, state.side ? FADE : GROW);
  order = key;
  for (const el of [...tabEls.values(), ...groupEls.values()]) el.follow?.();
}

// Closing several tabs in a row: the widths wait until the pointer leaves, so the next X is already under it.
function holdWidth(el) {
  if (!el.data.pinned && !state.side) $('#strip').style.setProperty('--held-w', `${el.offsetWidth}px`);
}
$('#strip').addEventListener('pointerleave', () => {
  const s = $('#strip').style;
  if (s.getPropertyValue('--held-w')) flow(inRow, () => s.removeProperty('--held-w'));
});

/**
 * Lets `el` follow the pointer along its row, or up and down in the strip at the side. Places are compared by where elements belong, not where a slide has them now.
 * The pointer is captured by the row, not the element: moving an element in the page would end its own capture.
 * `leave` is told where the pointer is once it has left the row for good, null when it comes back, and at the end
 * whether it was let go out there.
 */
let callOff;
function dragAlong(e, el, row, moveTo, done, down = false, leave) {
  const [client, near, start, far, scroll, room] = down ? ['clientY', 'top', 'offsetTop', 'offsetHeight', 'scrollTop', 'clientHeight'] : ['clientX', 'left', 'offsetLeft', 'offsetWidth', 'scrollLeft', 'clientWidth'];
  const by = (n) => (down ? `0 ${n}px` : `${n}px 0`);
  const from = e[client];
  const base = row.getBoundingClientRect()[near] - row[start]; // the row may not begin at the edge of the window
  const grab = from - el.getBoundingClientRect()[near];
  const left = (n) => n[start] - row[scroll];
  const least = row[start] + (down ? 0 : parseFloat(getComputedStyle(row).paddingLeft));
  let x = from - base;
  let sent;
  const gone = (ev) => {
    const r = (down ? $('#side') : $('#strip')).getBoundingClientRect();
    const [px, py] = [ev.clientX, ev.clientY];
    return px < -24 || py < -24 || (down ? px > r.right + 40 || py > innerHeight + 24 : py > r.bottom + 40 || px > innerWidth + 24);
  };
  el.follow = () => {
    if (!el.dragging) return;
    const to = Math.max(least, Math.min(x - grab, row[start] + row[room] - el[far]));
    el.style.translate = el.out ? '' : by(to - left(el)); // outside, its place in the row waits for it
  };
  const move = (ev) => {
    if (!ev.buttons) return up({ type: 'pointercancel' }); // nobody said that it was let go
    x = ev[client] - base;
    if (!el.dragging && Math.abs(ev[client] - from) < 6 && !(leave && gone(ev))) return; // it may leave straight away from the row
    if (!el.dragging) { el.dragging = true; el.slide?.cancel(); row.setPointerCapture(ev.pointerId); el.classList.add('drag'); callOff = () => up({ type: 'pointercancel' }); }
    const was = el.out;
    el.out = !!leave && gone(ev);
    el.classList.toggle('out', el.out);
    el.follow();
    if (el.out || was) leave(el.out ? ev : null);
    if (el.out) return;
    const list = [...row.children].filter((n) => !n.inert && !n.classList.contains('away'));
    const i = list.indexOf(el);
    const mid = (n) => left(n) + n[far] / 2;
    // Swap once the pointer passes the middle of a neighbour, so items of different widths don't flicker.
    const to = i > 0 && x < mid(list[i - 1]) ? i - 1 : i < list.length - 1 && x > mid(list[i + 1]) ? i + 1 : i;
    if (to !== i && sent !== `${i}>${to}` && moveTo(to, list, i) !== false) sent = `${i}>${to}`;
  };
  const up = (ev) => {
    callOff = undefined;
    if (el.out) leave(ev, ev.type === 'pointerup');
    el.out = false;
    el.classList.remove('out');
    const was = el.style.translate;
    const moved = el.dragging;
    el.dragging = false;
    el.follow = undefined;
    el.style.translate = '';
    el.classList.remove('drag');
    if (was) el.slide = play(el, [{ translate: was }, { translate: '0 0' }]);
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', up);
    removeEventListener('pointercancel', up);
    done?.(moved);
  };
  addEventListener('pointermove', move); // on its first move a quick pointer may be past the row already
  addEventListener('pointerup', up);
  addEventListener('pointercancel', up);
}
/** The first tab after everything `test` holds for, which is what something is put before; 0 for the end. */
const after = (test) => state.tabs[state.tabs.findLastIndex(test) + 1]?.id || 0;
// A tab takes the group of the one it passes. Passing a group's label leads into the group or out of it.
const startDrag = (e, el, id) => dragAlong(e, el, $('#tabs'), (to, list, i) => {
  const [n, on] = [list[to], to > i];
  if (n.classList.contains('group')) {
    const g = n.data;
    const first = state.tabs.find((t) => t.group === g.id && t.id !== id)?.id;
    if (on && g.shut) tell('tab.move', { id, before: after((t) => t.group === g.id), group: 0 });
    else tell('tab.move', { id, before: first || after((t) => t.id === id), group: on ? g.id : 0 });
  } else tell('tab.move', { id, before: on ? after((t) => t.id === n.data.id) : n.data.id, group: n.data.group });
}, undefined, state.side, carrying(e, el, id));
/** Out of the strip a tab is on its way to a window of its own, or to another one. */
function carrying(e, el, id) {
  const [a, b] = [el.getBoundingClientRect(), $('#tabs').getBoundingClientRect()];
  const grip = { gx: Math.max(0, b.left) + Math.min(e.clientX - a.left, 160), gy: Math.min(e.clientY, 60) };
  let due = 0;
  return (ev, dropped) => {
    cancelAnimationFrame(due);
    if (!ev || dropped === false) return tell('tab.stay');
    const at = { id, x: ev.clientX, y: ev.clientY };
    if (dropped) tell('tab.drop', { ...at, ...grip }); else due = requestAnimationFrame(() => tell('tab.carry', at));
  };
}
/** A tab from another window was dropped here: it goes where the pointer was. */
let landed;
function land() {
  const el = landed && tabEls.get(landed.id);
  if (!el) return;
  const { id, x, y } = landed;
  landed = undefined;
  const past = (n) => { const r = n.getBoundingClientRect(); return state.side ? y > r.top + r.height / 2 : x > r.left + r.width / 2; };
  const next = state.tabs.find((t) => t.id !== id && !folded(t) && !past(tabEls.get(t.id)));
  if (next) tell('tab.move', { id, before: next.id, group: 0 });
}
const startGroupDrag = (e, el, id) => dragAlong(e, el, $('#tabs'), (to, list, i) => {
  if (!carried) return false; // its tabs are still folded into it at the next move
  const n = list[to];
  const g = n.classList.contains('group') ? n.data.id : n.data.group;
  const its = (t) => (g ? t.group === g : t.id === n.data.id);
  tell('group.move', { id, before: to > i ? after(its) : state.tabs.find(its).id });
}, (moved) => {
  el.moved = moved;
  carried = 0;
  if (moved) drawTabs(false);
}, state.side);
$('#tabs').addEventListener('pointermove', () => {
  const el = [...groupEls.values()].find((g) => g.dragging);
  if (el && !carried) { carried = el.data.id; drawTabs(false); }
});
$('#tabs').addEventListener('wheel', (e) => { if (!state.side) $('#tabs').scrollLeft += e.deltaY || e.deltaX; }, { passive: true });

// ---- the strip on top or at the side

function placeStrip() {
  const side = !!state.side;
  const root = document.documentElement;
  if (root.classList.contains('side') === side && placeStrip.done) return;
  placeStrip.done = true;
  root.classList.toggle('side', side);
  $('#side').hidden = !side;
  if (side) {
    $('#side').prepend($('#space'), $('#tabs'), $('#add'));
    $('#bar').append($('#alltabs'), $('#drag'), $('#badge'), $('#win'));
  } else $('#strip').append($('#space'), $('#tabs'), $('#add'), $('#drag'), $('#badge'), $('#alltabs'), $('#win'));
  for (const el of tabEls.values()) el.slide?.cancel();
}

// ---- address bar

const shown = () => {
  const u = state.nav?.url || '';
  return u.startsWith('oxide://newtab') ? '' : u;
};
const resetUrl = () => { typed = false; url.value = document.activeElement === url ? shown() : pretty(shown()); tellWhere(); };
/** Draws the address over the field, with the part of the host that belongs to one owner in full strength. */
function tellWhere() {
  const [scheme, host, rest] = parts(shown());
  const on = !typed && document.activeElement !== url && !!host && /^https?:/.test(shown());
  $('#address').classList.toggle('told', on);
  if (!on) return;
  const own = state.nav.site && host.replace(/:\d+$/, '').endsWith(state.nav.site) ? host.lastIndexOf(state.nav.site) : 0;
  const [front, name, end] = [$('#where span i'), $('#where b'), $('#where > i')];
  front.textContent = scheme + host.slice(0, own);
  name.textContent = host.slice(own);
  end.textContent = rest;
  const w = $('#where');
  w.style.left = `${url.offsetLeft + 2}px`;
  w.style.right = `${$('#address').clientWidth - url.offsetLeft - url.offsetWidth}px`;
  const box = $('#where span');
  box.classList.toggle('cut-front', front.offsetWidth + name.offsetWidth > box.clientWidth + 1);
}

async function suggest(fill) {
  sel = 0;
  const text = url.value;
  if (!text.trim()) { items = []; tell('overlay.hide'); return; }
  asked = text;
  const got = await call('suggest', { text, fill, rect: rectOf($('#address')) });
  if (url.value !== text) return;
  items = got || [];
  const whole = items[0]?.fill;
  // The rest of the address is written selected, so typing on simply replaces it.
  if (fill && whole?.toLowerCase().startsWith(text.toLowerCase()) && url.selectionStart === text.length && url.selectionEnd === text.length) {
    url.value = text + whole.slice(text.length);
    url.setSelectionRange(text.length, url.value.length);
  }
}
function pick(to, newTab) {
  items = [];
  typed = false;
  if (to.trim()) tell('go', { text: to, newTab });
}
function choose(it, newTab) {
  if (it.kind === 'tab') { items = []; typed = false; tell('tab.pick', { id: it.id }); } else pick(it.url, newTab);
}
url.addEventListener('focus', () => { $('#address').classList.remove('told'); if (!typed) { url.value = shown(); url.select(); } });
url.addEventListener('mouseup', (e) => { if (url.fresh) { e.preventDefault(); url.fresh = false; } });
url.addEventListener('mousedown', (e) => { if (!e.button) url.fresh = document.activeElement !== url; });
url.addEventListener('blur', () => { setTimeout(() => { if (document.activeElement !== url && !url.menu) { items = []; resetUrl(); } }, 120); });
url.addEventListener('input', (e) => {
  typed = true;
  // Only while text is being added at the end; never against someone who is deleting.
  suggest(e.inputType === 'insertText' && !e.isComposing && url.selectionEnd === url.value.length);
});
const written = (it) => (it.kind === 'search' || it.kind === 'idea' ? it.title : pretty(it.url));
url.addEventListener('keydown', (e) => {
  if (e.isComposing) return;
  if (e.key === 'Enter') {
    e.preventDefault();
    if (sel > 0 && items[sel]) choose(items[sel], e.altKey);
    else pick(items[0]?.fill && url.value.toLowerCase() === items[0].fill.toLowerCase() ? items[0].url : url.value, e.altKey);
  } else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && items.length) {
    e.preventDefault();
    if (sel === 0) url.own = url.value;
    sel = (sel + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
    url.value = sel === 0 ? url.own : written(items[sel]);
    tell('suggest.sel', { sel });
  } else if (e.key === 'Delete' && e.shiftKey && sel > 0 && items[sel]?.kind === 'history') {
    e.preventDefault();
    tell('suggest.forget', { url: items[sel].url });
    url.value = url.own;
    suggest(false);
  } else if (e.key === 'Escape') {
    e.preventDefault();
    if (items.length) { items = []; tell('overlay.hide'); if (url.selectionStart !== url.selectionEnd) url.setRangeText(''); } else { resetUrl(); tell('focusPage'); }
  }
});
url.addEventListener('contextmenu', (e) => {
  e.preventDefault();
  url.fresh = false;
  url.menu = true;
  if (document.activeElement !== url) { url.focus(); url.select(); }
  url.held = [url.selectionStart, url.selectionEnd];
  tell('menu', { kind: 'edit', rect: at(e), selected: url.held[0] !== url.held[1], empty: !url.value });
});
/** The address bar's own right-click menu. The clipboard is read and written by Rust. */
function edit(m) {
  url.focus();
  const [a, b] = url.held || [0, url.value.length];
  const part = url.value.slice(a, b);
  if (m.what === 'all') { url.select(); return; }
  // Copying the whole address gives the real one, not the shortened form on screen.
  if (m.what === 'copy' || m.what === 'cut') tell('clip.write', { text: part === url.value && !typed ? shown() || part : part });
  if (m.what === 'cut' || m.what === 'paste') {
    url.setRangeText(m.what === 'cut' ? '' : m.text.replace(/\s*[\r\n]+\s*/g, ' ').trim(), a, b, 'end');
    typed = true;
    suggest(false);
  } else url.setSelectionRange(a, b);
}

// ---- bookmarks bar

let marksKey = '';
const markBox = $('#marklist');
function drawMarks() {
  $('#marks').hidden = !state.bookmarks;
  const key = JSON.stringify(state.bookmarks);
  if (!state.bookmarks || key === marksKey || markBox.busy) return;
  marksKey = key;
  const open = (b, where) => tell('open', { url: b.url, where });
  const list = state.bookmarks;
  const make = (b) => {
    if (b.name) {
      const el = h('button.mark', icon('folder'), h('span.cut', b.name));
      el.onclick = () => menu('folder', el, { end: false, folder: b.name });
      return el;
    }
    const el = h('button.mark', {
      title: `${b.title}\n${pretty(b.url)}`,
      onclick: (e) => { if (el.moved) el.moved = false; else open(b, e.ctrlKey ? 'back' : 'here'); },
      onauxclick: (e) => { if (e.button === 1) open(b, 'back'); },
      oncontextmenu: (e) => tell('menu', { kind: 'mark', id: b.id, rect: at(e) }),
      onpointerdown: (e) => {
        if (e.button) return;
        dragAlong(e, el, markBox, (to, els) => {
          const rest = els.filter((n) => n !== el);
          if (rest[to] && !rest[to].dataset.id) return; // folders stay behind the bookmarks
          flow(() => els.filter((n) => n !== el), () => markBox.insertBefore(el, rest[to] || null));
          el.follow();
        }, (moved) => {
          markBox.busy = false;
          el.moved = moved;
          if (moved) tell('bookmark.move', { id: b.id, before: +el.nextElementSibling?.dataset.id || 0 });
        });
      },
    }, favicon(b.host, b.url), h('span.cut', b.title || pretty(b.url)));
    el.dataset.id = b.id;
    return el;
  };
  markBox.querySelector('.muted')?.remove();
  keyed(markBox, list, { id: (b) => (b.name ? `f${b.name}` : b.id), sign: (b) => JSON.stringify([b.title, b.url]), make, layer: $('#marks'), gone: 'gone was-mark' });
  if (!list.length) markBox.append(h('span.muted', `Bookmarks you save appear here.${keyOf('bookmark.toggle') ? ` Press ${keyOf('bookmark.toggle')} on any page.` : ''}`));
  fitMarks();
}
/** What does not fit is reached through the button at the end. */
function fitMarks() {
  const over = [...markBox.children].filter((e) => !e.inert && e.matches('.mark') && e.offsetLeft - markBox.offsetLeft + e.offsetWidth > markBox.clientWidth + 1);
  const more = $('#moremarks');
  more.hidden = !over.length;
  more.from = markBox.querySelectorAll('.mark').length - over.length;
}
$('#moremarks').onclick = () => menu('moremarks', $('#moremarks'), { from: $('#moremarks').from });
new ResizeObserver(fitMarks).observe(markBox);
new ResizeObserver(() => tellWhere()).observe(url);

// Links and tabs dropped on the bar become bookmarks.
const bar = $('#marks');
const dropped = (e) => [...e.dataTransfer.types].includes('text/uri-list');
bar.addEventListener('dragover', (e) => { if (dropped(e)) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; bar.classList.add('drop'); } });
bar.addEventListener('dragleave', () => bar.classList.remove('drop'));
bar.addEventListener('drop', (e) => {
  bar.classList.remove('drop');
  e.preventDefault();
  const u = e.dataTransfer.getData('text/uri-list').split(/\r?\n/).find((x) => x && !x.startsWith('#'));
  if (!/^https?:\/\//.test(u || '')) return;
  const text = new DOMParser().parseFromString(inert(e.dataTransfer.getData('text/html')), 'text/html').querySelector('a')?.textContent.trim();
  tell('bookmark.save', { url: u, title: text?.slice(0, 120) || pretty(u) });
});

// ---- the line that shows a page is loading. The engine reports no percentage, so it only says "working".

const line = $('#line');
let lineFor;
let lineAnim;
let lineWait;
function drawLine(id, loading) {
  if (lineFor !== id) { lineFor = id; clearTimeout(lineWait); lineWait = 0; lineAnim?.cancel(); line.hidden = true; }
  if (loading && line.hidden && !lineWait && rate()) {
    lineWait = setTimeout(() => {
      lineWait = 0;
      line.hidden = false;
      lineAnim = line.animate([{ transform: 'scaleX(0)' }, { transform: 'scaleX(.88)' }], { duration: 9000, easing: 'cubic-bezier(.1,.7,.1,1)', fill: 'forwards' });
    }, 150);
  } else if (!loading) {
    clearTimeout(lineWait);
    lineWait = 0;
    if (line.hidden || line.ending) return;
    const now = getComputedStyle(line).transform;
    line.ending = true;
    lineAnim?.cancel();
    lineAnim = play(line, [{ transform: now, opacity: 1 }, { transform: 'none', opacity: 1, offset: 0.5 }, { transform: 'none', opacity: 0 }], 320);
    const end = () => { line.hidden = true; line.ending = false; };
    if (lineAnim) lineAnim.onfinish = lineAnim.oncancel = end; else end();
  }
}

// ---- everything else

const PARTS = { back: 'back', forward: 'fwd', reload: 'reload', home: 'home', address: 'address', shield: 'shield', extensions: 'extarea', downloads: 'downloads', bookmarks: 'bookmarks', history: 'history', split: 'split', read: 'read' };
let partsKey = '';
function drawParts() {
  const key = state.toolbar.join();
  if (key === partsKey) return;
  const change = () => {
    const had = document.activeElement === url && [url.selectionStart, url.selectionEnd];
    for (const [k, id] of Object.entries(PARTS)) $('#' + id).hidden = !state.toolbar.includes(k);
    for (const k of state.toolbar) $('#bar').insertBefore($('#' + PARTS[k]), $('#menu'));
    if (had) { url.focus(); url.setSelectionRange(...had); }
  };
  if (partsKey) flow(() => [...$('#bar').children].filter((e) => !e.hidden && !e.inert && e.id !== 'address' && e.id !== 'line' && e.id !== 'win' && e.id !== 'drag'), change); else change();
  partsKey = key;
}

function draw(was) {
  const moved = was.active !== state.active;
  document.documentElement.classList.toggle('private', state.private);
  document.documentElement.classList.toggle('max', state.maximized);
  $('#badge').hidden = !state.private;
  const renew = $('#renew');
  renew.hidden = !state.newEngine && !state.newVersion;
  renew.title = `${state.newVersion ? 'A new version of Oxide is ready.' : 'A newer browser engine with security fixes is installed.'} It is used after a restart. Your tabs come back.`;
  placeStrip();
  drawSpace();
  drawParts();
  drawTabs(moved);
  drawMarks();
  const n = state.nav;
  if (!n) return;
  $('#back').disabled = !n.back;
  $('#fwd').disabled = !n.forward;
  const r = $('#reload');
  swap(r, n.loading ? 'stop' : 'reload', () => icon(n.loading ? 'stop' : 'reload'));
  r.title = n.loading ? 'Stop' : tip('Reload', 'nav.reload');
  r.setAttribute('aria-label', n.loading ? 'Stop' : 'Reload');
  if (bmax.key !== state.maximized) {
    bmax.key = state.maximized;
    bmax.replaceChildren(icon(state.maximized ? 'wrest' : 'wmax'));
    bmax.setAttribute('aria-label', state.maximized ? 'Restore' : 'Maximize');
  }
  drawLine(state.active, n.loading);

  if (!typed) resetUrl();
  url.placeholder = `Search ${state.search} or enter an address`;
  const plain = /^http:\/\/(?!(localhost|127\.[\d.]+|\[::1\])([:\/]|$))/.test(n.url); // this computer counts as safe, as in Chrome
  const site = $('#site');
  // The engine knows whether the certificate was right. The address alone does not.
  const broken = n.url.startsWith('https://') && n.safety.startsWith('insecure');
  const lock = n.reading ? 'book' : plain || broken ? 'warn' : n.url.startsWith('https://') && n.safety === 'secure' ? 'lock' : shown() ? 'globe' : 'search';
  swap(site, lock, () => icon(lock));
  site.classList.toggle('bad', plain || broken);
  site.disabled = !shown();

  const star = $('#star');
  star.classList.toggle('on', n.bookmarked);
  star.title = tip(n.bookmarked ? 'Edit bookmark' : 'Bookmark this page', 'bookmark.toggle');
  star.setAttribute('aria-label', star.title);
  star.hidden = !/^(https?|file):/.test(n.url);
  if (n.bookmarked && was.nav && !was.nav.bookmarked && was.nav.url === n.url) play($('#star svg'), [{ scale: 0.6 }, { scale: 1.15, offset: 0.6 }, { scale: 1 }], 240);
  lit($('#split'), state.tabs.some((t) => t.id === state.active && t.beside));
  $('#read').disabled = !n.readable;
  $('#article').hidden = !n.readable || state.toolbar.includes('read'); // one of them is enough
  for (const b of [$('#read'), $('#article')]) {
    lit(b, !!n.reading);
    b.title = tip(n.reading ? 'Show the original page' : 'Reading view', 'page.read');
    b.setAttribute('aria-label', b.title);
  }
  $('#zoom').hidden = n.zoom === n.zoomHome;
  $('#zoom').textContent = `${n.zoom}%`;
  const held = $('#held');
  held.hidden = !n.held;
  if (n.held) {
    if (!held.firstChild) held.append(icon('shield'), h('span'), h('b'));
    held.querySelector('span').textContent = n.held === 1 ? 'Tab blocked' : 'Tabs blocked';
    held.querySelector('b').textContent = n.held;
  }
  held.title = `${count(n.held, 'new tab')} blocked on this page. Click to see ${n.held === 1 ? 'it' : 'them'}.`;
  held.setAttribute('aria-label', held.title);
  const inst = $('#install');
  inst.hidden = !n.storeExt;
  if (n.storeExt) inst.textContent = n.storeExt.installed ? 'Reinstall or update' : 'Add to Oxide';

  const sh = $('#shield');
  sh.classList.toggle('on', n.shield);
  const total = $('#shield b');
  total.hidden = !n.blocked;
  total.textContent = n.blocked ? (n.blocked > 999 ? '1k+' : n.blocked) : '';
  sh.title = n.shield ? `Blocking on: ${count(n.blocked, 'request')} blocked` : 'Blocking is off here';
  sh.setAttribute('aria-label', sh.title);

  const d = state.downloads;
  // A button the user put away still shows while something is running.
  if (!state.toolbar.includes('downloads')) $('#downloads').hidden = !d.active;
  $('#downloads i').hidden = !d.active;
  $('#downloads').style.setProperty('--p', d.progress);

  keyed($('#exts'), state.exts.slice(0, 5), {
    id: (x) => x.id,
    sign: (x) => x.name,
    layer: $('#bar'),
    make: (x) => {
      const b = h('button.tool', { title: x.name, 'aria-label': x.name }, extIcon(x.id));
      b.onclick = () => tell('ext.open', { id: x.id, rect: rectOf(b) });
      return b;
    },
  });
}

let popTimer;
let noteTimer;
listen((m) => {
  if (m.type === 'state') {
    const was = state;
    const moved = m.active !== was.active;
    if (moved || m.nav?.url !== was.nav?.url) { if (document.activeElement !== url || moved) typed = false; }
    state = m;
    draw(was);
    nameGroup();
    land();
    if (!was.nav) play(document.body, FADE, 160);
  } else if (m.type === 'focusAddress') {
    typed = false;
    url.focus();
    resetUrl();
    url.select();
  } else if (m.type === 'landed') { landed = m; land(); }
  else if (m.type === 'calloff') callOff?.();
  else if (m.type === 'pick') choose(m, m.newTab);
  else if (m.type === 'ideas') { if (m.text === asked && items.length) items = m.items; }
  else if (m.type === 'edit') edit(m);
  else if (m.type === 'blur') url.blur();
  else if (m.type === 'bookmark') { if (!$('#star').hidden) menu('bookmark', $('#star')); }
  else if (m.type === 'keys') { drawTips(); if (state.nav) draw(state); }
  else if (m.type === 'side') {
    document.documentElement.style.setProperty('--side-w', `${m.w}px`);
    document.documentElement.classList.toggle('small', m.small);
    $('#small').dataset.tip = m.small ? 'Show titles' : 'Only icons';
    $('#small').setAttribute('aria-label', $('#small').dataset.tip);
    drawTips();
  } else if (m.type === 'group') {
    naming = m.id;
    nameGroup();
  } else if (m.type === 'menu') menu(m.kind, $(m.at), m.more);
  else if (m.type === 'menuClosed') {
    document.querySelectorAll('.tool.open').forEach((b) => b.classList.remove('open'));
    url.menu = false;
  } else if (m.type === 'held') {
    if (m.open) setTimeout(() => menu('held', $('#held')), 100); // the button has to be there first
    // Says what happened for a moment, then shrinks to an icon with a number.
    $('#held').classList.add('new');
    clearTimeout(popTimer);
    popTimer = setTimeout(() => $('#held').classList.remove('new'), 5000);
  } else if (m.type === 'note') {
    $('#note').textContent = m.text;
    $('#note').hidden = false;
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => { $('#note').hidden = true; }, 5000);
  } else if (m.type === 'restarted') {
    $('#restarted').hidden = false;
    if (m.why === 'careful') {
      $('#restarted').textContent = 'Tabs not loaded';
      $('#restarted').title = 'The browser engine stopped several times in a row, so your tabs are here but none has been loaded. One of them may be the cause. Click a tab to load it.';
    }
    $('#restarted').onclick = () => { $('#restarted').hidden = true; };
  } else if (m.type === 'downloadStarted') {
    play($('#downloads svg'), [{ translate: '0 0' }, { translate: '0 5px', offset: 0.4 }, { translate: '0 0' }], 420);
  } else if (m.type === 'look') report();
});

// What Windows paints around this page has to match, also while colors are changing over.
let sent = '';
const hex = (name) => {
  const c = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return c.startsWith('#') ? c : `#${(c.match(/[\d.]+/g) || []).slice(0, 3).map((n) => Math.round(+n).toString(16).padStart(2, '0')).join('')}`;
};
function report() {
  during(280, (done) => {
    const c = { strip: hex('--strip'), surface: hex('--surface'), accent: hex('--accent'), dark: matchMedia('(prefers-color-scheme: dark)').matches, done };
    const key = JSON.stringify(c);
    if (key !== sent) { sent = key; tell('color', c); }
  });
}
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', report);
document.addEventListener('contextmenu', (e) => e.preventDefault());
// Coming back from full screen.
document.addEventListener('visibilitychange', () => { if (!document.hidden) play(document.body, FADE, 140); });
report();
tell('ready');

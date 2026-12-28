// The reading view: draws the article that `extract.js` found, as elements and text nodes only.
// Everything in it was written by a website, so addresses are looked at once more before they are used.
import { $, call, h, icon, listen, tell } from '/common.js';
import { play, RISE } from '/motion.js';

const app = $('#app');
const root = document.documentElement;
const web = (u) => typeof u === 'string' && /^https?:\/\//i.test(u);
const LIMITS = { read_size: [14, 32, 1], read_width: [45, 100, 5] };
const settings = { read_size: 19, read_width: 65, read_font: 'serif', read_paper: 'page' };
// Both typefaces come in cuts for different sizes: sturdy and open for small text, finer and closer for large.
const CUTS = [[18, 'Text'], [24, 'Subheading'], [31, 'Heading'], [36, 'Display'], [Infinity, 'Banner']];
const face = (px) => (settings.read_font === 'sans' ? `"Segoe UI Variable ${px < 22 ? 'Text' : 'Display'}", "Segoe UI", system-ui, sans-serif` : `"Sitka ${CUTS.find(([to]) => px <= to)[1]}", Cambria, Georgia, serif`);

// ---- text

const mark = (r) => {
  let n = [];
  r.s.split('\n').forEach((line, i) => { if (i) n.push(h('br')); if (line) n.push(line); });
  if (r.c) n = [h('code', n)];
  if (r.sub) n = [h('sub', n)];
  if (r.sup) n = [h('sup', n)];
  if (r.i) n = [h('em', n)];
  if (r.b) n = [h('strong', n)];
  return n;
};
/** Runs as nodes. What belongs to one link becomes one link, however it is set. */
const text = (runs) => {
  const out = [];
  let link = null;
  for (const r of Array.isArray(runs) ? runs : []) {
    if (typeof r?.s !== 'string') continue;
    const to = web(r.a) ? r.a : '';
    if (!to) { link = null; out.push(...mark(r)); continue; }
    if (link?.to !== to) { link = { to, el: h('a', { href: to }) }; out.push(link.el); }
    link.el.append(...mark(r));
  }
  return out;
};
const plain = (runs) => (Array.isArray(runs) ? runs : []).map((r) => (typeof r?.s === 'string' ? r.s : '')).join('');

// ---- blocks

const list = (b) => h(b.t, { start: b.start }, (b.items || []).map((item) => h('li',
  item.some((r) => r?.items) ? [h('div', text(item.filter((r) => !r?.items))), item.filter((r) => r?.items && /^[uo]l$/.test(r.t)).map(list)] : text(item))));

function picture(b) {
  if (!web(b.src)) return null;
  // The way it loads has to be set before the address.
  const img = h('img', { loading: 'lazy', decoding: 'async', referrerPolicy: 'no-referrer', alt: b.alt || '', width: b.w > 0 && b.h > 0 && b.w, height: b.w > 0 && b.h > 0 && b.h });
  const f = h('figure', img, b.caption?.length && h('figcaption', text(b.caption)));
  img.addEventListener('error', () => f.remove());
  img.src = b.src;
  return f;
}
const numeric = (cell) => /^[\s\d.,:%+\-–−€$£¥()/]*\d[\s\d.,:%+\-–−€$£¥()/]*$/.test(plain(cell));
function table(b, caption) {
  const rows = (b.rows || []).filter(Array.isArray);
  const body = b.head ? rows.slice(1) : rows;
  // A column of numbers lines up on the right.
  const right = (rows[0] || []).map((_, i) => body.length > 0 && body.every((r) => !r[i]?.length || numeric(r[i])) && body.some((r) => r[i]?.length));
  const line = (tag) => (r) => h('tr', r.map((c, i) => h(right[i] ? `${tag}.n` : tag, text(c))));
  return h('figure.table', caption && h('figcaption', text(caption)), h('div.scroll', { tabIndex: 0, role: 'region', 'aria-label': plain(caption) || 'Table' }, h('table', b.head && h('thead', line('th')(rows[0])), h('tbody', body.map(line('td'))))));
}
function blocks(all) {
  const out = [];
  for (let i = 0; i < all.length; i++) {
    const b = all[i];
    if (b.t === 'p' || /^h[234]$/.test(b.t)) out.push(h(b.t, text(b.text)));
    else if (b.t === 'quote') {
      const said = [];
      while (all[i]?.t === 'quote') said.push(h('p', text(all[i++].text)));
      i--;
      out.push(h('blockquote', said));
    } else if (b.t === 'pre') out.push(h('pre', { tabIndex: 0 }, h('code', plain(b.text))));
    else if (b.t === 'ul' || b.t === 'ol') out.push(list(b));
    else if (b.t === 'img') out.push(picture(b));
    else if (b.t === 'caption') { if (all[i + 1]?.t === 'table') out.push(table(all[++i], b.text)); else out.push(h('p.caption', text(b.text))); } else if (b.t === 'table') out.push(table(b));
    else if (b.t === 'hr') out.push(h('hr'));
  }
  return out.filter(Boolean);
}

// ---- how it is set

let perSign = 0.46; // how wide a character of this article is on average, in em
function measure(sample) {
  if (!sample) return;
  const c = document.createElement('canvas').getContext('2d');
  c.font = `100px ${face(settings.read_size)}`;
  perSign = Math.min(0.56, Math.max(0.36, c.measureText(sample).width / sample.length / 100));
}
let sample = '';
function dress() {
  const { read_size: size, read_width: width, read_font: font, read_paper: paper } = settings;
  measure(sample);
  root.dataset.paper = paper;
  root.dataset.font = font;
  root.style.setProperty('--size', `${size}px`);
  for (const [name, times] of [['--face', 1], ['--h1', 2.1], ['--h2', 1.42], ['--h3', 1.18]]) root.style.setProperty(name, face(size * times));
  root.style.setProperty('--measure', `${(width * perSign).toFixed(2)}em`);
  root.style.setProperty('--lead', (1.4 + width * 0.0034).toFixed(3)); // longer lines need more room between them
  for (const f of controls) f();
}
/** Changes the text and keeps the line being read where it is. */
function keep(change) {
  const all = scrollY > 80 ? [...document.querySelectorAll('.text > *')].map((e) => [e, e.getBoundingClientRect()]) : [];
  const [at] = all.find(([, r]) => r.top > 60 && r.top < innerHeight / 2) || all.find(([, r]) => r.bottom > 90) || [];
  const was = at && at.getBoundingClientRect();
  const share = at && (90 - was.top) / was.height;
  change();
  if (!at) return;
  const now = at.getBoundingClientRect();
  scrollBy({ top: was.top > 90 ? now.top - was.top : now.top + now.height * share - 90, behavior: 'instant' });
  lastY = scrollY;
}
let saved = 0;
const save = (change) => {
  saved = Date.now();
  Object.assign(settings, change);
  keep(dress);
  tell('settings.set', change);
};
const take = (s) => { for (const k of Object.keys(settings)) if (s?.[k] !== undefined) settings[k] = s[k]; };

// ---- toolbar

const controls = []; // each shows the settings as they are now
const glyph = (d) => { const s = icon('stop'); s.firstChild.setAttribute('d', d); return s; };
const NARROW = 'M7 4.5v11M13 4.5v11M2 10h2.500M3 8.500L4.500 10 3 11.500M18 10h-2.500M17 8.500L15.500 10l1.500 1.500';
const WIDE = 'M4 4.500v11M16 4.500v11M7 10h6M8.500 8L6.500 10l2 2M11.500 8l2 2-2 2';

function stepper(key, name, less, more, show) {
  const [min, max, by] = LIMITS[key];
  const out = h('output', { 'aria-live': 'polite' });
  const b = (label, way, face) => h('button.tool', { title: label, 'aria-label': label, onclick: () => save({ [key]: Math.min(max, Math.max(min, settings[key] + way * by)) }) }, face);
  const [a, z] = [b(less[0], -1, less[1]), b(more[0], 1, more[1])];
  controls.push(() => { out.textContent = show(settings[key]); a.disabled = settings[key] <= min; z.disabled = settings[key] >= max; });
  return h('div.set', { role: 'group', 'aria-label': name }, h('span.name', name), a, out, z);
}
function choice(key, name, kinds) {
  const all = kinds.map(([v, label, face]) => { const b = h('button.kind', { title: label, 'aria-label': label, onclick: () => save({ [key]: v }) }, face); b.dataset.v = v; return b; });
  controls.push(() => { for (const b of all) b.setAttribute('aria-pressed', b.dataset.v === settings[key]); });
  return h('div.set', { role: 'group', 'aria-label': name }, h('span.name', name), all);
}
const leave = () => tell('read.leave');
let lastY = 0;
function toolbar() {
  const sets = h('div.sets', { id: 'sets' },
    stepper('read_size', 'Text size', ['Smaller text', h('span.a1', 'A')], ['Larger text', h('span.a2', 'A')], (n) => n),
    stepper('read_width', 'Line length', ['Shorter lines', glyph(NARROW)], ['Longer lines', glyph(WIDE)], (n) => n),
    choice('read_font', 'Letters', [['serif', 'Letters with serifs', h('span.serif', 'Aa')], ['sans', 'Letters without serifs', h('span.sans', 'Aa')]]),
    choice('read_paper', 'Paper', [['page', 'Paper like the browser', h('i.paper.page')], ['light', 'Light paper', h('i.paper.light')], ['sepia', 'Sepia paper', h('i.paper.sepia')], ['dark', 'Dark paper', h('i.paper.dark')]]));
  const more = h('button.tool.more-sets', { title: 'Text and paper', 'aria-label': 'Text and paper', 'aria-expanded': 'false', 'aria-controls': 'sets', onclick: () => open(!bar.classList.contains('open')) }, h('span.a2', 'Aa'));
  const bar = h('header.bar-top', h('button.back', { onclick: leave }, icon('back'), h('span', 'Show the original page')), sets, more);
  const open = (v) => { bar.classList.toggle('open', v); more.setAttribute('aria-expanded', v); };
  document.addEventListener('pointerdown', (e) => { if (!bar.contains(e.target)) open(false); });
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && bar.classList.contains('open')) { open(false); more.focus(); } });
  // Out of the way while reading on, back as soon as one goes up.
  addEventListener('scroll', () => {
    if (Math.abs(scrollY - lastY) < 8) return;
    bar.classList.toggle('away', scrollY > lastY && scrollY > 160 && !bar.classList.contains('open'));
    lastY = scrollY;
  }, { passive: true });
  return bar;
}

// ---- the page

const when = (s) => {
  const day = /^(\d{4})-(\d\d)-(\d\d)$/.exec(s);
  const d = day ? new Date(+day[1], day[2] - 1, +day[3]) : new Date(s || NaN);
  return Number.isNaN(d.getTime()) ? null : h('time', { dateTime: s }, d.toLocaleDateString([], { day: 'numeric', month: 'long', year: 'numeric' }));
};
function draw(a, url) {
  // As anything but text they could change how this page looks: the website decides what is in them.
  for (const k of ['title', 'byline', 'site', 'date', 'lang']) if (typeof a[k] !== 'string') a[k] = '';
  const parts = blocks(a.blocks || []);
  const lang = /^[a-z]{2,3}(-[a-z\d]{2,8})*$/i.test(a.lang) ? a.lang : undefined;
  const minutes = Math.max(1, Math.round(a.words / 230) || 1);
  const facts = [a.byline && h('span.by', a.byline), when(a.date), h('span', `${minutes} min read`)].filter(Boolean);
  document.title = a.title || a.site || 'Reading view';
  sample = (a.blocks || []).filter((b) => b.t === 'p').map((b) => plain(b.text)).join(' ').slice(0, 1200);
  const page = h('article', { lang, dir: a.dir === 'rtl' ? 'rtl' : 'ltr' },
    h('header', a.site && h('p.site', a.site), a.title && h('h1', a.title), h('p.facts', { lang: 'en', dir: 'auto' }, facts)),
    h('div.text', parts),
    h('footer', { 'aria-hidden': 'true' }, h('i.end'), web(url) && h('p.from', url)));
  app.replaceChildren(toolbar(), h('main', page));
  dress();
  play(page, RISE, 200);
}
function nothing() {
  document.title = 'Reading view';
  app.replaceChildren(h('main.nothing', h('i.end'), h('h1', 'There is no article on this page'), h('p', 'The reading view is for pages that are mostly text, such as a news story or an essay.'), h('button.btn.main', { onclick: leave }, 'Open the original page')));
  dress();
}

const { article, url, settings: own } = await call('read.get');
take(own);
root.classList.add('still'); // the first colours are simply there
if (article?.blocks?.length) draw(article, url || article.url); else nothing();
setTimeout(() => root.classList.remove('still'), 60);
listen(async (m) => {
  if (m.type !== 'changed' || m.what !== 'settings' || Date.now() - saved < 1000) return;
  take((await call('read.get')).settings);
  keep(dress);
});

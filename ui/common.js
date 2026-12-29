// Shared by every browser page: messages to Rust, DOM building, icons, formatting.
// Titles and addresses come from websites, so text is only ever set as text, never as HTML.

import { newPace } from '/motion.js';

const port = window.chrome.webview;
const waiting = new Map();
const listeners = [];
let seq = 0;

export const tell = (cmd, args = {}) => port.postMessage({ cmd, args });
export const call = (cmd, args = {}) => new Promise((done) => {
  waiting.set(++seq, done);
  port.postMessage({ cmd, args, id: seq });
});
export const listen = (f) => listeners.push(f);
port.addEventListener('message', ({ data: m }) => {
  if (m.re) {
    waiting.get(m.re)?.(m.data);
    waiting.delete(m.re);
  } else {
    if (m.type === 'look') { live.replaceSync(m.css); newPace(); }
    for (const f of listeners) f(m);
  }
});
// Changes to the look arrive as a whole style sheet and apply in one go.
const live = new CSSStyleSheet();
document.adoptedStyleSheets = [live];

export const $ = (s, root = document) => root.querySelector(s);

let shortcuts = {};
/** The main key of a command as the user has it, written out, or nothing. */
export const keyOf = (cmd) => nameKey(shortcuts[cmd]);
const KEY_SIGNS = { Plus: '+', Minus: '-', Comma: ',', Period: '.', NumPlus: 'Num +', NumMinus: 'Num -', NumTimes: 'Num *', NumDivide: 'Num /', PageUp: 'Page Up', PageDown: 'Page Down', Key1: ';', Key2: '/', Key3: '`', Key4: '[', Key5: '\\', Key6: ']', Key7: '\'' };
export const nameKey = (k) => k?.split('+').map((p) => KEY_SIGNS[p] || p).join('+');
listeners.push((m) => { if (m.type === 'keys') shortcuts = m.map; });

/** h('button.btn', {onclick, title}, 'text', node, …) */
/** Foreign HTML may only ever be taken apart by DOMParser, which runs none of it. The pages refuse all other ways in. */
const policy = window.trustedTypes?.createPolicy('oxide', { createHTML: (text) => text });
export const inert = (html) => policy?.createHTML(html) ?? html;

export function h(spec, props, ...kids) {
  if (props instanceof Node || typeof props !== 'object' || props === null || Array.isArray(props)) {
    kids.unshift(props);
    props = {};
  }
  const [tag, ...cls] = spec.split('.');
  const e = document.createElement(tag || 'div');
  if (cls.length) e.className = cls.join(' ');
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === null || v === false) continue;
    if (/html|srcdoc/i.test(k)) throw new Error(`${k} is not text`);
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k in e && k !== 'list' && k !== 'role') e[k] = v;
    else e.setAttribute(k, v === true ? '' : v);
  }
  e.append(...kids.flat(9).filter((k) => k !== null && k !== undefined && k !== false));
  return e;
}

const ICONS = {
  back: 'M11.5 5 6.5 10l5 5M7 10h8',
  forward: 'M8.5 5l5 5-5 5M13 10H5',
  reload: 'M15.5 10a5.5 5.5 0 1 1-1.7-4M14.5 3v3.4h-3.4',
  stop: 'M5.5 5.5l9 9M14.5 5.5l-9 9',
  close: 'M6 6l8 8M14 6l-8 8',
  plus: 'M10 4.5v11M4.5 10h11',
  minus: 'M4.5 10h11',
  star: 'M10 3.4l2 4.2 4.6.6-3.4 3.2.9 4.6L10 13.7 5.900 16l.9-4.600L3.400 8.200 8 7.600z',
  shield: 'M10 3l5.500 2v4.500c0 3.500-2.300 6-5.500 7.500-3.200-1.500-5.500-4-5.500-7.500V5z',
  puzzle: 'M8 4.500a1.500 1.500 0 0 1 3 0V6h3.500v3.500H13a1.500 1.500 0 0 0 0 3h1.500V16H11v-1.500a1.500 1.500 0 0 0-3 0V16H4.500V6H8z',
  download: 'M10 3.500v9M6.500 9.500L10 13l3.500-3.500M4.500 16h11',
  menu: 'M4.500 6h11M4.500 10h11M4.500 14h11',
  lock: 'M5.500 9h9v7h-9zM7.500 9V6.500a2.500 2.500 0 0 1 5 0V9',
  warn: 'M10 4l7 12H3zM10 8.500v3.500M10 14v.1',
  globe: 'M10 3.500a6.500 6.500 0 1 0 0 13 6.500 6.500 0 0 0 0-13zM3.500 10h13M10 3.500c2.400 2 2.400 11 0 13M10 3.500c-2.400 2-2.400 11 0 13',
  search: 'M9 4a5 5 0 1 0 0 10A5 5 0 0 0 9 4zM12.700 12.700L16.500 16.500',
  history: 'M10 3.500a6.500 6.500 0 1 0 0 13 6.500 6.500 0 0 0 0-13zM10 6.500V10l2.500 1.500',
  gear: 'M4 6h7M15 6h1M4 14h1M9 14h7M13 4.500v3M7 12.500v3',
  folder: 'M3.500 5.500h4.500l1.500 2h7v8h-13z',
  sound: 'M4 8v4h2.500L10 15V5L6.500 8zM12.500 7.500a3.500 3.500 0 0 1 0 5M14.500 5.500a6.500 6.500 0 0 1 0 9',
  mute: 'M4 8v4h2.500L10 15V5L6.500 8zM13 8l4 4M17 8l-4 4',
  pin: 'M7.500 3.500h5l-.5 5 2.500 3h-9l2.500-3zM10 11.500V17',
  window: 'M3.500 4.500h13v11h-13zM3.500 7.500h13',
  mask: 'M3 8.500c2-1.500 5-1.500 7 0 2-1.500 5-1.500 7 0 0 4-2 5.500-4 5.500-1.500 0-2-1.500-3-1.500S8.500 14 7 14c-2 0-4-1.500-4-5.500z',
  print: 'M6 7.500v-4h8v4M6 13.500H3.500v-6h13v6H14M6 11.500h8v5H6z',
  full: 'M4 8V4h4M12 4h4v4M16 12v4h-4M8 16H4v-4',
  code: 'M7 6l-4 4 4 4M13 6l4 4-4 4',
  more: 'M7.500 5l5 5-5 5',
  copy: 'M7 7h9v9H7zM13 7V4H4v9h3',
  pause: 'M7.500 5v10M12.500 5v10',
  play: 'M7 4.500l8 5.500-8 5.500z',
  trash: 'M4.500 6h11M8 6V4h4v2M6 6l.700 10h6.600L14 6',
  check: 'M4.500 10.500l3.500 3.500 7.500-8',
  wmin: 'M5 10h10',
  wmax: 'M5.500 5.500h9v9h-9z',
  home: 'M3.500 9.500L10 4l6.500 5.500M5.500 8.500V16h9V8.500M8.500 16v-4h3v4',
  down: 'M6 8l4 4 4-4',
  up: 'M6 12l4-4 4 4',
  edit: 'M4 16l.700-3.200L13 4.500l2.500 2.500-8.300 8.300zM11.500 6l2.500 2.500',
  cut: 'M6 13.500a1.800 1.800 0 1 0 0 .1M14 13.500a1.800 1.800 0 1 0 0 .1M7 12.500L13.500 4M13 12.500L6.500 4',
  paste: 'M7 5H5v11.500h10V5h-2M7.500 3.500h5v3h-5z',
  link: 'M8.500 11.500l3-3M9 6.500l1.500-1.500a3 3 0 0 1 4.300 4.300L13.200 11M11 13.500L9.500 15a3 3 0 0 1-4.300-4.300L6.800 9',
  image: 'M3.500 4.500h13v11h-13zM3.500 13l3.500-3.500 3 3 2-2 4.500 4M12.500 7.500v.1',
  camera: 'M3.500 6.500H7l1-2h4l1 2h3.500v9h-13zM10 8.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5z',
  save: 'M4 4h9.500L16 6.500V16H4zM7 4v4h5.500V4M7 16v-5h6v5',
  cookie: 'M10 3a7 7 0 1 0 7 7 2.800 2.800 0 0 1-3.300-3.300A2.800 2.800 0 0 1 10 3zM7.500 8.200v.1M8.200 12.700v.1M12.300 12.300v.1',
  moon: 'M15.500 11.700A6 6 0 0 1 8.300 4.500a6 6 0 1 0 7.200 7.200z',
  pip: 'M3.500 4.500h13v11h-13zM10 10.500h4.500v3H10z',
  chart: 'M4 16.500V10M8 16.500V4M12 16.500v-9M16 16.500v-4',
  zap: 'M4 10s2.200-4 6-4 6 4 6 4-2.200 4-6 4-6-4-6-4zM4.500 15.500l11-11',
  brush: 'M15.500 4.500L9 11M9 11c-2.500-.5-4 1-4 4-1 0-1.500 0-1.500 0 1.500 1.500 6.500 2 7-1.500.200-1.200-.500-2.200-1.500-2.500z',
  bell: 'M5.500 13.500V9a4.500 4.500 0 0 1 9 0v4.500l1 1h-11zM8.500 16.500h3',
  mic: 'M10 3.500a2 2 0 0 0-2 2V9a2 2 0 0 0 4 0V5.500a2 2 0 0 0-2-2zM5.500 9a4.500 4.500 0 0 0 9 0M10 13.500v3',
  place: 'M10 17s5-4.600 5-8.500a5 5 0 0 0-10 0C5 12.400 10 17 10 17zM10 6.800a1.700 1.700 0 1 0 0 3.400 1.700 1.700 0 0 0 0-3.400z',
  tabs: 'M3.500 7.500h9v8h-9zM6 7.500v-3h10.500v8h-4',
  grip: 'M7.500 6v.1M12.500 6v.1M7.500 10v.1M12.500 10v.1M7.500 14v.1M12.500 14v.1',
  layers: 'M10 3.500l7 3.500-7 3.500L3 7zM3.500 10.250L10 13.500l6.500-3.250M3.500 13.500l6.500 3.250 6.500-3.250',
  split: 'M3.500 4.500h13v11h-13zM10 4.500v11',
  side: 'M3.500 4.500h13v11h-13zM8 4.500v11',
  book: 'M10 6c-2-1.300-4.500-1.500-6.500-1v10c2-.500 4.500-.300 6.500 1 2-1.300 4.500-1.500 6.500-1V5c-2-.500-4.500-.300-6.500 1zM10 6v10',
  group: 'M4 5.500h5v4H4zM11 5.500h5v4h-5zM4 11.500h5v4H4zM11 11.500h5v4h-5z',
  cookie: 'M10 3.500a6.500 6.500 0 1 0 6.500 6.500 2.500 2.500 0 0 1-3-3 2.500 2.500 0 0 1-3.500-3.500zM8 8.500v.1M7.500 12v.1M11.500 12.500v.1',
  keys: 'M3 6h14v8.500H3zM5.500 8.500v.1M8.500 8.500v.1M11.500 8.500v.1M14.500 8.500v.1M7 12h6',
  wrest: 'M5 7.500h7.500V15H5zM7.500 7.500V5H15v7.500h-2.500',
};
export function icon(name) {
  const NS = 'http://www.w3.org/2000/svg';
  const s = document.createElementNS(NS, 'svg');
  s.setAttribute('viewBox', '0 0 20 20');
  s.setAttribute('class', 'i');
  s.setAttribute('aria-hidden', 'true');
  const p = document.createElementNS(NS, 'path');
  p.setAttribute('d', ICONS[name] || ICONS.globe);
  s.append(p);
  return s;
}

const OWN = { newtab: 'search', settings: 'gear', history: 'history', bookmarks: 'star', downloads: 'download', extensions: 'puzzle', crash: 'warn', reader: 'book' };
/** A site's icon, falling back to a globe. Icons are served locally, so showing one contacts nobody. */
export function favicon(key, url = '') {
  const own = url.startsWith('oxide://') && OWN[url.slice(8).split(/[/?#]/)[0]];
  if (own || !key) return h('span.fav', icon(own || 'globe'));
  const img = h('img', { alt: '', src: '/icon/' + encodeURIComponent(key) });
  img.draggable = false; // the tab it is on can be dragged
  img.addEventListener('error', () => img.replaceWith(icon('globe')));
  return h('span.fav', img);
}
export function extIcon(id) {
  const img = h('img', { alt: '', src: '/ext/' + id });
  img.addEventListener('error', () => img.replaceWith(icon('puzzle')));
  return h('span.fav', img);
}

// Blanks, invisible characters, and strokes that look like the one after the host.
const TRICKY = /[\p{Z}\p{C}\p{Default_Ignorable_Code_Point}\u2044\u2215\u2800\u29f8\uff0f]/u;
/** An address in the parts people read: what comes before the host, the host, and the rest. */
export const parts = (url) => {
  let [, scheme = '', host = '', rest = ''] = /^([a-z][a-z0-9+.-]*:\/\/)([^/?#]*)(.*)$/is.exec(url) || [];
  if (!scheme) return ['', '', url];
  host = host.replace(/^.*@/s, ''); // a user name can be written to look like another site
  try { const plain = decodeURI(rest); if (!TRICKY.test(plain)) rest = plain; } catch { /* keep the raw form */ }
  return [scheme === 'https://' ? '' : scheme, host, rest === '/' ? '' : rest];
};
export const pretty = (url) => parts(url).join('');
export function size(n) {
  if (!n || n < 0) return '';
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  const i = Math.min(u.length - 1, Math.floor(Math.log(n) / Math.log(1024)));
  return (n / 1024 ** i).toFixed(i && n / 1024 ** i < 100 ? 1 : 0) + ' ' + u[i];
}
export const count = (n, one, many = one + 's') => `${n.toLocaleString()} ${n === 1 ? one : many}`;

const left = (d) => {
  const s = d.speed > 0 && d.size > 0 ? (d.size - d.got) / d.speed : 0;
  return !s || s > 86400 ? '' : s < 60 ? `, ${Math.ceil(s)} s left` : s < 3600 ? `, ${Math.round(s / 60)} min left` : `, ${Math.floor(s / 3600)} h ${Math.round(s % 3600 / 60)} min left`;
};
const from = (u) => { try { return new URL(u.replace(/^blob:/, '')).hostname; } catch { return ''; } };
const progress = (d) => ({
  active: (d.size > 0 ? `${size(d.got) || '0 B'} of ${size(d.size)}` : size(d.got) || 'Starting…') + (d.speed > 0 ? ` · ${size(d.speed)}/s${left(d)}` : ''),
  paused: `Paused at ${size(d.got) || '0 B'}`,
  scanning: 'Checking for viruses…',
  done: d.missing ? (d.scan.startsWith('unknown') ? 'File was gone before it could be checked for viruses' : 'File was moved or deleted')
    : [size(d.got), from(d.url), d.scan === 'clean' ? 'No virus found' : d.scan.startsWith('unknown') ? 'Not checked for viruses' : ''].filter(Boolean).join(' · '),
  infected: `Virus found${/^virus:./.test(d.scan) ? `: ${d.scan.slice(6)}` : ''}. ${d.left ? 'Do not open this file' : 'The file was removed'}`,
  blocked: 'Blocked: Windows does not consider this file safe',
  failed: 'Failed',
  canceled: 'Canceled',
})[d.state];
/** What a download row is built from; anything else about it can change in place. */
export const downloadSign = (d) => `${d.state}${d.missing ? ' missing' : ''}${d.name}`;
export function updateDownload(el, d) {
  $('.dl-text', el).textContent = progress(d);
  const bar = $('.bar', el);
  if (!bar) return;
  bar.classList.toggle('unsure', d.state === 'scanning' || d.state === 'active' && !(d.size > 0));
  bar.style.setProperty('--p', d.size > 0 ? d.got / d.size : 0);
  if (d.size > 0) bar.setAttribute('aria-valuenow', Math.round(d.got / d.size * 100));
}

/** One row in the downloads menu and page. */
/** A long name is shortened in the middle: its ending says what kind of file it is. */
const split = (name) => {
  const at = name.lastIndexOf('.');
  const end = at > 0 ? name.slice(at) : '';
  return [h('span.cut', end ? name.slice(0, at) : name), end && h('span', { style: 'flex:none' }, end.length > 13 ? `…${end.slice(-12)}` : end)];
};
export function downloadRow(d) {
  const act = (what) => () => tell('downloads.act', { id: d.id, what });
  const b = (name, what, label) => h('button.tool', { title: label, 'aria-label': `${label}: ${d.name}`, onclick: act(what) }, icon(name));
  const usable = d.state === 'done' && !d.missing;
  const el = h('div.dl', { 'data-id': d.id, 'data-state': d.state },
    ['infected', 'blocked'].includes(d.state) && h('span.dl-bad', icon('warn')),
    h('div.dl-main',
      usable ? h('button.dl-name', { title: `Open ${d.name}`, 'aria-label': `Open ${d.name}`, onclick: act('open') }, ...split(d.name)) : h('div.dl-name', { title: d.name }, ...split(d.name)),
      h('div.muted.cut.dl-text'),
      ['active', 'paused', 'scanning'].includes(d.state) && h('i.bar', { role: 'progressbar', 'aria-label': 'Progress' })),
    d.state === 'active' && b('pause', 'pause', 'Pause'),
    d.state === 'paused' && b('play', 'resume', 'Resume'),
    (d.state === 'active' || d.state === 'paused') && b('close', 'cancel', 'Cancel'),
    d.again && b('reload', 'retry', 'Try again'),
    usable && b('folder', 'show', 'Show in folder'),
    ['done', 'failed', 'canceled', 'infected', 'blocked'].includes(d.state) && b('close', 'forget', 'Remove from list'));
  updateDownload(el, d);
  return el;
}

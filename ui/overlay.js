import { $, call, count, downloadRow, downloadSign, extIcon, favicon, h, icon, keyOf, listen, pretty, tell, updateDownload } from '/common.js';
import { FADE, keyed, play, rate } from '/motion.js';

const card = $('#card');
const root = $('#root');
let kind = '';
let data = {};
let width = 0;

const hide = (focusPage = false) => tell('overlay.hide', { focusPage });
const cmd = (name) => tell('cmd', { name });
/** Opens another menu in the place of this one. */
const turn = (kind, extra) => tell('menu', { kind, again: true, ...extra });
/** One line of a menu. `act` may be a command, which brings its shortcut along. */
const row = (ic, text, act, key = typeof act === 'string' ? keyOf(act) : undefined) => h('button.row', { role: 'menuitem', onclick: typeof act === 'string' ? () => cmd(act) : act }, ic && (typeof ic === 'string' ? icon(ic) : ic), h('span.cut', text), key && h('span.k', key));

/** Colors to choose from. `pick` hears of the choice. */
const dotsFor = (colors, now, pick) => {
  const dots = h('div.dots', { role: 'radiogroup', 'aria-label': 'Color' }, colors.map((c) => h('button.dot', { role: 'radio', 'data-color': c, title: c[0].toUpperCase() + c.slice(1), 'aria-label': c, 'aria-checked': c === now, onclick: () => { pick(c); for (const x of dots.children) x.setAttribute('aria-checked', x.dataset.color === c); } })));
  return dots;
};
const spaceDot = (s) => h('i.dot.sq', { 'data-color': s.color });

const VIEWS = {
  menu: [290, (d) => h('div.list', { role: 'menu' },
    row('plus', 'New tab', 'tab.new'),
    row('window', 'New window', 'win.new'),
    row('mask', 'New private window', 'win.private'),
    d.spaces && row('layers', 'Spaces', () => turn('spaces'), icon('more')),
    row('history', 'Recently closed', () => turn('closed'), icon('more')),
    h('hr'),
    h('div.zoom', h('span', 'Zoom'),
      h('button.tool', { 'aria-label': 'Zoom out', onclick: () => cmd('zoom.out') }, icon('minus')),
      h('output', `${d.zoom}%`),
      h('button.tool', { 'aria-label': 'Zoom in', onclick: () => cmd('zoom.in') }, icon('plus')),
      h('button.tool', { 'aria-label': 'Full screen', title: `Full screen${keyOf('win.fullscreen') ? ` (${keyOf('win.fullscreen')})` : ''}`, onclick: () => cmd('win.fullscreen') }, icon('full'))),
    h('hr'),
    row('star', 'Bookmarks', 'open.bookmarks'),
    row('history', 'History', 'open.history'),
    row('download', 'Downloads', 'open.downloads'),
    row('puzzle', 'Extensions', 'open.extensions'),
    row('side', 'View', () => turn('view'), icon('more')),
    h('hr'),
    row('search', 'Find in page', 'page.find'),
    d.readable && row('book', d.reading ? 'Show the original page' : 'Reading view', 'page.read'),
    d.web && row('camera', 'Take a screenshot', () => turn('shot'), icon('more')),
    d.video && row('pip', 'Pop out video', 'page.pip'),
    row('print', 'Print', 'page.print'),
    d.web && row('save', 'Save page', 'page.save'),
    row('code', 'Tools', () => turn('tools'), icon('more')),
    h('hr'),
    row('gear', 'Settings', 'open.settings'))],

  view: [290, (d) => h('div.list', { role: 'menu' },
    row('back', 'Back to the menu', () => turn('menu')),
    h('hr'),
    row(d.split ? 'check' : 'split', 'Split view', 'split.toggle'),
    d.split && row('reload', 'Swap sides', 'split.swap'),
    row(d.side ? 'check' : 'side', 'Tabs at the side', 'tabs.side'),
    row(d.bar ? 'check' : 'menu', 'Show bookmarks bar', 'bookmark.bar'))],

  group: [250, (d) => {
    const g = d.group;
    const name = h('input.input', { value: g.name, placeholder: 'Name this group', 'aria-label': 'Name of the group', maxLength: 40, spellcheck: false });
    name.oninput = () => tell('group.edit', { id: g.id, name: name.value });
    name.onkeydown = (e) => { if (e.key === 'Enter') hide(true); };
    setTimeout(() => name.select(), 30);
    const act = (what, extra) => () => { tell(what, { id: g.id, ...extra }); hide(); };
    const dots = dotsFor(d.colors, g.color, (color) => tell('group.edit', { id: g.id, color }));
    return h('div', h('div.find', name), dots, h('div.list', { role: 'menu' },
      row('plus', 'New tab in this group', act('group.add')),
      row(g.shut ? 'down' : 'up', g.shut ? 'Unfold' : 'Fold up', act('group.edit', { shut: !g.shut })),
      row('group', 'Take the group apart', act('group.end')),
      row('close', `Close ${count(d.count, 'tab')}`, act('group.end', { close: true }))));
  }],

  spaces: [270, (d) => h('div.list', { role: 'menu' },
    d.spaces.map((s) => h('button.row', { role: 'menuitemradio', 'aria-checked': s.here, className: `row${s.here ? ' sel' : ''}`, onclick: () => tell('space.go', { id: s.id }) },
      spaceDot(s), h('span.cut', s.name), h('span.k', s.audible && icon('sound'), s.tabs ? count(s.tabs, 'tab') : ''))),
    h('hr'),
    row('plus', 'New space', () => tell('space.new')),
    row('edit', d.spaces.length > 1 ? 'Edit this space' : 'Name this space', () => turn('space', { id: d.spaces.find((s) => s.here).id })))],

  space: [290, (d) => {
    const s = d.space;
    const name = h('input.input', { value: s.name, placeholder: 'Name this space', 'aria-label': 'Name of the space', maxLength: 40, spellcheck: false });
    name.oninput = () => tell('space.edit', { id: s.id, name: name.value.trim() || s.name }); // an empty field changes nothing
    name.onkeydown = (e) => { if (e.key === 'Enter') { if (d.fresh) cmd('focus.address'); else hide(true); } };
    setTimeout(() => name.select(), 30);
    return h('div', h('div.find', name), dotsFor(d.colors, s.color, (color) => tell('space.edit', { id: s.id, color })),
      h('p.muted.hint', d.first ? 'This is the space that was always there. Its sign-ins are the ones you had before.' : 'It has its own sign-ins, saved passwords, site permissions and extension data. Bookmarks, history and settings are the same in all spaces.'),
      !d.first && h('div.list', { role: 'menu' }, h('hr'), row('trash', 'Delete this space', () => turn('endspace', { id: s.id }), icon('more'))));
  }],

  endspace: [340, (d) => h('div.pad', h('h1', `Delete ${d.space.name}?`),
    h('p', `${d.tabs ? `${d.tabs === 1 ? 'Its tab is' : `Its ${d.tabs} tabs are`} closed. ` : ''}${d.downloads ? `${count(d.downloads, 'unfinished download')} will be cancelled. ` : ''}Its sign-ins, saved passwords and everything websites have stored in it are deleted.`),
    h('p.bad', 'This cannot be undone.'),
    h('div.act', h('button.btn', { onclick: () => hide(true) }, 'Keep it'), h('button.btn.danger', { onclick: calmly(() => tell('space.delete', { id: d.space.id })) }, 'Delete')))],

  tospace: [250, (d) => h('div.list', { role: 'menu' },
    row('back', 'Back', () => turn('tab', { id: d.id })),
    h('hr'),
    d.spaces.filter((s) => !s.here).map((s) => row(spaceDot(s), s.name, () => { tell('tab.space', { id: d.id, to: s.id }); hide(); })),
    h('p.muted.hint', 'The page loads again there, with the sign-ins of that space.'))],

  togroup: [240, (d) => h('div.list', { role: 'menu' },
    row('back', 'Back', () => turn('tab', { id: d.id })),
    h('hr'),
    row('plus', 'New group', () => tell('tab.group', { id: d.id, to: 0 })),
    d.groups.map((g) => row(h('i.dot', { 'data-color': g.color }), g.name || count(g.count, 'tab'), () => { tell('tab.group', { id: d.id, to: g.id }); hide(); })))],

  tools: [260, () => h('div.list', { role: 'menu' },
    row('back', 'Back to the menu', () => turn('menu')),
    h('hr'),
    row('code', 'Developer tools', 'page.devtools'),
    row('chart', 'Task manager', 'page.tasks'))],

  shot: [260, () => h('div.list', { role: 'menu' },
    row('back', 'Back to the menu', () => turn('menu')),
    h('hr'),
    row('camera', 'What is on screen', 'page.shot'),
    row('image', 'The whole page', 'page.shotfull'))],

  closed: [340, (d) => h('div.list', { role: 'menu' },
    row('back', 'Back to the menu', () => turn('menu')),
    h('hr'),
    h('div.scroll', d.items.length ? d.items.map((c) => row(c.tabs ? 'window' : favicon(c.host, c.url), c.tabs ? `Window with ${count(c.tabs, 'tab')}` : c.title || pretty(c.url), () => tell('closed.open', { at: c.at }))) : h('div.none', 'Tabs you close appear here.')),
    d.items.length > 0 && h('hr'),
    d.items.length > 0 && row('trash', 'Forget this list', () => { tell('closed.clear'); hide(); }))],

  trail: [320, (d) => h('div.list', { role: 'menu' }, d.items.length ? d.items.map((x) => row(favicon(x.host, x.url), x.title || pretty(x.url), () => tell('trail.go', { id: x.id }))) : h('div.none', 'No pages here.'))],

  tabs: [400, (d) => {
    const q = h('input.input', { type: 'text', placeholder: 'Find an open tab', 'aria-label': 'Find an open tab', spellcheck: false });
    const list = h('div.scroll');
    let shown = [];
    const paint = () => {
      const words = q.value.toLowerCase().split(/\s+/).filter(Boolean);
      shown = d.items.filter((t) => words.every((w) => `${t.title} ${t.url}`.toLowerCase().includes(w)));
      list.replaceChildren(...shown.map((t, i) => h('div.tabrow',
        h('button.row', { className: `row${i === 0 ? ' sel' : ''}`, onclick: () => tell('tab.pick', { id: t.id }) }, favicon(t.icon, t.url), h('span.cut', t.title || pretty(t.url) || 'New tab'), t.audible && icon('sound'), (t.other || t.space) && h('span.k', t.space && [spaceDot(t.space), h('span.cut', t.space.name)], t.other && !t.space && 'Other window')),
        h('button.tool', { 'aria-label': `Close ${t.title}`, title: 'Close tab', onclick: () => { d.items = d.items.filter((x) => x !== t); paint(); tell('tab.shut', { id: t.id }); } }, icon('close')))));
      if (!shown.length) list.append(h('div.none', 'No open tab matches.'));
    };
    q.oninput = paint;
    q.onkeydown = (e) => { if (e.key === 'Enter' && shown[0]) tell('tab.pick', { id: shown[0].id }); };
    paint();
    setTimeout(() => q.focus(), 30);
    return h('div', h('div.find', q), h('div.list', list));
  }],

  edit: [230, (d) => {
    const act = (what) => () => tell('edit.do', { what });
    const it = (ic, text, what, off, key) => { const r = row(ic, text, act(what), key); r.disabled = off; return r; };
    return h('div.list', { role: 'menu' },
      it('cut', 'Cut', 'cut', !d.selected, 'Ctrl+X'),
      it('copy', 'Copy', 'copy', !d.selected, 'Ctrl+C'),
      it('paste', 'Paste', 'paste', !d.clip, 'Ctrl+V'),
      d.clip && it('forward', d.isUrl ? 'Paste and go' : 'Paste and search', 'go'),
      h('hr'),
      d.clean && row('link', 'Copy clean link', () => { tell('clip.write', { text: d.clean }); hide(); }),
      it(null, 'Select all', 'all', d.empty, 'Ctrl+A'));
  }],

  mark: [230, (d) => h('div.list', { role: 'menu' },
    row('plus', 'Open in new tab', () => tell('open', { url: d.mark.url, where: 'back' })),
    row('mask', 'Open in private window', () => tell('open.private', { url: d.mark.url })),
    row('copy', 'Copy address', () => { tell('clip.write', { text: d.mark.url }); hide(); }),
    h('hr'),
    row('edit', 'Edit', () => turn('markedit', { id: d.mark.id })),
    row('trash', 'Delete', () => { tell('bookmark.remove', { id: d.mark.id }); hide(); }))],

  page: [270, (d) => {
    const own = (what, extra) => () => tell('page.do', { what, ...extra });
    const engine = (name) => { const x = d.engine.find((i) => i.name === name); return x?.enabled ? () => tell('page.do', { what: 'engine', id: x.id }) : null; };
    const via = (ic, text, name, key) => engine(name) && row(ic, text, engine(name), key);
    const parts = [];
    if (d.link) parts.push([
      row('plus', 'Open link in new tab', own('tab', { url: d.link })),
      row('window', 'Open link in new window', own('window', { url: d.link })),
      !priv && row('mask', 'Open link in private window', own('private', { url: d.link })),
      row('split', 'Open link beside this page', own('beside', { url: d.link })),
      row('link', 'Copy link', own('copy', { text: d.link })),
      via('download', 'Save link as…', 'saveLinkAs')]);
    if (d.image) parts.push([
      row('image', 'Open image in new tab', own('tab', { url: d.image })),
      via('save', 'Save image as…', 'saveImageAs'),
      via('copy', 'Copy image', 'copyImage'),
      row('link', 'Copy image address', own('copy', { text: d.image }))]);
    if (d.video) parts.push([
      row('pip', 'Pop out video', own('pip')),
      via('save', 'Save as…', 'saveMediaAs')]);
    if (d.text) parts.push([
      via('copy', 'Copy', 'copy', 'Ctrl+C') || row('copy', 'Copy', own('copy', { text: d.text })),
      row('search', `Search ${d.search} for “${d.text.length > 24 ? `${d.text.slice(0, 24).trim()}…` : d.text}”`, own('search', { text: d.text }))]);
    const tool = (ic, label, act, off) => h('button.tool', { title: label, 'aria-label': label, disabled: off, onclick: act }, icon(ic));
    const top = h('div.tools', tool('back', 'Back', own('cmd', { name: 'nav.back' }), !d.back), tool('forward', 'Forward', own('cmd', { name: 'nav.forward' }), !d.forward),
      tool('reload', 'Reload', own('cmd', { name: 'nav.reload' })), tool('star', d.marked ? 'Edit bookmark' : 'Bookmark this page', own('cmd', { name: 'bookmark.toggle' })), tool('print', 'Print', own('cmd', { name: 'page.print' })));
    if (!parts.length) parts.push([row('camera', 'Take a screenshot', own('cmd', { name: 'page.shot' })), row('image', 'Screenshot of the whole page', own('cmd', { name: 'page.shotfull' })), row('save', 'Save page', own('cmd', { name: 'page.save' }))]);
    const more = d.engine.filter((i) => i.extra && i.enabled);
    if (more.length) parts.push(more.map((i) => row(null, i.label, () => tell('page.do', { what: 'engine', id: i.id }))));
    parts.push([d.web && row('zap', 'Hide this element', own('zap')), via('code', 'Inspect', 'inspectElement')]);
    return h('div.list', { role: 'menu' }, top, parts.map((p) => p.filter(Boolean)).filter((p) => p.length).map((p) => [h('hr'), p]));
  }],

  zap: [330, (d) => h('div.pad',
    h('h1', 'Hide this for good?'),
    d.found ? h('p.muted', priv ? 'The outlined part disappears until you reload the page. Private windows remember nothing.' : 'The outlined part disappears on this site, now and next time. Undo it in the shield menu.') : h('p.muted', 'Nothing here can be hidden on its own.'),
    d.found && h('div.line', h('button.btn', { disabled: !d.more, onclick: () => tell('zap.size', { by: 1 }) }, 'Bigger'), h('button.btn', { disabled: !d.less, onclick: () => tell('zap.size', { by: -1 }) }, 'Smaller')),
    h('div.act', h('button.btn', { onclick: () => hide(true) }, 'Cancel'), d.found && h('button.btn.main', { onclick: () => tell('zap.hide') }, 'Hide')))],

  tab: [240, (d) => {
    const t = (c, extra) => () => { tell(c, { id: d.id, ...extra }); hide(); };
    return h('div.list', { role: 'menu' },
      row('reload', 'Reload', t('tab.reload')),
      row('copy', 'Duplicate', t('tab.duplicate')),
      row('pin', d.pinned ? 'Unpin' : 'Pin', t('tab.pin', { on: !d.pinned })),
      d.group ? row('group', 'Take out of the group', t('tab.group', { to: null })) : !d.pinned && row('group', 'Add to a group', d.groups ? () => turn('togroup', { id: d.id }) : () => tell('tab.group', { id: d.id, to: 0 }), d.groups ? icon('more') : undefined),
      d.spaces && row('layers', 'Move to a space', () => turn('tospace', { id: d.id }), icon('more')),
      !d.alone && row('window', 'Move to a new window', t('tab.window')),
      d.beside ? row('split', 'End split view', t('split.part')) : !d.active && row('split', 'Show beside this tab', t('split.join')),
      h('hr'),
      row(d.muted ? 'sound' : 'mute', d.muted ? 'Unmute' : 'Mute', t('tab.mute', { on: !d.muted })),
      loudness(d),
      d.video && row('pip', 'Pop out video', t('tab.pip')),
      !d.active && !d.asleep && row('moon', 'Put to sleep', t('tab.sleep')),
      d.clean && row('link', 'Copy clean link', () => { tell('clip.write', { text: d.clean }); hide(); }),
      h('hr'),
      row('close', 'Close', t('tab.close')),
      d.count > 1 && row(null, 'Close other tabs', t('tab.closeOthers')),
      d.count > 1 && row(null, d.side ? 'Close tabs below' : 'Close tabs to the right', t('tab.closeRight')),
      row(null, 'Reopen closed tab', 'tab.reopen'));
  }],

  suggest: [0, (d) => h('div.list', { role: 'listbox' }, d.items.map((s, i) => {
    const ic = s.kind === 'search' || s.kind === 'idea' ? h('span.fav', icon('search')) : favicon(s.host, s.url);
    const main = s.kind === 'go' ? s.fill || pretty(s.url) : s.title || pretty(s.url);
    const side = s.kind === 'search' ? `Search ${s.engine}` : s.kind === 'idea' ? '' : s.kind === 'go' ? s.title || 'Open' : pretty(s.url);
    // mousedown, because the address bar loses focus before a click would complete
    return h('button.row.sg', { role: 'option', className: `row sg${i === d.sel ? ' sel' : ''}`, onmousedown: (e) => { e.preventDefault(); tell('suggest.pick', { kind: s.kind, id: s.id, url: s.url, newTab: e.button === 1 }); } },
      ic, h('span.cut', main), h('span.cut.u', side), s.kind === 'tab' && h('span.go', 'Switch to tab'), s.kind === 'bookmark' && icon('star'));
  }))],

  shield: [330, (d) => h('div.pad',
    h('div.head', h('div', h('h1', 'Ad and tracker blocking'), h('p.muted.cut', d.web ? d.host : 'Not used on this page')),
      d.web && d.global && h('input.switch', { type: 'checkbox', checked: d.on, 'aria-label': `Block on ${d.host}`, onchange: (e) => tell('shield.site', { host: d.host, on: e.target.checked }) })),
    d.web && d.on && h('div', h('div.big', d.blocked.toLocaleString()), h('p.muted', d.blocked === 1 ? 'request blocked on this page' : 'requests blocked on this page')),
    d.web && d.global && !d.on && h('p', 'Blocking is off for this site. Ads and trackers can load.'),
    !d.global && h('p', 'Blocking is turned off for every site in Settings.'),
    d.hidden > 0 && h('div.opt', h('span', `You hid ${count(d.hidden, 'thing')} on this site.`), h('button.btn', { onclick: () => { tell('zap.undo', { host: d.host }); hide(true); } }, 'Show again')),
    d.hosts.length > 0 && h('ul.hosts', d.hosts.map(([n, c]) => h('li', h('span.cut', n), h('span', c)))),
    h('div.act', h('span.left.muted', `${d.total.toLocaleString()} blocked in total`),
      h('button.btn', { onclick: () => tell('open', { url: 'oxide://settings/#blocking' }) }, 'Settings')))],

  held: [360, (d) => {
    const file = d.items.find((x) => x.why === 'file');
    if (file) {
      const plain = (u) => { try { return decodeURI(u); } catch { return u; } };
      const path = plain(file.url.replace(/^file:\/\/\//i, '')).replace(/[?#].*$/, '').replaceAll('/', '\\');
      return h('div.pad',
        h('div.head', h('div', h('h1', 'Open this file?'), h('p.muted', 'You dropped it here, or an extension wants to open it. Extensions can read what is on open pages.'))),
        h('p.path', path),
        h('div.act', h('button.btn', { onclick: () => hide(true) }, 'Cancel'), h('button.btn.main', { onclick: calmly(() => tell('held.open', { url: file.url })) }, 'Open')));
    }
    const WHY = {
      list: 'It is on an ad list.',
      cover: 'An invisible layer over the page opened it.',
      page: 'The page opened it when you clicked, but not from a link or button.',
      link: 'You pressed a link that leads somewhere else.',
      early: 'It opened before your click was finished.',
      play: 'A play button should not open another site.',
      other: 'This page has opened ads before.',
      under: 'The page tried to turn this tab into another site.',
      unasked: 'You had not clicked anything.',
      many: 'The page opened too many tabs at once.',
    };
    return h('div.pad',
      h('div.head', h('div', h('h1', d.items.length === 1 ? 'Blocked a new tab' : `Blocked ${d.items.length} new tabs`), h('p.muted.cut', d.host ? `from ${d.host}` : 'from this page'))),
      h('ul.held', d.items.map((x) => h('li',
        h('div', h('b.cut', { title: x.url }, x.host || 'An empty page'), h('p.muted', WHY[x.why] || WHY.page)),
        x.host && h('button.btn', { onclick: () => tell('held.open', { url: x.url }) }, 'Open anyway')))),
      d.host && h('div.act', h('button.btn', { title: `${d.host} may open any tab from now on. The page reloads.`, onclick: () => { tell('popup.site', { host: d.host, on: true }); hide(true); } }, `Always allow on ${d.host.replace(/^www\./, '')}`)));
  }],

  site: [350, (d) => {
    const http = d.url.startsWith('http://');
    const https = d.url.startsWith('https://');
    const toggle = (ic, text, on, set) => h('label.opt', icon(ic), h('span', text), h('input.switch', { type: 'checkbox', checked: on, onchange: (e) => set(e.target.checked) }));
    const KINDS = { camera: ['camera', 'Camera'], microphone: ['mic', 'Microphone'], location: ['place', 'Location'], notifications: ['bell', 'Notifications'], clipboard: ['paste', 'Read the clipboard'] };
    const perm = (k) => {
      const el = h('select', { 'aria-label': KINDS[k][1], onchange: () => { data.reload = true; data.perms = { ...data.perms, [k]: el.value }; tell('site.perm', { kind: k, state: el.value }); draw(); } }, [['ask', 'Ask'], ['allow', 'Allow'], ['deny', 'Block']].map(([v, t]) => h('option', { value: v }, t)));
      el.value = d.perms?.[k] || 'ask';
      return h('div.opt', icon(KINDS[k][0]), h('span', KINDS[k][1]), el);
    };
    const wipe = h('button.btn.left', { onclick: () => {
      if (wipe.sure) { tell('site.clear'); return hide(true); }
      wipe.sure = true;
      wipe.classList.add('sure');
      wipe.textContent = 'Delete and sign out?';
    } }, 'Delete site data');
    return h('div.pad',
      h('h1.cut', d.host || pretty(d.url)),
      d.reading && h('p', 'You see the text of this page in the reading view. It was loaded before, and only its pictures come from the site now.'),
      https && d.safety === 'secure' && h('p', 'The connection is encrypted. Others on your network cannot read or change what you send to this site.'),
      https && d.safety.startsWith('insecure') && h('p.bad', 'This site could not prove who it is. Someone may be pretending to be it, so do not enter passwords or card numbers here.'),
      https && !d.reading && d.safety !== 'secure' && !d.safety.startsWith('insecure') && h('p', 'Oxide cannot confirm that everything on this page came over a safe connection.'),
      http && h('p.bad', 'The connection is not encrypted. Do not enter passwords or card numbers here.'),
      !http && !https && h('p', d.url.startsWith('oxide:') ? 'This page is part of Oxide.' : d.url.startsWith('chrome-extension:') ? 'This page belongs to one of your extensions.' : d.url.startsWith('file:') ? 'This page is a file you opened.' : `This page was made by ${d.host || 'another page'}. It has no address of its own, so do not trust what it says about itself.`),
      d.openedBy && !d.url.startsWith('oxide:') && h('p.muted.cut', `Opened by ${d.openedBy}`),
      h('p.muted', { style: 'overflow-wrap:anywhere;user-select:text;max-height:84px;overflow-y:auto' }, d.url),
      d.web && h('div.opts',
        d.shieldOn && toggle('shield', 'Block ads and trackers', d.shield, (on) => tell('shield.site', { host: d.host, on })),
        d.shieldOn && toggle('window', 'Let this site open tabs and pop-ups', d.popups, (on) => tell('popup.site', { host: d.host, on })),
        d.cookiesOn && toggle('cookie', 'Answer cookie notices with no', d.cookies, (on) => tell('cookies.site', { host: d.host, on })),
        d.dark !== null && toggle('moon', 'Darken this site', d.dark, (on) => { data.dark = on; tell('dark.site', { host: d.host, on }); })),
      d.web && h('div.opts', Object.keys(KINDS).filter((k) => k !== 'clipboard' || d.perms?.clipboard).map(perm), data.reload && h('p.muted', 'Reload the page for this to take effect.')),
      d.web && h('div.act', wipe, data.reload && h('button.btn.main', { onclick: () => { cmd('nav.reload'); } }, 'Reload')));
  }],

  exts: [320, (d) => h('div.list',
    d.exts.length ? d.exts.map((x) => row(extIcon(x.id), x.enabled ? x.name : `${x.name} (off)`, () => {
      if (!x.enabled || !(x.popup || x.options)) return cmd('open.extensions');
      hide();
      tell('ext.open', { id: x.id });
    })) : h('div.none', priv ? 'Extensions do not run in private windows.' : 'No extensions yet. Find one in the Chrome Web Store and press its “Add” button.'),
    h('hr'),
    row('puzzle', 'Manage extensions', 'open.extensions'),
    row('globe', 'Chrome Web Store', () => tell('open', { url: 'https://chromewebstore.google.com/category/extensions' })))],

  downloads: [370, (d) => h('div.list',
    d.items.length ? h('div', { id: 'dls' }) : h('div.none', 'Files you download appear here.'),
    h('hr'), row('download', 'All downloads', 'open.downloads'))],

  markedit: [320, (d) => VIEWS.bookmark[1](d)],
  moremarks: [280, (d) => VIEWS.folder[1](d)],

  bookmark: [320, (d) => {
    const m = d.mark;
    const title = h('input.input', { value: m.title });
    const folder = h('input.input', { value: m.folder, placeholder: 'Bookmarks bar', list: 'folders' });
    folder.setAttribute('list', 'folders');
    const save = () => { tell('bookmark.edit', { id: m.id, title: title.value.trim() || m.title, folder: folder.value }); hide(true); };
    const el = h('form.pad', { onsubmit: (e) => { e.preventDefault(); save(); } },
      h('h1', d.isNew ? 'Bookmark added' : 'Edit bookmark'),
      h('label.f', 'Name', title),
      h('label.f', 'Folder', folder),
      h('datalist', { id: 'folders' }, d.folders.map((f) => h('option', { value: f }))),
      h('div.act', h('button.btn.danger.left', { type: 'button', onclick: () => { tell('bookmark.remove', { id: m.id }); hide(true); } }, 'Remove'), h('button.btn.main', 'Done')));
    setTimeout(() => title.select(), 30);
    return el;
  }],

  folder: [280, (d) => h('div.list', { role: 'menu' }, d.items.map((b) => b.name ? row('folder', b.name, () => turn('folder', { folder: b.name }), icon('more')) : row(favicon(b.host, b.url), b.title || pretty(b.url), (e) => tell('open', { url: b.url, where: e.ctrlKey ? 'back' : 'here' }))))],

  install: [400, (d) => {
    const close = h('button.btn', { onclick: () => hide(true) }, d.state === 'ready' ? 'Cancel' : 'Close');
    if (d.theme) {
      const c = d.theme;
      const set = d.state === 'done';
      return h('div.pad', h('h1', set ? `${d.name} is on` : `Use the theme ${d.name}?`),
        h('div.swatch', { style: `background:${c.strip}` }, h('i', { style: `background:${c.surface};color:${c.text}` }, h('span', 'Tab')), h('b', { style: `background:${c.surface}` }, h('u', { style: `background:${c.field}` }), h('em', { style: `background:${c.accent}` }))),
        h('p.muted', set ? 'Change or remove it under Settings, Look.' : 'Oxide takes over its colors. Pictures in themes are not shown.'),
        h('div.act', set ? h('button.btn.main', { onclick: () => hide(true) }, 'Done') : [close, h('button.btn.main', { onclick: calmly(() => tell('ext.confirm', { job: d.job })) }, 'Use theme')]));
    }
    const top = h('div.ext', d.icon ? h('img', { alt: '', src: '/ext/pending' }) : h('span.fav', icon('puzzle')), h('div', h('h1', d.name || 'Extension'), d.version && h('p.muted', d.old ? `Version ${d.old} is installed, this is ${d.version}` : `Version ${d.version}`)));
    if (d.state === 'loading') return h('div.pad', h('div.line', h('span.spin'), h('h1', 'Getting it from the store…')), h('p.muted', 'Oxide downloads the package and checks it before anything is added.'), h('div.act', close));
    if (d.state === 'error') return h('div.pad', h('h1', 'The extension was not added'), h('p.bad', d.error), h('div.act', close));
    // What goes beyond what was agreed to before is marked.
    const may = (list) => h('ul.perms', list.map((p) => {
      const says = [p.text, p.new && h('b', { style: 'margin-left:8px;color:var(--accent)' }, 'New')];
      return h('li', icon('warn'), p.sites.length ? h('details', h('summary', says), h('p.muted', p.sites.join(', '))) : h('span', says));
    }));
    if (d.state === 'enable') return h('div.pad', h('h1', `Turn on ${d.name}?`), h('p.muted', 'The Chrome Web Store page asks for this. The extension is turned off now.'),
      d.permissions.length > 0 && h('div', h('p', { style: 'margin-bottom:8px;font-weight:600' }, 'It will be able to:'), may(d.permissions)),
      h('div.act', h('button.btn', { onclick: () => hide(true) }, 'Keep it off'), h('button.btn.main', { onclick: calmly(() => tell('ext.confirm', { job: d.job })) }, 'Turn on')));
    if (d.state === 'remove') return h('div.pad', h('h1', `Remove ${d.name}?`), h('p.muted', 'Its settings and saved data are deleted too.'), h('div.act', h('button.btn', { onclick: () => hide(true) }, 'Keep it'), h('button.btn.danger', { onclick: calmly(() => tell('ext.confirmRemove', { job: d.job })) }, 'Remove')));
    if (d.state === 'installing') return h('div.pad', h('div.line', h('span.spin'), h('h1', `Adding ${d.name}…`)));
    if (d.state === 'done') return h('div.pad', h('h1', `${d.name} is ready`), h('p', 'Reload open pages for it to work on them.'), h('div.act', h('button.btn.main', { onclick: () => hide(true) }, 'Done')));
    return h('div.pad', top,
      d.description && h('p.muted', d.description),
      d.folder && h('p.bad', { style: 'overflow-wrap:anywhere' }, `From the folder ${d.folder}, not from the Chrome Web Store.`),
      d.id && h('p.muted', { style: 'overflow-wrap:anywhere' }, `Its id is ${d.id}`),
      h('div', h('p', { style: 'margin-bottom:8px;font-weight:600' }, d.permissions.length ? 'This extension will be able to:' : 'This extension asks for no special access.'), may(d.permissions)),
      d.later.length > 0 && h('p.muted', `May later ask to: ${d.later.map((p) => p[0].toLowerCase() + p.slice(1)).join('; ')}`),
      d.mv === 2 && h('p.bad', 'It uses an old extension format that Chromium is removing, so it may not work.'),
      h('div.act', close, h('button.btn.main', { onclick: calmly(() => tell('ext.confirm', { job: d.job })) }, d.old ? 'Update' : 'Add extension')));
  }],
};

/** The volume of one tab. */
function loudness(d) {
  const out = h('output', `${d.volume}%`);
  const set = h('input', { type: 'range', min: 0, max: 100, step: 5, value: d.volume, 'aria-label': 'Volume of this tab', oninput: () => { out.textContent = `${set.value}%`; tell('tab.volume', { id: d.id, to: +set.value }); } });
  return h('label.loud', icon('sound'), set, out);
}

/** A click meant for the page, made just as the question appeared, must not answer it. */
function calmly(act) {
  const born = performance.now();
  return () => { if (performance.now() - born > 400) act(); };
}

let priv = false;
let open = false; // on screen
let tall = 0; // the height Rust was last told
let sizing;

function tellSize(height) {
  if (height === tall) return;
  tall = height;
  tell('overlay.size', { kind, w: width, h: height });
}
function measure() {
  if (!kind || sizing) return;
  const height = Math.min(Math.ceil(root.getBoundingClientRect().height), data.room || 9999);
  if (open && kind !== 'suggest' && rate() && tall && height !== tall) {
    // The window is large enough for both at once; inside it the card changes size smoothly.
    const from = tall;
    tellSize(Math.max(from, height));
    card.classList.add('sizing');
    sizing = play(card, [{ height: `${from}px` }, { height: `${height}px` }], 160);
    sizing.onfinish = sizing.oncancel = () => { sizing = undefined; card.classList.remove('sizing'); tall = 0; measure(); }; // it may have grown again meanwhile
  } else tellSize(height);
}
/** A hidden window gets no frames, so an animation cut off by closing would never report its end. */
function stopSizing() {
  if (!sizing) return;
  sizing.onfinish = sizing.oncancel = null;
  sizing.cancel();
  sizing = undefined;
  card.classList.remove('sizing');
}
new ResizeObserver(measure).observe(root);

let drawn = '';
function draw() {
  const [w, view] = VIEWS[kind];
  width = w || data.width;
  root.style.width = `${width}px`;
  card.style.width = `${width}px`;
  card.style.maxHeight = `${data.room}px`;
  root.replaceChildren(view(data));
  if (kind === 'downloads') drawDownloads();
  const now = `${kind} ${data.state || ''}`;
  if (open && kind !== 'suggest' && now !== drawn) play(root, FADE, 140);
  drawn = now;
  measure();
}
function drawDownloads() {
  const box = $('#dls');
  if (box) keyed(box, data.items, { id: (d) => d.id, sign: downloadSign, make: downloadRow, update: updateDownload });
}

listen(async (m) => {
  if (m.type === 'open') {
    stopSizing();
    for (const a of card.getAnimations()) a.cancel();
    const same = open && m.kind === kind;
    if (!same) tall = 0;
    kind = m.kind;
    priv = m.private;
    data = { ...m.data, width: m.width, room: m.room };
    document.documentElement.classList.toggle('private', m.private);
    card.classList.remove('empty');
    // Hidden until the window is in place, then it fades in. Suggestions are simply there: they follow every key.
    card.classList.toggle('wait', !open && kind !== 'suggest');
    card.scrollTop = 0;
    draw();
  } else if (m.type === 'shown') {
    open = true;
    card.classList.remove('wait');
    if (kind !== 'suggest') {
      card.style.transformOrigin = m.up ? '50% 100%' : '50% 0';
      play(card, [{ opacity: 0, translate: `0 ${m.up ? 6 : -6}px`, scale: '1 .97' }, { opacity: 1, translate: '0 0', scale: '1 1' }], 150);
    }
  } else if (m.type === 'update' && m.kind === kind) {
    data = { ...data, ...m.data, ...(kind === 'install' ? { room: data.room, width } : {}) };
    if (kind === 'install') data = { ...m.data, room: data.room, width };
    draw();
  } else if (m.type === 'sel' && kind === 'suggest') {
    data.sel = m.sel; // stays when search ideas arrive
    root.querySelectorAll('.row').forEach((r, i) => r.classList.toggle('sel', i === m.sel));
  } else if (m.type === 'zoom' && kind === 'menu') {
    $('output').textContent = `${m.zoom}%`;
  } else if (m.type === 'close') {
    stopSizing();
    kind = '';
    open = false;
    tall = 0;
    drawn = '';
    root.inert = true;
    let over = false;
    const end = () => { if (over) return; over = true; if (!kind) { root.replaceChildren(); card.classList.add('empty'); } root.inert = false; };
    const a = m.now ? null : play(card, [{ opacity: 1 }, { opacity: 0, translate: '0 -3px' }], 100, 'linear');
    if (!a) return end();
    a.onfinish = a.oncancel = end;
    // Once Oxide hides the menu window, motion in it stands still, or ends without saying so.
    setTimeout(() => { if (!over) { a.cancel(); end(); } }, a.effect.getTiming().duration + 40);
  } else if (m.type === 'changed' && m.what === 'downloads' && kind === 'downloads') {
    const items = (await call('downloads.list')).slice(0, 6);
    if (kind !== 'downloads') return;
    const had = data.items.length > 0;
    data.items = items;
    if (had === items.length > 0) drawDownloads(); else draw();
  }
});

addEventListener('keydown', (e) => {
  if (e.key === 'Escape') hide(kind !== 'edit'); // from there back to the address bar
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
  const rows = [...root.querySelectorAll('.row:not(:disabled)')];
  if (!rows.length || kind === 'suggest' || document.activeElement?.matches('select')) return;
  e.preventDefault();
  const at = rows.indexOf(document.activeElement);
  rows[(at + (e.key === 'ArrowDown' ? 1 : at < 0 ? 0 : -1) + rows.length) % rows.length].focus();
});
// The window reaches a little beyond the menu; a press out there means "close".
addEventListener('pointerdown', (e) => { if (!card.contains(e.target)) hide(); });
document.addEventListener('contextmenu', (e) => e.preventDefault());
tell('overlay.ready');

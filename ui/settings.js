// The Settings page. Every change goes out at once, so the whole browser is its own preview.
import { $, call, count, h, icon, listen, tell } from '/common.js';
import { FADE, keyed, play, rate, RISE } from '/motion.js';

const GRADIENTS = [['Dusk', '#2b1a4a', '#8a2f5b'], ['Sea', '#0b3a53', '#0f766e'], ['Moss', '#1f3b2d', '#4d6b1f'], ['Ember', '#3b1210', '#a6431c'], ['Night', '#0f1424', '#2f4478'], ['Dawn', '#ffe1cf', '#f3b6c8'], ['Mist', '#e6ecf2', '#b9c9da']];
const BUTTONS = { back: ['back', 'Back'], forward: ['forward', 'Forward'], reload: ['reload', 'Reload'], home: ['home', 'Home'], address: ['search', 'Address bar'], shield: ['shield', 'Ad blocking'],
  extensions: ['puzzle', 'Extensions'], downloads: ['download', 'Downloads'], bookmarks: ['star', 'Bookmarks'], history: ['history', 'History'], split: ['split', 'Split view'], read: ['book', 'Reading view'] };
const PERMS = { camera: 'Camera', microphone: 'Microphone', location: 'Location', notifications: 'Notifications', clipboard: 'Clipboard', network: 'Reach programs on this PC and devices in your network', sensors: 'Motion and light sensors', downloads: 'Several downloads at once', files: 'Change files and folders you picked', autoplay: 'Play sound by itself', fonts: 'See your fonts', midi: 'Control MIDI devices', windows: 'Place windows on your screens' };

export default async function settings({ shell, toast, refresh, debounce }) {
  let d = await call('settings.get');
  let s = d.settings;
  /** Redraws of controls whose value can change from elsewhere, such as Undo, an import or another Settings tab. */
  const sync = [];
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

  const put = (change) => { Object.assign(s, change); tell('settings.set', change); after(); };
  const set = (k, v) => put({ [k]: v });
  const live = (k) => debounce((v) => set(k, v), 80);
  let after = () => {};

  // ---- rows

  const opt = (name, note, control, words) => h('label.opt', { 'data-words': words }, h('div', h('div', name), note && h('p', note)), control);
  const row = (name, note, ...control) => h('div.opt', h('div', h('div', name), note && h('p', note)), ...control);
  const wide = (name, note, ...body) => h('div.wide', h('div', name), note && h('p.muted', note), ...body);
  const toggle = (k, name, note, words) => {
    const el = h('input.switch', { type: 'checkbox', onchange: () => set(k, el.checked) });
    sync.push(() => { el.checked = s[k]; });
    return opt(name, note, el, words);
  };
  const choose = (k, name, note, choices, num, words) => {
    const el = h('select', { onchange: () => set(k, num ? +el.value : el.value) }, choices.map(([v, t]) => h('option', { value: v }, t)));
    sync.push(() => {
      const v = String(s[k]);
      if (![...el.options].some((o) => o.value === v)) el.append(h('option', { value: v }, num ? `${v}%` : v));
      el.value = v;
    });
    return opt(name, note, el, words);
  };
  const slider = (k, name, note, min, max, step, unit) => {
    const send = live(k);
    const out = h('output');
    const show = (v) => { out.textContent = `${v}${unit}`; };
    const el = h('input', { type: 'range', min, max, step, oninput: () => { show(el.value); send(+el.value); } });
    sync.push(() => { if (document.activeElement !== el) el.value = s[k]; show(s[k]); });
    return opt(name, note, h('span.slide', el, out));
  };
  const color = (value, label, send) => h('input.color', { type: 'color', value, 'aria-label': label, oninput: (e) => send(e.target.value) });

  /** A row of cards or dots of which one is chosen. Arrow keys move the choice, as in any group of radio buttons. */
  const pickOne = (label, cls, items, current, choose) => {
    const box = h(`div.${cls}`, { role: 'radiogroup', 'aria-label': label });
    const draw = () => {
      const now = current();
      items().forEach((x, i) => {
        let el = box.children[i];
        if (!el) {
          el = h('button.pick', { type: 'button', role: 'radio', onclick: () => choose(el.x) });
          box.append(el);
        }
        el.x = x;
        const key = JSON.stringify(x);
        if (el.keyed !== key) { el.keyed = key; el.replaceChildren(x.draw(), ...(x.name && !x.dot ? [h('span', x.name)] : [])); }
        el.title = x.name;
        el.setAttribute('aria-label', x.name);
        el.setAttribute('aria-checked', x.id === now);
        el.tabIndex = x.id === now || (i === 0 && !items().some((y) => y.id === now)) ? 0 : -1;
      });
      while (box.children.length > items().length) box.lastChild.remove();
    };
    box.addEventListener('keydown', (e) => {
      const by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      if (!by) return;
      e.preventDefault();
      const all = [...box.children];
      const to = all[(all.indexOf(document.activeElement) + by + all.length) % all.length];
      to.focus();
      to.click();
    });
    sync.push(draw);
    return box;
  };

  // ---- look

  const mini = ([strip, surface, field, text, accent]) => h('span.mini', { style: `background:${strip}` },
    h('i', { style: `background:${surface};border-color:${text}` }), h('b', { style: `background:${surface}` }, h('u', { style: `background:${field}` }), h('em', { style: `background:${accent}` })));
  const isDark = () => matchMedia('(prefers-color-scheme: dark)').matches;
  const palettes = pickOne('Color theme', 'cards', () => [...d.look.palettes.map((p) => ({ id: p.id, name: p.name, colors: isDark() ? p.dark : p.light, draw() { return mini(this.colors); } })),
    { id: 'own', name: 'My own', tint: ownTint(), draw() { return h('span.mini.own', { style: `--c:${this.tint}` }); } }],
  () => (s.palette.startsWith('#') ? 'own' : s.palette), (x) => set('palette', x.id === 'own' ? ownTint() : x.id));
  function ownTint() { return s.palette?.startsWith('#') ? s.palette : '#4a7bd0'; }
  const tint = color(ownTint(), 'Tint of my own theme', live('palette'));
  const tintRow = more(opt('Tint of my own theme', 'Mixed into the greys of the browser.', tint));
  const themeRow = more(row(h('span', 'Theme from the Chrome Web Store'), d.themeName || ' ', h('button.btn', { onclick: () => {
    const was = { palette: s.palette, store_theme: s.store_theme };
    put({ store_theme: null, ...(s.palette === 'store' && { palette: 'iron' }) }); // a theme chosen since then stays
    toast('Theme removed', 'Undo', () => put(was));
  } }, 'Remove')));

  const accents = pickOne('Accent color', 'dots', () => [{ id: '', name: 'From the theme', dot: true, c: d.look.palettes.find((p) => p.id === s.palette)?.[isDark() ? 'dark' : 'light'][4] || d.look.used[+isDark()], draw() { return h('span.dot.auto', { style: `--c:${this.c}` }); } },
    ...d.look.accents.map((a) => ({ id: a.color, name: a.name, dot: true, draw() { return h('span.dot', { style: `--c:${a.color}` }); } })),
    ...(s.accent && !d.look.accents.some((a) => a.color === s.accent) ? [{ id: s.accent, name: 'My own color', dot: true, draw() { return h('span.dot', { style: `--c:${this.id}` }); } }] : [])],
  () => s.accent, (x) => set('accent', x.id));
  const own = color(s.accent || '#b0451a', 'Any other accent color', live('accent'));
  const fitted = h('p.muted');
  sync.push(() => {
    tint.value = ownTint();
    own.value = s.accent || d.look.used[+isDark()];
    tintRow.hidden = !s.palette.startsWith('#');
    themeRow.hidden = !s.store_theme;
    themeRow.querySelector('p').textContent = d.settings.store_theme?.name || '';
    const used = d.look.used[+isDark()];
    fitted.textContent = s.accent && used !== s.accent ? `Shown a little ${isDark() ? 'lighter' : 'darker'} than you picked, so text in this color stays readable.` : '';
    fitted.hidden = !fitted.textContent;
  });

  const shapes = pickOne('Shape of tabs', 'cards.small', () => [['joined', 'Joined'], ['pill', 'Rounded'], ['square', 'Square']].map(([id, name]) => ({ id, name, draw: () => h(`span.shape.${id}`, h('i'), h('i'), h('b')) })), () => s.tab_shape, (x) => set('tab_shape', x.id));

  // ---- toolbar

  const buttons = h('div.rows');
  const drawButtons = () => {
    const all = [...s.toolbar, ...Object.keys(BUTTONS).filter((b) => !s.toolbar.includes(b))];
    keyed(buttons, all, {
      id: (b) => b,
      make: (b) => {
        const [ic, name] = BUTTONS[b];
        const step = (by) => () => {
          const list = s.toolbar.slice();
          const i = list.indexOf(b);
          const to = i + by;
          if (i < 0 || to < 0 || to >= list.length) return;
          [list[i], list[to]] = [list[to], list[i]];
          set('toolbar', list);
        };
        return h('div.opt.slim', icon(ic), h('div', name),
          h('button.tool', { title: 'Move left', 'aria-label': `Move ${name} left`, onclick: step(-1) }, icon('up')),
          h('button.tool', { title: 'Move right', 'aria-label': `Move ${name} right`, onclick: step(1) }, icon('down')),
          h('input.switch', { type: 'checkbox', disabled: b === 'address', 'aria-label': `Show ${name}`, onchange: (e) => set('toolbar', e.target.checked ? [...s.toolbar, b] : s.toolbar.filter((x) => x !== b)) }));
      },
      update: (el, b) => {
        const i = s.toolbar.indexOf(b);
        el.querySelector('.switch').checked = i >= 0;
        const [up, down] = el.querySelectorAll('.tool');
        up.disabled = i <= 0;
        down.disabled = i < 0 || i === s.toolbar.length - 1;
      },
    });
  };
  sync.push(drawButtons);
  const home = h('input.input', { placeholder: 'New tab page', spellcheck: false, onchange: () => {
    const t = home.value.trim();
    // Devices at home rarely speak https.
    const near = /^(localhost|[^/:]+\.localhost|\d+(\.\d+){3}|\[[^\]]*\])(:|\/|$)/i.test(t);
    const to = !t ? 'oxide://newtab/' : /^(https?|file|oxide):/i.test(t) ? t : `${near ? 'http' : 'https'}://${t}`;
    if (!/\s/.test(t) && URL.canParse(to) && (!/^oxide:/i.test(to) || to === 'oxide://newtab/')) set('home', to); else toast('That is not an address Home can open');
  } });
  sync.push(() => { if (document.activeElement !== home) home.value = s.home === 'oxide://newtab/' ? '' : s.home; });

  // ---- new tab page

  const stage = h('div.stage', { 'aria-hidden': 'true' }, h('div.word'), h('div.field'), h('div.tiles', h('i'), h('i'), h('i'), h('i')));
  const file = h('input', { type: 'file', accept: 'image/*', hidden: true, onchange: async () => { const f = file.files[0]; file.value = ''; if (f) await usePicture(f); } });
  const chooser = h('button.btn', { onclick: () => file.click() }, 'Choose picture');
  const unpick = h('button.btn', { onclick: () => call('ntp.picture', { data: '' }) }, 'Remove');
  const backs = choose('ntp_bg', 'Background', null, [['theme', 'Plain'], ['color', 'One color'], ['gradient', 'Two colors'], ['picture', 'Picture']]);
  backs.querySelector('select').addEventListener('change', (e) => { if (e.target.value === 'picture' && !s.ntp_picture) file.click(); });
  const c1 = color(s.ntp_color, 'First color', live('ntp_color'));
  const c2 = color(s.ntp_color2, 'Second color', live('ntp_color2'));
  const colorRow = more(row('Colors', null, c1, c2));
  const ready = more(h('div.opt', pickOne('Ready-made backgrounds', 'dots.wide-dots', () => GRADIENTS.map(([name, a, b]) => ({ id: a + b, name, dot: true, draw: () => h('span.dot', { style: `background:linear-gradient(160deg,${a},${b})` }) })), () => s.ntp_color + s.ntp_color2, (x) => put({ ntp_color: x.id.slice(0, 7), ntp_color2: x.id.slice(7) }))));
  const pictureRow = more(row('Picture', 'Stays on this computer. Large pictures are made smaller.', chooser, unpick, file));
  const dimRow = more(slider('ntp_dim', 'Darken the picture', 'Keeps the white text on it readable.', 0, 80, 5, '%'));
  const name = h('input.input', { maxLength: 40, placeholder: 'Nobody in particular', oninput: () => sendName(name.value.trim()) });
  const sendName = live('ntp_name');
  const nameRow = more(opt('Your name', 'For the greeting. It is only stored here.', name));
  const hiddenRow = more(row('Shortcuts you removed', 'Sites you visit often that you took off the page.', h('button.btn', { onclick: () => { set('ntp_hidden', []); toast('They can appear again'); } }, 'Bring back')));
  sync.push(() => {
    const kind = s.ntp_bg === 'picture' && !s.ntp_picture ? 'theme' : s.ntp_bg;
    colorRow.hidden = kind !== 'color' && kind !== 'gradient';
    c2.hidden = kind !== 'gradient';
    ready.hidden = kind !== 'gradient';
    pictureRow.hidden = s.ntp_bg !== 'picture' && !s.ntp_picture;
    unpick.hidden = !s.ntp_picture;
    dimRow.hidden = kind !== 'picture';
    nameRow.hidden = s.ntp_head !== 'greeting' && s.ntp_head !== 'both';
    hiddenRow.hidden = !s.ntp_hidden.length;
    [c1.value, c2.value] = [s.ntp_color, s.ntp_color2];
    if (document.activeElement !== name) name.value = s.ntp_name;
    const dim = `rgb(0 0 0 / ${s.ntp_dim}%)`;
    stage.style.background = { theme: '', color: s.ntp_color, gradient: `linear-gradient(160deg,${s.ntp_color},${s.ntp_color2})`, picture: `linear-gradient(${dim},${dim}),url(/background?${s.ntp_picture}) center/cover` }[kind];
    stage.classList.toggle('plain', kind === 'theme');
    stage.style.color = d.look.onNewTab;
    stage.querySelector('.word').textContent = { name: 'Oxide', clock: '12:30', greeting: 'Good evening', both: '12:30', none: '' }[s.ntp_head];
    stage.querySelector('.tiles').hidden = s.ntp_sites === 'none';
  });

  /** Makes a photo small enough to show quickly, and dark enough for white text. Location data in it is lost on the way. */
  async function usePicture(f) {
    const img = await createImageBitmap(f).catch(() => null);
    if (!img) return toast('That file is not a picture Oxide can read');
    const scale = Math.min(1, 2560 / img.width, 2560 / img.height);
    const c = new OffscreenCanvas(Math.max(1, Math.round(img.width * scale)), Math.max(1, Math.round(img.height * scale)));
    c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
    const probe = new OffscreenCanvas(32, 18).getContext('2d');
    probe.drawImage(img, 0, 0, 32, 18);
    const px = probe.getImageData(0, 0, 32, 18).data;
    const lum = [];
    for (let i = 0; i < px.length; i += 4) lum.push([px[i], px[i + 1], px[i + 2]].reduce((t, v, k) => t + ((v / 255) ** 2.2) * [0.2126, 0.7152, 0.0722][k], 0));
    const bright = lum.sort((a, b) => a - b)[Math.floor(lum.length * 0.9)];
    // White on this pixel needs 3 to 1: 1.05 / (light + .05) >= 3.
    const need = bright > 0.3 ? Math.ceil((1 - (0.3 / bright) ** (1 / 2.2)) * 20) * 5 : 0;
    const blob = await c.convertToBlob({ type: 'image/webp', quality: 0.86 });
    const data = await new Promise((ok) => { const r = new FileReader(); r.onload = () => ok(r.result.slice(r.result.indexOf(',') + 1)); r.readAsDataURL(blob); });
    if (!(await call('ntp.picture', { data }))) return toast('The picture could not be saved');
    if (s.ntp_dim < need) set('ntp_dim', Math.min(80, need));
    toast('Picture set');
  }

  // ---- search

  const engine = h('input.input', { placeholder: 'https://example.com/?q=%s', spellcheck: false, onchange: (e) => {
    if (e.target.value.includes('%s') && /^https?:\/\//.test(e.target.value)) { set('search_custom', e.target.value.trim()); toast('Saved'); } else toast('The address needs to start with https:// and contain %s');
  } });
  const ideas = h('input.input', { placeholder: 'https://example.com/suggest?q=%s', spellcheck: false, onchange: () => {
    const t = ideas.value.trim();
    if (t && !(t.includes('%s') && /^https?:\/\//.test(t))) return toast('The address needs to start with https:// and contain %s');
    set('search_suggest', t);
  } });
  const custom = more(h('div', opt('Custom search address', 'Put %s where the search text goes.', engine), opt('Address for search ideas', 'Optional. It has to answer in the common “OpenSearch” form.', ideas)));
  sync.push(() => {
    custom.hidden = s.search !== 'custom';
    if (document.activeElement !== engine) engine.value = s.search_custom;
    if (document.activeElement !== ideas) ideas.value = s.search_suggest;
  });

  const words = h('div.rows');
  const wordRow = (w) => h('div.opt.slim', h('b.key', w.word), h('div.cut', w.name), h('p.muted.cut', w.url.replace(/^https?:\/\/(www\.)?/, '')),
    h('button.tool', { title: 'Remove', 'aria-label': `Remove ${w.word}`, onclick: () => { const was = s.search_words; set('search_words', was.filter((x) => x.word !== w.word)); toast(`${w.word} removed`, 'Undo', () => set('search_words', was)); } }, icon('close')));
  sync.push(() => keyed(words, s.search_words, { id: (w) => w.word, sign: (w) => w.name + w.url, make: wordRow }));
  const [w1, w2, w3] = [['@m', 'Word'], ['Maps', 'Name'], ['https://example.com/?q=%s', 'Address with %s']].map(([placeholder, label]) => h('input.input', { placeholder, 'aria-label': label, spellcheck: false }));
  const addWord = h('form.line.word-new', { onsubmit: (e) => {
    e.preventDefault();
    const word = w1.value.trim().toLowerCase();
    if (!word || /\s/.test(word) || !/^https?:\/\/.*%s/.test(w3.value.trim())) return toast('It needs one word, and an address that starts with https:// and contains %s');
    if ([...word].length > 20) return toast('The word can have up to 20 characters');
    if (s.search_words.some((x) => x.word === word)) return toast(`${word} is already taken`);
    set('search_words', [...s.search_words, { word, name: w2.value.trim() || word, url: w3.value.trim() }]);
    for (const i of [w1, w2, w3]) i.value = '';
    w1.focus();
  } }, w1, w2, w3, h('button.btn', 'Add'));

  // ---- blocking

  const lists = h('div');
  const status = h('span.muted');
  const drawLists = () => {
    lists.replaceChildren(...d.lists.map((l) => h('div.opt', h('div', h('div', l.name), h('p', `${l.rules.toLocaleString()} rules, ${l.updated ? `updated ${new Date(l.updated).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })}` : 'the copy that came with Oxide'}`)))));
    status.textContent = d.listStatus;
  };
  drawLists();
  // As the engine writes them: without the port, and in the ASCII form of names with other letters.
  const hostOf = (x) => { try { return new URL(/^https?:\/\//i.test(x) ? x : `http://${x}`).hostname.replace(/^(\*\.)?(www\.)?/, ''); } catch { return ''; } };
  const hostList = (k, label) => {
    const el = h('textarea.input', { placeholder: 'example.com', spellcheck: false, 'aria-label': label, onchange: () => {
      const lines = el.value.split('\n').map((x) => x.trim()).filter(Boolean);
      set(k, [...new Set(lines.map(hostOf).filter(Boolean))]);
      const bad = lines.filter((x) => !hostOf(x));
      if (bad.length) toast(`Not the name of a site: ${bad.join(', ')}`);
    } });
    sync.push(() => { if (document.activeElement !== el) el.value = s[k].join('\n'); });
    return el;
  };
  const stay = more(wide('Websites that keep their own look', null, hostList('dark_off', 'Websites that keep their own look')));
  sync.push(() => { stay.hidden = !s.dark_pages; });
  const keep = more(wide('Sites where cookie notices stay', null, hostList('cookie_off', 'Sites where cookie notices stay')));
  sync.push(() => { keep.hidden = !s.cookie_notices; });
  const rules = h('textarea.input', { placeholder: '||ads.example.com^\nexample.com##.promo-box', spellcheck: false, 'aria-label': 'Your own filters', onchange: () => { set('shield_custom', rules.value); toast('Filters saved'); } });
  sync.push(() => { if (document.activeElement !== rules) rules.value = s.shield_custom; });
  const mine = h('div.rows');
  const mineBox = h('div.wide', h('div', 'Things you hid on pages'), mine);
  sync.push(() => {
    const all = Object.entries(s.hidden);
    mineBox.hidden = !all.length;
    keyed(mine, all, { id: (x) => x[0], sign: (x) => String(x[1].length), make: ([host, list]) => h('div.opt.slim', h('div', host), h('p.muted', String(list.length)), h('button.btn', { onclick: () => { const { [host]: _, ...rest } = s.hidden; set('hidden', rest); } }, 'Show again')) });
  });

  // ---- sites

  const perms = h('div.rows');
  const permName = h('div'), noPerms = h('p.muted', 'None in this space.');
  const permBox = h('div.wide', permName, perms, noPerms);
  permBox.hidden = true;
  const drawPerms = (all) => {
    permBox.hidden = !all.length && (!d.space || d.private);
    noPerms.hidden = !!all.length;
    keyed(perms, all, { id: (p) => p.kind + p.origin, sign: (p) => p.state, make: (p) => h('div.opt.slim', h('div.cut', p.origin.replace(/^https?:\/\//, '').replace(/\/$/, '')), h('p.muted', `${PERMS[p.kind] || 'Another permission'}: ${p.state === 'allow' ? 'allowed' : 'blocked'}`),
      h('button.btn', { onclick: () => tell('perms.forget', { origin: p.origin, kind: p.kind }) }, 'Ask again')) });
  };
  tell('perms.list');

  // ---- downloads, clearing

  const folder = h('p', d.downloadDir);
  const kinds = [['history', 'History'], ['cookies', 'Cookies and site data'], ['cache', 'Cached files'], ['passwords', 'Passwords and form entries'], ['sites', 'Choices for single sites, such as zoom and permissions (always all of them)']];
  const picks = kinds.map(([id, label], i) => ({ id, el: h('input', { type: 'checkbox', checked: i < 3 }), name: label }));
  const range = h('select', { 'aria-label': 'Time range' }, [['1', 'Last hour'], ['24', 'Last 24 hours'], ['168', 'Last 7 days'], ['0', 'All time']].map(([v, t]) => h('option', { value: v }, t)));
  const clear = h('button.btn.main', { onclick: () => {
    const what = picks.filter((p) => p.el.checked).map((p) => p.id);
    if (!what.length) return toast('Choose what to clear first');
    clear.disabled = true;
    tell('clear', { what, since: +range.value ? Date.now() - range.value * 3600000 : 0 });
  } }, 'Clear now');

  // ---- default browser

  const usual = h('p');
  const makeUsual = h('button.btn', { onclick: () => { tell('default.set'); toast('Choose Oxide in the Windows settings that just opened'); } }, 'Make default');
  const undoUsual = h('button.btn', { onclick: () => { tell('default.undo'); toast('Oxide is no longer offered to Windows as a browser'); } }, 'Undo');
  const drawUsual = async () => {
    const u = await call('default.get');
    usual.textContent = u.moved ? 'Windows still points to a copy of Oxide in another folder. Press the button to fix that.' : u.isDefault ? 'Links from other programs open in Oxide.' : 'Links from other programs open in another browser. Windows asks you to confirm the change.';
    makeUsual.hidden = u.isDefault && !u.moved;
    undoUsual.hidden = !u.registered;
  };
  drawUsual();
  addEventListener('focus', drawUsual); // back from the Windows settings

  // ---- from another browser

  const others = await call('signins.sources');
  const which = h('select', { 'aria-label': 'Browser' }, others.map((b, i) => h('option', { value: i }, b.name)));
  const bring = h('button.btn.main', { onclick: async () => {
    bring.disabled = true;
    const r = await call('signins.start', { index: +which.value });
    bring.disabled = true; // the end of an earlier transfer freed it
    if (r.error) return arrived(r);
    if (r.page) steps(r); else how.textContent = `Reading the cookies of ${r.name}…`;
  } }, 'Bring sign-ins over');
  /** What concerns this page's space only, or all of them. There is nothing to say as long as there is one. */
  const forAll = h('p.muted', 'This covers all your spaces.');
  const into = h('div.wide', h('p.muted'));
  const drawSpace = () => {
    permName.textContent = `Sites with their own permissions${d.space && !d.private ? ` in the space ${d.space}` : ''}`;
    forAll.hidden = into.hidden = !d.space;
    into.firstChild.textContent = `They go to the space ${d.space}${d.private ? '' : ', which this page is in'}.`;
  };
  const how = h('div.move', { role: 'status' });
  const steps = (r) => {
    bring.disabled = true;
    how.replaceChildren(
      h('ol', h('li', `Open ${r.name} and go to `, h('b.key', r.page), h('button.btn', { onclick: () => { tell('signins.copy'); toast('Copied'); } }, 'Copy')),
        h('li', 'Turn on “Developer mode” on that page.'),
        h('li', `Drag the folder “${r.folder}” onto the page, or press “Load unpacked” and choose it. `, h('button.btn', { onclick: () => tell('signins.folder') }, 'Show folder')),
        h('li', `${r.name} opens a page. Press “Send to Oxide” there.`)),
      h('div.line', h('span.dots', `Waiting for ${r.name}`), h('button.btn', { onclick: () => tell('signins.stop') }, 'Cancel')),
      h('p.muted', `${r.space ? `They go to the space ${r.space}. ` : ''}${r.name} locks its cookies, so it has to hand them over itself. The helper in that folder does this once and then removes itself, also if you cancel. Nothing leaves this computer.`));
    play(how, RISE, 200);
  };
  const arrived = (m) => {
    bring.disabled = false;
    how.replaceChildren(h('p', m.error || (m.cookies ? `${count(m.cookies, 'cookie')} from ${count(m.sites, 'site')} copied${m.space ? ` to the space ${m.space}` : ''}${m.stores ? `, and the local storage of ${count(m.stores, 'site')}` : ''}. Reload open pages to use them.` : 'There were no cookies to copy.')),
      !m.error && h('p.muted', `Some sites tie a sign-in to one browser and will still ask, often Google and banks.${m.ads ? ` ${count(m.ads, 'cookie')} of ad servers stayed behind.` : ''}`));
    play(how, FADE, 200);
  };
  listen((m) => {
    if (m.type !== 'signins') return;
    if (!m.ended) return arrived(m);
    bring.disabled = false;
    how.replaceChildren();
  });
  call('signins.state').then((r) => r && steps(r)); // one that this page did not start

  // ---- new versions of Oxide

  const news = h('div.wide', { role: 'status' });
  let newsKey;
  const drawNews = () => {
    const u = d.update;
    if (!u || JSON.stringify([u, s.updates]) === newsKey) return;
    newsKey = JSON.stringify([u, s.updates]);
    const check = (text) => h('button.btn', { disabled: u.busy, onclick: () => tell('update.check') }, text);
    const when = u.checked ? `Last checked ${new Date(u.checked).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })}.` : 'Not checked yet.';
    const [text, ...buttons] = u.busy ? ['Looking for a new version…', check('Check now')]
      : u.state === 'ready' ? [`Oxide ${u.version} is ready. It is used the next time Oxide starts.`, h('button.btn.main', { onclick: () => tell('update.restart') }, 'Restart to update')]
      : u.state === 'byhand' ? [`Oxide ${u.version} is out. This copy cannot replace itself, because it is on another drive than your profile or in a folder Oxide may not write to.`, h('button.btn.main', { onclick: () => tell('open', { url: u.page }) }, 'Get it')]
      : u.state === 'apart' ? ['This copy was started with a profile folder of its own (--data-dir), and such copies do not update themselves. The setup file brings the newest version.', h('button.btn', { onclick: () => tell('open', { url: u.page }) }, 'Get it')]
      : u.state === 'failed' ? [`Oxide ${u.version} did not work here, so you still have the version from before. ${u.text}`, check('Try again')]
      : u.state === 'error' ? [`${u.text} ${when}`, check('Check now')]
      : [`${u.state === 'current' ? 'You have the newest version.' : ''} ${when}`.trim(), check('Check now')];
    news.replaceChildren(h('div.line', ...buttons, h('p.muted', text)), ...(u.notes && u.state !== 'failed' ? [h('p.notes', u.notes)] : []));
  };

  // ---- shortcuts

  const KEY_NAMES = { Left: '←', Right: '→', Up: '↑', Down: '↓', Plus: '+', Minus: '−', Comma: ',', Period: '.', NumPlus: 'Num +', NumMinus: 'Num −', NumTimes: 'Num ×', NumDivide: 'Num ÷', Delete: 'Del', PageUp: 'Page up', PageDown: 'Page down' };
  const spoken = (k) => k.split('+').map((p) => KEY_NAMES[p] || p.replace(/^Num(\d)$/, 'Num $1').replace(/^Key(\d)$/, 'Key $1')).join(' + ');
  const groups = await call('keys.list');
  const known = Object.fromEntries(groups.flatMap((g) => g.keys).map((a) => [a.cmd, a]));
  const keysOf = (cmd) => s.keys[cmd] || known[cmd].keys;
  /** Changes the keys of some commands. What equals the default is not kept as a choice of the user. */
  const setKeys = (change) => {
    const keys = { ...s.keys, ...change };
    for (const cmd of Object.keys(change)) if (same(keys[cmd], known[cmd].keys)) delete keys[cmd];
    set('keys', keys);
  };
  let waiting = null; // the command whose new keys are to be pressed
  const waitFor = (cmd) => {
    waiting = cmd;
    tell('keys.record', { on: !!cmd });
    after();
  };
  addEventListener('blur', () => waiting && waitFor(null));
  addEventListener('keydown', (e) => {
    if (!waiting) return;
    if (e.key === 'Escape') waitFor(null);
    else if (!['Control', 'Shift', 'Alt', 'AltGraph', 'Meta', 'Tab'].includes(e.key) && !e.ctrlKey && !e.altKey && !/^F\d+$/.test(e.key)) toast('Hold Ctrl or Alt as well, or use one of the keys F1 to F24');
    if (e.key !== 'Tab') e.preventDefault();
  }, true);
  const pressed = (m) => {
    if (!waiting) return;
    const cmd = waiting;
    if (!m.ok) return toast(m.key ? `${spoken(m.key)} is needed for typing or by Windows. Try another one` : 'Oxide cannot use that key. Try another one');
    if (keysOf(cmd).length >= 4 && !keysOf(cmd).includes(m.key)) {
      waitFor(null);
      return toast(`“${known[cmd].name}” has four shortcuts already. Remove one of them first`);
    }
    const was = structuredClone(s.keys);
    const change = { [cmd]: [...keysOf(cmd).filter((k) => k !== m.key), m.key] };
    // A key does one thing. Whoever had it loses it.
    for (const a of Object.values(known)) if (a.cmd !== cmd && keysOf(a.cmd).includes(m.key)) change[a.cmd] = keysOf(a.cmd).filter((k) => k !== m.key);
    waitFor(null);
    setKeys(change);
    const lost = m.used && m.used.cmd !== cmd && m.used.name;
    toast(lost ? `${spoken(m.key)} was “${lost}” and is now “${known[cmd].name}”` : `${spoken(m.key)} is now “${known[cmd].name}”`, 'Undo', () => set('keys', was));
  };
  const keyRow = (a, group) => {
    const chips = h('span.chips');
    const reset = h('button.reset', { onclick: () => {
      // Its own keys may have gone to other commands meanwhile. They come back as well.
      const change = { [a.cmd]: a.keys };
      for (const o of Object.values(known)) if (o !== a && keysOf(o.cmd).some((k) => a.keys.includes(k))) change[o.cmd] = keysOf(o.cmd).filter((k) => !a.keys.includes(k));
      setKeys(change);
    } }, 'Reset');
    const add = h('button.btn', { onclick: () => waitFor(waiting === a.cmd ? null : a.cmd) });
    sync.push(() => {
      const on = waiting === a.cmd;
      chips.replaceChildren(...keysOf(a.cmd).map((k) => h('span.keycap', h('kbd', spoken(k)), h('button', { 'aria-label': `Remove ${spoken(k)} from ${a.name}`, title: 'Remove', onclick: () => setKeys({ [a.cmd]: keysOf(a.cmd).filter((x) => x !== k) }) }, icon('close')))));
      add.textContent = on ? 'Press the keys…' : 'Add';
      add.classList.toggle('main', on);
      add.setAttribute('aria-label', on ? 'Waiting for the keys. Esc cancels.' : `Add a shortcut for ${a.name}`);
      reset.hidden = !s.keys[a.cmd];
    });
    return h('div.opt.slim.keyed', { 'data-words': `${group} shortcut key` }, h('div', a.name), reset, chips, add);
  };
  const keyRows = groups.flatMap((g) => [h('p.group', g.name), ...g.keys.map((a) => keyRow(a, g.name))]);

  // ---- backup

  const pick = h('input', { type: 'file', accept: '.json', hidden: true, onchange: async () => {
    const f = pick.files[0];
    pick.value = '';
    let v;
    try { v = JSON.parse(await f.text()); } catch { /* told below */ }
    if (v?.app !== 'Oxide' || typeof v.settings !== 'object') return toast('That is not a settings file from Oxide');
    const was = structuredClone(s);
    const r = await call('settings.import', { settings: v.settings, code: code.checked });
    const NAMES = { shield: 'ad blocking off', cosmetic: 'hiding ads off', block_popups: 'pop-up blocking off', ext_updates: 'extension updates off', updates: 'updates of Oxide off', update_lists: 'filter updates off', ask_download: 'not asking where to save', strip_params: 'keeping tracking codes', gpc: 'no privacy signal', click_ads: 'ads that open tabs', shield_allow: 'sites without ad blocking', popup_allow: 'sites that may open tabs', home: 'a file as home page',
      cookie_notices: 'leaving cookie notices alone', cookie_off: 'sites where cookie notices stay', hidden: 'things hidden on pages', ui_css: 'your own CSS', shield_custom: 'your own filters', search_custom: 'your own search engine', search_suggest: 'the address for search ideas', suggest_live: 'search ideas while typing', search_words: 'words for searching sites' };
    const left = r.lowered.map((k) => NAMES[k] || k).join(', ');
    toast(`${r.applied} settings imported${left ? `. Left out, because a file from someone else could do harm with it: ${left}. Tick the box to take that too` : ''}`, 'Undo', () => call('settings.import', { settings: was, code: true }));
  } });
  const code = h('input', { type: 'checkbox' });
  const save = () => {
    const { ntp_picture, download_dir, ...rest } = s;
    const a = h('a', { href: URL.createObjectURL(new Blob([JSON.stringify({ app: 'Oxide', version: 1, settings: rest }, null, 2)], { type: 'application/json' })), download: 'oxide-settings.json' });
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 10000);
  };
  const calm = () => { clearTimeout(wipe.timer); wipe.sure = false; wipe.classList.remove('sure'); wipe.textContent = 'Reset all settings'; };
  const wipe = h('button.btn.danger', { onclick: () => {
    if (!wipe.sure) {
      wipe.sure = true;
      wipe.classList.add('sure');
      wipe.textContent = 'Reset everything?';
      wipe.timer = setTimeout(calm, 4000);
      return;
    }
    calm(); // a further click must ask again, or Undo would only bring back the defaults
    const was = structuredClone(s);
    call('settings.import', { settings: d.defaults, code: true });
    toast('All settings are back to how they came', 'Undo', () => call('settings.import', { settings: was, code: true }));
  } }, 'Reset all settings');

  const css = h('textarea.input.tall', { spellcheck: false, placeholder: '.tab.on { font-weight: 600; }', 'aria-label': 'Your own CSS', onchange: () => {
    if (new TextEncoder().encode(css.value).length > 65536) return toast('Not saved: up to 64 KB of CSS fit');
    set('ui_css', css.value);
    toast('Styles saved');
  } });
  sync.push(() => { if (document.activeElement !== css) css.value = s.ui_css; });

  // ---- the page

  /** A row that only matters for some choices; it folds open and shut. */
  function more(el) { el.classList.add('more'); return el; }
  const section = (id, title, keys, ...rows) => {
    const reset = h('button.reset', { hidden: true, onclick: () => {
      const was = Object.fromEntries(keys.map((k) => [k, s[k]]));
      put(Object.fromEntries(keys.map((k) => [k, d.defaults[k]])));
      toast(`${title}: back to how it came`, 'Undo', () => put(was));
    } }, 'Reset');
    sync.push(() => { reset.hidden = !keys.some((k) => !same(s[k], d.defaults[k])); });
    const el = h('section', { id }, h('div.title', h('h2', title), reset), ...rows);
    el.title2 = title;
    return el;
  };

  const sideSmall = more(toggle('side_small', 'Show only icons', 'The strip gets as narrow as an icon.'));
  const sideWidth = more(slider('side_width', 'Width of the strip', 'You can also drag its edge.', 140, 480, 10, ' px'));
  const topWidth = more(slider('tab_width', 'Widest tab', null, 120, 320, 10, ' px'));
  sync.push(() => {
    const side = s.tabs_place === 'side';
    sideSmall.hidden = !side;
    sideWidth.hidden = !side || s.side_small;
    topWidth.hidden = side;
  });

  const sections = [
    section('look', 'Look', ['theme', 'palette', 'accent', 'density', 'ui_size', 'motion'],
      choose('theme', 'Appearance', 'Also tells websites which look you prefer.', [['auto', 'Match Windows'], ['light', 'Light'], ['dark', 'Dark']], false, 'dark mode night'),
      wide('Color theme', 'Private windows keep their own purple, so you can always tell them apart.', palettes), tintRow, themeRow,
      wide('Accent color', null, h('div.line', accents, own), fitted),
      choose('density', 'Spacing', null, [['compact', 'Compact'], ['normal', 'Normal'], ['roomy', 'Roomy']]),
      choose('ui_size', 'Size of toolbar and menus', 'The size of pages is set under Tabs and pages.', [[90, '90%'], [100, '100%'], [110, '110%'], [125, '125%'], [150, '150%']], true),
      choose('motion', 'Animations', 'Match Windows turns them off if Windows is set to show none.', [['auto', 'Match Windows'], ['off', 'Off'], ['quick', 'Quick'], ['normal', 'Normal'], ['relaxed', 'Relaxed']], false, 'motion speed smooth')),

    section('tabs', 'Tabs', ['tabs_place', 'side_small', 'side_width', 'tab_shape', 'tab_width'],
      choose('tabs_place', 'Where tabs are', 'At the side there is room for the names of many tabs.', [['top', 'On top'], ['side', 'At the side']], false, 'vertical sidebar'),
      sideSmall, sideWidth, wide('Shape', null, shapes), topWidth),

    section('toolbar', 'Toolbar', ['toolbar', 'home', 'bookmarks_show'],
      wide('Buttons', 'From left to right. The menu always stays at the end.', buttons),
      opt('Home page', 'Opens with the Home button.', home),
      choose('bookmarks_show', 'Bookmarks bar', null, [['always', 'Always'], ['newtab', 'Only on the new tab page'], ['never', 'Never']])),

    section('newtab', 'New tab page', ['ntp_bg', 'ntp_color', 'ntp_color2', 'ntp_dim', 'ntp_head', 'ntp_name', 'ntp_blocked', 'ntp_sites', 'ntp_rows', 'ntp_hidden'],
      stage, backs, colorRow, ready, pictureRow, dimRow,
      choose('ntp_head', 'At the top', null, [['name', 'Oxide'], ['clock', 'Clock'], ['greeting', 'Greeting'], ['both', 'Clock and greeting'], ['none', 'Nothing']]), nameRow,
      choose('ntp_sites', 'Shortcuts', 'Add, change and drag them on the page itself.', [['mixed', 'Mine and often visited'], ['pinned', 'Only mine'], ['none', 'None']]),
      choose('ntp_rows', 'Rows of shortcuts', null, [[1, 'One'], [2, 'Two'], [3, 'Three']], true), hiddenRow,
      toggle('ntp_blocked', 'Show how much was blocked')),

    section('general', 'Tabs and pages', ['startup', 'sleep_minutes', 'zoom', 'dark_pages', 'dark_off', 'light_video'],
      row('Default browser', ' ', makeUsual, undoUsual),
      choose('startup', 'When Oxide starts', null, [['restore', 'Reopen my last tabs'], ['newtab', 'Open a new tab']]),
      choose('sleep_minutes', 'Put unused tabs to sleep', 'Frees memory. Pinned tabs and tabs playing sound stay awake.', [['0', 'Never'], ['5', 'After 5 minutes'], ['20', 'After 20 minutes'], ['60', 'After an hour']], true, 'memory'),
      choose('zoom', 'Zoom for all pages', 'A site you zoom yourself keeps its own size.', [75, 80, 90, 100, 110, 125, 150, 175, 200].map((n) => [n, `${n}%`]), true, 'text size larger'),
      toggle('dark_pages', 'Darken websites that are always light', 'While Oxide itself is dark. Turn it off for one site in the menu left of its address.', 'dark mode night'),
      stay,
      toggle('light_video', 'Less work for the graphics card on YouTube', 'Leaves out the glow and the round corners around the video on its own page. The video itself stays the same. Reload a page to see the change.', 'gpu ambient mode video performance battery')),

    section('reading', 'Reading view', ['read_size', 'read_width', 'read_font', 'read_paper'],
      h('p.muted', 'Shows an article without everything around it. Use the book button in the toolbar, or its shortcut.'),
      slider('read_size', 'Text size', null, 14, 32, 1, ' px'),
      slider('read_width', 'Letters per line', null, 45, 100, 1, ''),
      choose('read_font', 'Letters', null, [['serif', 'With serifs'], ['sans', 'Without serifs']]),
      choose('read_paper', 'Paper', null, [['page', 'Like Oxide'], ['light', 'Light'], ['sepia', 'Sepia'], ['dark', 'Dark']])),

    section('keys', 'Keyboard shortcuts', ['keys'],
      h('p.muted', 'Ctrl+1 to Ctrl+8 go to that tab, unless you use them for something else.'), ...keyRows),

    section('search', 'Search', ['search', 'search_custom', 'search_suggest', 'search_words', 'complete', 'suggest_live'],
      choose('search', 'Search engine', null, [...d.engines.map((e) => [e.id, e.name]), ['custom', 'Custom']]),
      custom,
      toggle('complete', 'Finish addresses while I type', 'From your own history and bookmarks.'),
      toggle('suggest_live', 'Show search ideas while I type', 'Sends what you type to the search engine as you type it. Never in private windows, and never text that looks like an address.', 'suggestions autocomplete'),
      wide('Search one site directly', 'Type the word, a space and what you look for: “@w rust” searches Wikipedia.', words, addWord)),

    section('blocking', 'Ad and tracker blocking', ['shield', 'cosmetic', 'strip_params', 'click_ads', 'block_popups', 'cookie_notices', 'cookie_off', 'update_lists', 'shield_allow', 'popup_allow', 'shield_custom', 'hidden'],
      toggle('shield', 'Block ads and trackers', `${count(d.blocked, 'request')} blocked so far.`),
      toggle('cosmetic', 'Hide leftover ad boxes', 'Removes the empty spaces and labels that blocked ads leave behind.'),
      toggle('strip_params', 'Remove tracking codes from links', 'Drops parts such as utm_source and fbclid before a page opens.'),
      choose('click_ads', 'Ads that open a tab when you click', 'Strict lets only links you can see open another site in a new tab. Some buttons may stop working.', [['off', 'Allow'], ['standard', 'Block'], ['strict', 'Strict']]),
      toggle('block_popups', 'Block pop-ups', 'Windows a page opens without any click or key press.'),
      toggle('cookie_notices', 'Answer cookie notices with “no”', 'Presses the button that refuses, or hides the notice. It never presses the one that accepts.'),
      toggle('update_lists', 'Keep filter lists up to date', 'Downloads them from easylist.to every four days.'),
      lists,
      h('div.line', h('button.btn', { onclick: () => tell('shield.update') }, 'Update now'), status),
      wide('Sites where blocking is off', null, hostList('shield_allow', 'Sites where blocking is off')),
      wide('Sites that may open any tab or pop-up', null, hostList('popup_allow', 'Sites that may open tabs')),
      keep,
      mineBox,
      wide('Your own filters', 'One per line, in the same format as Adblock Plus and EasyList.', rules)),

    section('privacy', 'Privacy', ['passwords', 'gpc', 'ask_notify'],
      toggle('passwords', 'Offer to save passwords and fill in forms'),
      toggle('gpc', 'Ask sites not to sell or share my data', 'Sends the Global Privacy Control signal. Some regions require sites to honor it.'),
      toggle('ask_notify', 'Let sites ask to send notifications', 'When off, sites are refused without bothering you.'),
      permBox),

    section('clear', 'Clear browsing data', [],
      h('div.wide', h('div.checks', picks.map((p) => h('label', p.el, p.name))), h('div.line', range, clear), forAll)),

    section('downloads', 'Downloads', ['ask_download'],
      h('div.opt', h('div', h('div', 'Save files to'), folder), h('button.btn', { onclick: () => tell('downloads.folder') }, 'Change')),
      toggle('ask_download', 'Ask where to save each file')),

    section('extensions', 'Extensions', ['ext_updates'],
      toggle('ext_updates', 'Keep extensions up to date', 'Checks the Chrome Web Store once a day. An update that wants more access waits for you. When this is off, Oxide still asks once a day whether the store warns of one of your extensions, but installs nothing.'),
      row('Installed extensions', null, h('button.btn', { onclick: () => tell('open', { url: 'oxide://extensions/', where: 'here' }) }, 'Manage'))),

    section('import', 'From another browser', [],
      others.length ? row('Sign-ins', 'Copies cookies, so that you stay signed in to websites. If you use another account on one of them in Oxide, sign out there first.', which, bring) : row('Sign-ins', 'No other browser was found on this computer.'),
      others.length > 0 && into,
      how,
      row('Bookmarks and history', null, h('button.btn', { onclick: () => tell('open', { url: 'oxide://bookmarks/', where: 'here' }) }, 'Copy from the Bookmarks page'))),

    section('backup', 'Backup and reset', [],
      row('Save my settings to a file', 'Includes your shortcuts and the sites where blocking is off.', h('button.btn', { onclick: save }, 'Export')),
      row('Bring settings back from a file', 'Tick the box only for a file you made yourself.', h('label.check', code, 'also filters, CSS, search addresses and what lowers protection'), h('button.btn', { onclick: () => pick.click() }, 'Import'), pick),
      row('Start over', 'Your history, bookmarks, passwords and extensions stay.', wipe)),

    section('advanced', 'Advanced', ['ui_css'],
      wide('Your own CSS for the browser', 'For the toolbar, menus and pages of Oxide, not for websites. Colors are named --strip, --surface, --raised, --field, --line, --text, --muted and --accent. It is not used on this page, so you can always undo it here.', css)),

    d.update && section('update', 'Updates', ['updates'],
      ...(d.update.state === 'apart' ? [] : [toggle('updates', 'Keep Oxide up to date', 'Asks GitHub for a new version every four hours. It is used only if it carries the signature of the maker of Oxide.', 'automatic new version')]),
      news),

    section('about', 'About', [], h('img.logo', { src: '/logo.svg', alt: '' }), h('p.muted', `Oxide ${d.version}, running on Chromium engine ${d.engine}. Filter lists by the EasyList authors (easylist.to).`), h('p', { style: 'padding-top:8px' }, h('a', { href: '/licenses.txt', target: '_blank' }, 'Licenses of the parts it is made of'))),
  ].filter(Boolean);
  sections.find((x) => x.id === 'general').querySelector('.opt p').replaceWith(usual);

  after = () => { for (const f of sync) f(); drawNews(); drawSpace(); };
  after();
  for (const el of document.querySelectorAll('.more')) el.getAnimations().forEach((a) => a.finish());

  const none = h('p.empty', { hidden: true }, 'No setting matches.');
  const find = h('input.input', { type: 'search', placeholder: 'Search settings', 'aria-label': 'Search settings', oninput: () => {
    const wordsIn = find.value.toLowerCase().split(/\s+/).filter(Boolean);
    let any = false;
    for (const sec of sections) {
      const whole = wordsIn.length && wordsIn.every((w) => sec.title2.toLowerCase().includes(w));
      let hit = false;
      for (const r of sec.querySelectorAll(':scope > .opt, :scope > .wide, :scope > p, :scope > .line, :scope > .stage, :scope > div:not(.title)')) {
        const text = `${r.textContent} ${r.dataset.words || ''}`.toLowerCase();
        const ok = !wordsIn.length || whole || wordsIn.every((w) => text.includes(w));
        r.classList.toggle('nohit', !ok);
        hit ||= ok && !r.hidden;
      }
      sec.classList.toggle('nohit', !hit);
      any ||= hit;
    }
    none.hidden = any;
  } });
  shell('Settings', find, sections, none);
  for (const el of document.querySelectorAll('.more')) for (const a of el.getAnimations()) a.finish();

  // The list of sections belongs under "Settings" at the side; the one in view is marked.
  const links = new Map(sections.map((x) => [x.id, h('a.sub', { href: `#${x.id}` }, x.title2)]));
  $('.side a[aria-current]').after(h('div.subs', [...links.values()]));
  let jumping = 0;
  let aim = ''; // the section last asked for: near the end it may not reach the top
  const mark = () => {
    if (performance.now() < jumping) return;
    const line = 120;
    const now = sections.filter((x) => !x.classList.contains('nohit') && x.getBoundingClientRect().top < line).at(-1) || sections[0];
    const end = scrollY + innerHeight > document.documentElement.scrollHeight - 4;
    if (!end) aim = '';
    for (const [id, a] of links) a.classList.toggle('on', id === (end ? aim || 'about' : now.id));
  };
  addEventListener('scroll', mark, { passive: true });
  mark();

  const jump = (smooth) => {
    const to = location.hash && document.getElementById(location.hash.slice(1));
    if (!to) return;
    to.scrollIntoView({ behavior: smooth && rate() ? 'smooth' : 'instant' });
    jumping = performance.now() + (smooth ? 700 : 0);
    aim = to.id;
    for (const [id, a] of links) a.classList.toggle('on', id === to.id);
    if (smooth) play(to.querySelector('h2'), [{ color: 'var(--accent)' }, { color: 'var(--text)' }], 900);
  };
  addEventListener('hashchange', () => jump(true));
  jump(false);

  const again = async () => { d = await call('settings.get'); s = d.settings; folder.textContent = d.downloadDir; after(); };
  refresh.shield = async () => { d = await call('settings.get'); drawLists(); };
  refresh.settings = again;
  refresh.spaces = async () => { await again(); tell('perms.list'); };
  refresh.update = async () => { d = await call('settings.get'); drawNews(); };
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', after);
  listen((m) => {
    if (m.type === 'cleared') { tell('perms.list'); clear.disabled = false; toast(m.ok ? 'Browsing data cleared' : 'Some data could not be cleared'); }
    if (m.type === 'perms') drawPerms(m.list);
    if (m.type === 'key') pressed(m);
  });
}

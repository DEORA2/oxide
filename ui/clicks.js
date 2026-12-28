// Runs in every frame before the page's own scripts. A site may open a tab when it is asked to; ads use any
// press as an excuse. This looks at what was pressed and stops tabs that have nothing to do with it.
(() => {
  'use strict'; // also keeps a page from reading this source through a stack trace
  const cfg = __CONFIG__; // {key, strict, allow, signIn}
  // The page may replace any of these later.
  const { apply } = Reflect;
  const { URL, CustomEvent, performance, navigator, encodeURIComponent: enc, decodeURIComponent: dec, getComputedStyle: styleOf, setTimeout: later, open: nativeOpen, dispatchEvent: nativeSend, addEventListener: nativeListen, MutationObserver: Watcher } = window;
  const chain = location.ancestorOrigins;
  const web = /^https?:$/;
  /** The site that made a page. One made on the spot has an address like `blob:https://site/…`. */
  const maker = (u) => (u.protocol === 'blob:' ? new URL(u.origin) : u);
  const here = maker(location.origin === 'null' ? new URL('about:blank') : location);
  // The site in the address bar. A frame made from text has no list of parents yet when this runs.
  const tries = [() => (self === top ? here : new URL(chain[chain.length - 1])), () => maker(new URL(top.location.href)), () => new URL(document.referrer)];
  let home = { protocol: 'https:', hostname: '' };
  for (const f of tries) { try { home = f(); break; } catch { /* the next one */ } }
  if (!web.test(home.protocol) || cfg.allow.some((h) => home.hostname === h || home.hostname.endsWith(`.${h}`))) return;

  const { observe, disconnect } = Watcher.prototype;
  const detailOf = Object.getOwnPropertyDescriptor(CustomEvent.prototype, 'detail').get;
  const { getBoundingClientRect: rectOf, attachShadow } = Element.prototype;
  const nativeClick = HTMLElement.prototype.click;
  const clock = performance.now;
  const getter = (on, name) => Object.getOwnPropertyDescriptor(on.prototype, name).get;
  const [activation, activeOf, currentOf] = [navigator.userActivation, getter(UserActivation, 'isActive'), Object.getOwnPropertyDescriptor(window, 'event').get];
  const { composedPath } = Event.prototype;
  const now = () => apply(clock, performance, []); // called while a frame reports, when `window.event` names the key

  // ---- addresses

  const site = (host) => {
    const p = host.split('.');
    if (p.length < 3 || /^[\d.]+$|:/.test(host)) return host;
    return p.slice(p.at(-1).length === 2 && /^(co|com|net|org|gov|gob|edu|ac|or|ne|go|nom)$/.test(p.at(-2)) ? -3 : -2).join('.');
  };
  const [homeSite, hereSite] = [site(home.hostname), site(here.hostname)];
  // Short addresses in a page made on the spot count from the site that made it.
  const parse = (u) => { try { const base = document.baseURI; return new URL(u, base.slice(0, 5) === 'blob:' ? here.href : base); } catch { return null; } };
  const plain = (u) => { try { return dec(u); } catch { return u; } };
  /** Where a link really goes, or '' for one that only runs script. */
  const hrefOf = (a) => {
    const raw = a.href?.baseVal ?? a.href;
    const u = raw && parse(raw);
    return u && web.test(u.protocol) && u.href.split('#')[0] !== location.href.split('#')[0] ? u.href : '';
  };
  /** The same for the script's own clicks, where a link to something the page has made counts as well. */
  const aimOf = (a) => {
    const u = !a.hasAttribute('download') && parse(a.href?.baseVal ?? a.href);
    return u?.protocol === 'blob:' ? u.href : hrefOf(a);
  };
  /** Whether a link to `from` can fairly end up at `to`: the same site, or a redirect that names the other one. */
  const leads = (from, to) => {
    const a = from && parse(from);
    if (!a) return false;
    const [x, y] = [site(a.hostname), site(to.hostname)];
    return x === y || plain(a.href).includes(to.hostname) || (x !== homeSite && plain(to.href).includes(a.hostname));
  };
  // Where share buttons lead. Oxide itself needs to know about the ones for signing in and paying.
  const SHARE = ['x.com', 'twitter.com', 'linkedin.com', 'pinterest.com', 'reddit.com', 't.me', 'telegram.me', 'wa.me', 'whatsapp.com', 'discord.com', 'tumblr.com', 'vk.com', 'steamcommunity.com', 'twitch.tv'];
  const among = (list, host) => list.some((k) => host === k || host.endsWith(`.${k}`));
  const signIn = (host) => among(cfg.signIn, host);
  const known = (host) => signIn(host) || among(SHARE, host);

  // ---- what was pressed

  const CONTROLS = `a,button,input,select,textarea,summary,label,option,[contenteditable],[tabindex]:not([tabindex="-1"]),${['button', 'link', 'menuitem', 'tab', 'option', 'switch', 'checkbox', 'row', 'gridcell', 'treeitem'].map((r) => `[role=${r}]`)}`;
  const PICTURES = 'img,svg,video,canvas,picture,input,select,textarea,iframe,object,embed';
  const floor = (n) => !n || n === document.body || n === document.documentElement;
  const faint = (c) => c === 'transparent' || +(/^rgba\(.*, ([\d.]+)\)$/.exec(c)?.[1] ?? 1) < 0.05;
  const unpainted = (s) => faint(s.backgroundColor) && s.backgroundImage === 'none' && (s.maskImage || 'none') === 'none';
  const seeThrough = (el) => { for (let n = el, o = 1; n; n = n.parentElement) if ((o *= +styleOf(n).opacity) < 0.1) return true; return false; };
  /** Whether there is anything to see in a picture. Links over a page are sometimes filled with an empty one. */
  const shows = (n) => !seeThrough(n) && (n.localName !== 'img' || n.naturalWidth > 2 || !unpainted(styleOf(n)) || (!n.naturalWidth && !!n.alt));
  const drawn = (s) => s.content !== 'none' && s.content !== 'normal' && (s.content !== '""' || !unpainted(s));
  const painted = (n) => !unpainted(styleOf(n)) || drawn(styleOf(n, '::before')) || drawn(styleOf(n, '::after'));
  /** Nothing of this element can be seen. */
  const invisible = (el) => {
    if (seeThrough(el)) return true;
    if (el.textContent.trim() || painted(el) || (el.matches(PICTURES) && shows(el))) return false;
    // Pictures may also be a background or a letter of an icon font, somewhere inside.
    return ![...el.querySelectorAll('*')].slice(0, 60).some((n) => (n.matches(PICTURES) && shows(n)) || (painted(n) && !seeThrough(n)));
  };
  /** An empty link laid over a card, so that all of the card can be pressed. One over a player is a trap. */
  const stretched = (el, r) => {
    const card = el.offsetParent;
    if (el.localName !== 'a' || floor(card) || seeThrough(el)) return false;
    const c = apply(rectOf, card, []);
    const [area, all] = [r.width * r.height, c.width * c.height];
    return all < innerWidth * innerHeight * 0.8 && area > all * 0.8 && area < all * 1.2
      && !!(card.innerText.trim() || card.querySelector('img,picture')) && !card.querySelector('video,iframe,canvas,object,embed');
  };
  /** A link that is little more than a picture shows what it is, however large. */
  const pictured = (a, area) => [...a.querySelectorAll('img')].some((n) => { const b = apply(rectOf, n, []); return b.width * b.height > area * 0.7 && shows(n); });
  // A button may fill its own small frame, so sizes are compared with the browser window.
  const viewArea = () => Math.max(innerWidth * innerHeight, self === top ? 0 : outerWidth * outerHeight);

  const closed = new WeakMap(); // shadow roots the event path does not show
  Element.prototype.attachShadow = new Proxy(attachShadow, {
    __proto__: null, // or the page could add to these through Object.prototype, and get at the real function
    apply(f, me, args) {
      const root = apply(f, me, args);
      if (root.mode === 'closed') closed.set(me, root);
      return root;
    },
  });
  const pathOf = (e) => {
    const path = apply(composedPath, e, []).filter((n) => n.nodeType === 1);
    const inner = closed.get(path[0])?.elementFromPoint(e.clientX, e.clientY);
    return inner && inner !== path[0] ? [inner, ...(inner.parentElement ? [inner.parentElement] : []), ...path] : path;
  };
  const linkIn = (path) => path.find((n) => /^(a|area)$/.test(n.localName) && hrefOf(n));

  let press = null; // what the last press landed on, as it was before the page could react
  let last = null; // the newest event that came from the user
  let moved = 0; // when a pointer or key last did something
  let hostile = -1e9; // when this page last tried it
  // When a frame last sent this page a message, and when this page last lost the keyboard, perhaps to a frame.
  let [heard, blurred] = [-1e9, -1e9];

  const blank = (e) => ({ at: now(), x: e.clientX, y: e.clientY, a: null, link: '', el: null, control: false, kind: 'page', html: '', hide: false, typed: false, keys: false, again: false });
  function look(e) {
    const p = blank(e);
    if (e.type === 'keydown' && e.key !== 'Enter' && e.key !== ' ') { p.typed = true; p.keys = e.ctrlKey || e.altKey || e.metaKey; return p; }
    const path = pathOf(e);
    const link = linkIn(path);
    let el = link || path.find((n) => !floor(n) && n.matches(CONTROLS));
    if (!el) {
      // The outermost element that shows a hand under the pointer. If all of the page does, it means nothing.
      for (const n of path) {
        if (styleOf(n).cursor !== 'pointer') break;
        if (floor(n)) { el = null; break; }
        el = n;
      }
    }
    const it = el || path[0];
    Object.assign(p, { a: link, link: link ? hrefOf(link) : '', el: it, control: !!el, html: el ? el.outerHTML.slice(0, 6000).toLowerCase() : '' });
    if (floor(it)) return p;
    const r = apply(rectOf, it, []);
    const [area, view, position] = [r.width * r.height, viewArea(), styleOf(it).position];
    const above = position === 'fixed' || (position === 'absolute' && floor(it.offsetParent));
    const big = area > view * 0.25;
    if ((above || (big && (el || position === 'absolute'))) && invisible(it) && !(position === 'absolute' && !above && stretched(it, r))) {
      p.kind = 'cover';
      p.hide = true;
    } else if (link) p.kind = area > view * 0.5 && self === top && site(parse(p.link).hostname) !== homeSite && (above || !pictured(link, area)) ? 'page' : 'link';
    else if (el && (area <= Math.max(view * 0.5, 60000) || (/^(canvas|svg)$/.test(it.localName) && position !== 'fixed'))) p.kind = 'control';
    return p;
  }

  // Frames of the same site often work together, so the page around this one has to know what was pressed here.
  const note = `${cfg.key}-press`;
  function share(p) {
    for (let w = self; w !== top; ) {
      w = w.parent;
      try { apply(nativeSend, w, [new CustomEvent(note, { detail: p })]); } catch { return; }
    }
  }
  const told = (e) => { press = { ...apply(detailOf, e, []), at: now() }; last = null; };

  const watch = (e) => {
    if (!e.isTrusted) return;
    last = e;
    try {
      const idle = now() - moved > 1000;
      moved = now();
      if (e.type === 'pointerdown') for (let i = 0; i < window.length && i < 30; i++) cover(window[i]);
      // Should looking fail, because the page has replaced something, the press is on nothing in particular.
      if (e.type === 'pointerdown' || e.type === 'keydown') { press = blank(e); press = look(e); }
      else if (e.type === 'click' || e.type === 'auxclick') {
        if (!press || (idle && now() - press.at > 1000)) press = look(e); // screen readers click without pressing
        press.at = now();
        if (e.type === 'click') keep(press, e);
      } else return;
      share(press);
    } catch { /* a page can hand us anything; the native checks still apply */ }
  };

  // ---- the decision

  const mentions = ({ html }, host) => {
    const name = site(host).split('.')[0];
    return html.includes(host) || (name.length > 2 && html.includes(name));
  };
  const whole = (t) => t === window || floor(t) || t === document;
  /** Whether a library listens to the whole page and passes this event on to the button it belongs to. */
  const passedOn = (el, e) => {
    const at = e.currentTarget;
    if (at === window) return false;
    // React listens on the element it fills. Before version 17 that was always the document.
    if (Object.keys(at).some((k) => k.startsWith('__reactContainer') || (at !== document && k.startsWith('_reactListening')))) return true;
    for (let n = el; n; n = n.parentElement) if (Object.keys(n).some((k) => (at === document && k.startsWith('__reactInternalInstance')) || k === `$$${e.type}` || k === `__${e.type}`)) return true;
    try {
      const $ = window.jQuery;
      return $._data(e.currentTarget, 'events')[e.type].some(({ selector: s }) => s && $(el).closest(s).length > 0 && !$('html,body').is(s));
    } catch { return false; }
  };
  /** The code that runs now was started by a listener that hears every press on the page. */
  const pageWide = () => !!last?.eventPhase && whole(last.currentTarget) && (last.eventPhase === 1 || !passedOn(press?.el, last));
  let late = null; // the press for which such a listener put something off until the click was over
  /** A play button that opens another site is the oldest trick there is. */
  const playLike = (el) => {
    if (/\b(play|watch|stream)\b/i.test(`${el.getAttribute('aria-label') || ''} ${el.title || ''} ${el.getAttribute('class') || ''} ${el.id} ${el.textContent.slice(0, 80)}`)) return true;
    const r = apply(rectOf, el, []);
    return [...document.querySelectorAll('video')].some((v) => { const b = apply(rectOf, v, []); return r.left < b.right && r.right > b.left && r.top < b.bottom && r.bottom > b.top; });
  };

  /** Why a new tab should not open, '' if it may, or 'plain' if it may as long as it stays on this site. */
  function judge(raw) {
    if (!apply(activeOf, activation, [])) return ''; // nobody pressed anything: Oxide has its own rule for that
    const to = raw ? parse(raw) : null;
    const made = !!to && /^(blob|data|javascript):$/.test(to.protocol); // by the page itself, which may well send it on
    if (to && !made && !web.test(to.protocol) && to.protocol !== 'about:') return '';
    const host = to && web.test(to.protocol) ? to.hostname : '';
    const fine = made ? 'plain' : '';
    const p = press && now() - press.at < 6000 ? press : null;
    const wary = cfg.strict || now() - hostile < 60000;
    const wide = pageWide() || late === p;
    // Buttons answer to a click on themselves. Ads listen to the whole page, or do not wait for the click.
    const during = !!last?.eventPhase;
    const early = !!p && during && !/click|key/.test(last.type) && !(/(up|end)$/.test(last.type) && passedOn(p.el, last));
    if (host && site(host) === homeSite) {
      if (p?.kind === 'cover') return 'cover';
      const other = !!p && !p.typed && (p.kind === 'page' || ((wide || early) && p.link.split('#')[0] !== to.href.split('#')[0]));
      return other ? 'plain' : ''; // it may lead on to somewhere else
    }
    if (!p) {
      if (host && known(host)) return '';
      // The press was in a frame of another site, which has to say so. One that only took the keyboard asked for nothing.
      const said = apply(currentOf, window, [])?.type === 'message' || (heard >= blurred && now() - heard < 1000);
      return web.test(here.protocol) && !wary && said ? fine : 'page';
    }
    if (p.kind === 'cover') return 'cover';
    // The press on a sign-in button in a frame of another site is not seen here, only the one before it.
    if (host && !wide && signIn(host)) return '';
    if (p.typed) return (host ? [...document.links].some((l) => l.hostname === host) : p.keys) ? fine : 'page';
    if (host && p.kind === 'link' && leads(p.link, to)) return '';
    if (host && p.control && !p.link && mentions(p, host)) return '';
    if (p.kind === 'page') return 'page';
    if (host && (known(host) || site(host) === hereSite || (p.link && mentions(p, host)))) return '';
    if (!host && during && !early && !whole(last.currentTarget)) return fine; // empty, for the page to fill
    if (p.link) return made && !wide && !early ? fine : 'link';
    if (host && wary) return 'other';
    if (early) return 'early';
    if (wide) return host ? 'page' : 'plain';
    return host && playLike(p.el) ? 'play' : fine;
  }

  // Oxide recognises this address and opens nothing. Reporting uses up the press, which the page may still
  // need for something honest such as full screen, so it waits a moment.
  const tell = (what) => { try { apply(nativeOpen, window, [`https://${cfg.key}.oxide.invalid/?${what}`]); } catch { /* a sandboxed frame may not open anything */ } };
  let reports = [];
  const flush = () => { const r = reports; reports = []; for (const what of r) tell(what); };
  let stopper = null; // what the listener that was stopped last listens to
  function report(why, to) {
    hostile = stopped = now();
    stopper = last?.eventPhase ? last.currentTarget : null;
    reports.push(`why=${why}&to=${enc(to.slice(0, 4000))}&link=${enc((press?.link || '').slice(0, 4000))}`);
    later(flush, 300);
  }

  let [opened, stopped, popped, went, child, leaving] = [-1e9, -1e9, -1e9, -1e9, null, null];
  function block(why, raw) {
    report(why, (raw && parse(raw)?.href) || 'about:blank');
    const p = press;
    if (!p || p.again || why === 'under') return;
    if (p.hide) {
      // Take the cover away and pass the click on to what the user meant.
      p.again = true;
      p.el.style.setProperty('pointer-events', 'none', 'important');
      later(() => { const n = document.elementFromPoint(p.x, p.y); if (n?.click && n !== p.el) apply(nativeClick, n, []); }, last?.type === 'click' ? 0 : 250);
    } else if (p.kind === 'link' && last?.type === 'click' && last.eventPhase && whole(last.currentTarget)) {
      // The ad's listener may have swallowed the click on a real link. If something else did, that was on purpose.
      const [click, at, first] = [last, location.href, last.eventPhase === 1 || !last.defaultPrevented];
      p.again = true;
      queueMicrotask(() => {
        if (first && click.defaultPrevented) later(() => {
          if (location.href !== at || went > p.at) return;
          if (newTab(targetOf(p.a)) || held(click)) apply(nativeOpen, window, [p.link, '_blank', 'noopener']);
          else location.assign(p.link);
        }, 50);
      });
    }
  }

  /** Whether a frame goes by this name: then what is sent there opens no tab. */
  const framed = (name) => {
    for (let w = self; ; w = w.parent) {
      try {
        for (const f of w.document.querySelectorAll('iframe,frame')) {
          let now = f.name;
          try { now = f.contentWindow.name; } catch { /* another site's; the attribute has to do */ }
          if (now === name) return true;
        }
      } catch { /* another site's page */ }
      if (w === top) return false;
    }
  };
  const newTab = (target) => !!target && !/^_(self|top|parent)$/i.test(target) && (/^_blank$/i.test(target) || !framed(target));
  const targetOf = (a) => a.getAttribute('target') || document.querySelector('base[target]')?.getAttribute('target');
  const held = (e) => !!e && (e.ctrlKey || e.metaKey || e.shiftKey || e.button === 1);

  /** Puts a link back that the page changes while it is being clicked, after the last look at it. */
  function keep(p, click) {
    if (!p.a || p.kind !== 'link') return;
    const names = ['href', 'target'];
    const was = names.map((n) => p.a.getAttribute(n));
    const eye = new Watcher(() => {
      const to = parse(hrefOf(p.a));
      if (click.defaultPrevented || !hrefOf(p.a) || leads(p.link, to)) return;
      names.forEach((n, i) => { if (was[i] === null) p.a.removeAttribute(n); else p.a.setAttribute(n, was[i]); });
      report('link', to.href);
    });
    apply(observe, eye, [p.a, { attributes: true, attributeFilter: names }]);
    later(() => apply(disconnect, eye, []), 0);
  }

  // ---- every way to open a tab

  /** `address` gives where a call would open a tab, or undefined if it would not. */
  const guard = (on, name, address, answer) => {
    on[name] = new Proxy(on[name], {
      __proto__: null,
      apply(f, me, args) {
        let why = '', url;
        try { url = address(me, args); why = url === undefined ? '' : judge(url); } catch { why = ''; }
        if (why && why !== 'plain') {
          block(why, url);
          return answer;
        }
        if (url === undefined) return apply(f, me, args);
        if (leaving && now() - leaving.at < 3000 && leaving.press === press) {
          // This page has just sent its own tab to another site and now opens the real thing in a new one.
          // The press was spent on the first, so the real thing takes this tab.
          window.stop();
          block('under', leaving.url);
          leaving = null;
          location.assign(parse(url)?.href ?? location.href);
          return answer;
        }
        opened = now();
        const out = apply(f, me, args);
        child = out;
        if (why === 'plain') tell('why=plain');
        return out;
      },
    });
  };
  const text = (args) => { for (let i = 0; i < args.length && i < 3; i++) if (args[i] !== undefined && args[i] !== null) args[i] = `${args[i]}`; }; // read once: an object could answer differently later
  const opens = (_, args) => { text(args); return args[1] && !newTab(args[1]) ? undefined : args[0] ?? ''; };
  guard(window, 'open', opens, null);
  // A listener that hears every press may also wait for the click to be over before it opens its ad.
  for (const name of ['setTimeout', 'setInterval', 'requestAnimationFrame']) window[name] = new Proxy(window[name], {
    __proto__: null,
    apply(f, me, args) {
      const [go] = args;
      try {
        const p = press;
        if (typeof go === 'function' && p && (late === p || pageWide())) {
          args[0] = function (...a) { const was = late; late = p; try { return apply(go, this, a); } finally { late = was; } };
        }
      } catch { /* as it came, then */ }
      return apply(f, me, args);
    },
  });
  // A frame that was only just made, or that may not run scripts, has a window.open nobody has looked at.
  // The page can still reach one through window[0], but only until the next press.
  const seen = new WeakSet([window.open]);
  const cover = (w) => {
    try {
      if (!w || w === window || seen.has(w.open)) return;
      guard(w, 'open', opens, null);
      seen.add(w.open);
    } catch { /* another site's frame looks after itself */ }
  };
  for (const [name, win] of [['contentWindow', (x) => x], ['contentDocument', (x) => x?.defaultView]]) {
    const d = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, name);
    const get = new Proxy(d.get, { __proto__: null, apply(f, me, args) { const out = apply(f, me, args); cover(win(out)); return out; } });
    Object.defineProperty(HTMLIFrameElement.prototype, name, { ...d, get });
  }
  // Links that are not part of the page skip the listener below.
  const loose = (n, e) => {
    const a = n?.nodeType === 1 && !n.isConnected ? n.closest('a,area') : null;
    return (a && !a.hasAttribute('download') && (newTab(targetOf(a)) || held(e)) && aimOf(a)) || undefined;
  };
  guard(HTMLElement.prototype, 'click', (n) => loose(n));
  guard(EventTarget.prototype, 'dispatchEvent', (n, args) => (args[0]?.type === 'click' ? loose(n, args[0]) : undefined), true);
  const formTo = (f, by) => {
    const target = by?.getAttribute('formtarget') || f.getAttribute('target');
    const to = newTab(target) && parse(by?.getAttribute('formaction') || f.getAttribute('action') || location.href);
    return to ? to.href : undefined;
  };
  guard(HTMLFormElement.prototype, 'submit', (f) => formTo(f));

  const follow = (e) => {
    if (e.defaultPrevented || e.button > 1) return;
    try {
      const a = pathOf(e).find((n) => /^(a|area)$/.test(n.localName) && aimOf(n));
      const to = a && parse(aimOf(a));
      if (!to) return;
      const [opens, own] = [newTab(targetOf(a)) || held(e), site(to.hostname) === homeSite];
      let why = '';
      if (!e.isTrusted) why = opens ? judge(to.href) : '';
      else if (!press) return;
      else if (press.kind === 'cover' && press.el === a) why = own && (!opens || held(e)) ? '' : 'cover';
      else if (own || !web.test(to.protocol)) return;
      else if (press.a !== a) why = opens ? 'link' : '';
      else if (!leads(press.link, to)) why = 'link'; // changed between the press and the click
      else if (press.kind === 'page' && opens && !held(e)) why = 'page';
      if (!why || why === 'plain') return;
      e.preventDefault();
      e.stopImmediatePropagation();
      block(why, to.href);
    } catch { /* as above */ }
  };
  const submitted = (e) => {
    try {
      const to = formTo(e.target, e.submitter);
      const why = to && judge(to);
      if (!why || why === 'plain') return;
      e.preventDefault();
      e.stopImmediatePropagation();
      block(why, to);
    } catch { /* as above */ }
  };
  /** A see-through frame laid over the page would get the press without this page noticing. */
  const uncover = (e) => {
    const f = e.target;
    if (!e.isTrusted || f.localName !== 'iframe') return;
    const r = apply(rectOf, f, []);
    if (r.width * r.height > innerWidth * innerHeight * 0.25 && seeThrough(f)) {
      // One that is only just fading in gets its presses back once it can be seen.
      const was = [f.style.getPropertyValue('pointer-events'), f.style.getPropertyPriority('pointer-events')];
      f.style.setProperty('pointer-events', 'none', 'important');
      const look = () => {
        if (f.isConnected && seeThrough(f)) later(look, 100);
        else if (was[0]) f.style.setProperty('pointer-events', ...was);
        else f.style.removeProperty('pointer-events');
      };
      later(look, 100);
    }
  };

  function arm() {
    // The page may have put its own function in place of this one, which would then see the key.
    const addEventListener = (...args) => apply(nativeListen, window, args);
    for (const t of ['pointerdown', 'mousedown', 'touchstart', 'pointerup', 'mouseup', 'touchend', 'click', 'auxclick', 'dblclick', 'keydown', 'keyup']) addEventListener(t, watch, { capture: true, passive: true });
    for (const t of ['click', 'auxclick']) for (const early of [true, false]) addEventListener(t, follow, early);
    addEventListener('submit', submitted, true);
    addEventListener('pointerover', uncover, true);
    addEventListener(note, told);
    addEventListener('message', (e) => { if (e.isTrusted && e.source && e.source !== window) heard = now(); }, true);
    addEventListener('blur', (e) => { if (e.isTrusted && e.target === window) blurred = now(); }, true);
    addEventListener('popstate', () => { popped = now(); }, true);
  }
  arm();
  // Writing a new document drops every listener.
  for (const name of ['open', 'write', 'writeln']) {
    Document.prototype[name] = new Proxy(Document.prototype[name], { __proto__: null, apply(f, me, args) { const out = apply(f, me, args); if (me === document) arm(); return out; } });
  }

  /** Whether the button itself sends this tab there, after an ad that used the same press was stopped. */
  const byButton = () => press?.kind === 'control' && !press.link && !!last?.eventPhase && !whole(last.currentTarget) && last.currentTarget !== stopper;
  const asked = (host) => known(host) || byButton() || (press?.kind === 'control' && !press.link && mentions(press, host));

  // Tab-under: the new tab shows what you wanted while this one quietly turns into the ad.
  if (self === top) {
    window.navigation?.addEventListener('navigate', (e) => {
      flush();
      went = now();
      const to = parse(e.destination.url);
      if (!e.cancelable || e.navigationType === 'traverse' || !to || !web.test(to.protocol)) return;
      const after = now() - stopped < 3000;
      const go = () => tell(`why=go&link=${enc(to.href.slice(0, 4000))}`); // Oxide would take it for the ad's work
      if (e.userInitiated || site(to.hostname) === homeSite) {
        if (after && (e.userInitiated || byButton())) go();
        return;
      }
      const other = now() - opened < 3000 && !child?.closed;
      const back = now() - popped < 1000 && (press?.at ?? 0) < popped; // Back was pressed and the page answers with an ad
      const meant = !!press?.link && leads(press.link, to);
      // The click is about to open its link in a new tab, and something sends this one elsewhere.
      const swap = !!press?.link && last?.type === 'click' && !!last.eventPhase && !last.defaultPrevented && (newTab(targetOf(press.a)) || held(last));
      if (meant ? false : other || back || swap || (after && !asked(to.hostname))) {
        e.preventDefault();
        block('under', to.href);
        return;
      }
      if (after) go();
      leaving = { at: now(), press, url: to.href };
    });
  }
})();

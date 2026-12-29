// Runs in web pages while Oxide darkens websites that are always light. The engine turns dark letters white, but leaves
// pictures and colors of middling brightness as they are, so what is typed can end up white on white. This finds the
// text boxes where that happens. They get their own look back, or a dark one if there is a picture behind them.
(() => {
  'use strict';
  const { getComputedStyle: styleOf, setTimeout: later } = window;
  const TYPED = 'input:not([type=button],[type=submit],[type=reset],[type=image],[type=checkbox],[type=radio],[type=range],[type=color],[type=file],[type=hidden]),textarea';
  const LIGHT = { 'color-scheme': 'only light' };
  const DARK = { 'background-color': '#1f1f1f', 'background-image': 'none', color: '#ececec', '-webkit-text-fill-color': '#ececec', 'caret-color': '#ececec', 'text-shadow': 'none', 'mix-blend-mode': 'normal' };
  const LEAST = 3; // contrast between letters and what is behind them
  const worn = new Map(); // boxes that were given a look, and their own style before
  const doubted = new WeakSet(); // boxes that looked wrong a moment ago
  const typedIn = new WeakMap(); // when it was last looked at because of a key
  const sizes = new Map(); // of pictures: width and height, or 0 as long as they load

  let [dark, good] = [false, 0]; // the last answer, and until when it is good
  /** Whether the engine is darkening this page now: a page that is light has a white canvas otherwise. */
  const darkened = () => {
    const now = performance.now();
    if (now < good) return dark; // asking changes the page for a moment, which it can notice
    good = now + 5000;
    const e = document.createElement('i');
    e.style.cssText = 'display:none!important;color-scheme:light!important;background-color:canvas!important';
    document.documentElement.append(e);
    const c = styleOf(e).backgroundColor;
    e.remove();
    return dark = c !== 'rgb(255, 255, 255)';
  };

  // ---- colors

  let pen;
  /** Brightness from 0 to 255 as the engine counts it, and opacity. */
  const shade = (text) => {
    let c = /^rgba?\(/.test(text) && text.match(/[\d.]+/g)?.map(Number);
    if (!c) {
      pen ||= new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true });
      pen.clearRect(0, 0, 1, 1);
      pen.fillStyle = text;
      pen.fillRect(0, 0, 1, 1);
      c = [...pen.getImageData(0, 0, 1, 1).data];
      c[3] /= 255;
    }
    return [(c[0] * 299 + c[1] * 587 + c[2] * 114) / 1000, c[3] ?? 1];
  };
  // What the engine makes of a color. It turns letters around if they are dark, and surfaces only if they are very light.
  const letters = (b) => (b < 150 ? Math.min(255, 273 - b) : b);
  const surface = (b) => (b > 205 ? 273 - b : b);
  /** Parts of the page may keep their own look, and pages with a dark one are not touched at all. */
  const own = (s) => /only|dark/.test(s.colorScheme);
  const light = (b) => (b / 255) ** 2.2;
  const contrast = (a, b) => (Math.max(light(a), light(b)) + .05) / (Math.min(light(a), light(b)) + .05);

  // ---- what is behind the letters

  /** Cuts a list at its commas or blanks, but not inside brackets and quotes. */
  const cut = (text, at = ',') => {
    const out = [];
    let [from, deep] = [0, 0];
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (c === '"') { do i = text.indexOf('"', i + 1); while (i > 0 && text[i - 1] === '\\'); if (i < 0) break; }
      else if (c === '(') deep++;
      else if (c === ')') deep--;
      else if (c === at && !deep) { out.push(text.slice(from, i).trim()); from = i + 1; }
    }
    return [...out, text.slice(from).trim()];
  };
  /** A length such as "12px", "50%" or "calc(100% - 4px)". */
  const long = (text, full) => {
    let n = 0;
    for (const [, sign, d, unit] of text.matchAll(/([+-]?)\s*([\d.]+)(%|px)/g)) n += (sign === '-' ? -1 : 1) * d * (unit === '%' ? full / 100 : 1);
    return n;
  };
  /** Width and height of a picture, once it has loaded. */
  const natural = (address, again) => {
    const url = address.match(/^url\("(.*)"\)$/)?.[1];
    if (url && !sizes.has(url)) {
      sizes.set(url, 0);
      const i = new Image();
      i.onload = () => { sizes.set(url, [i.naturalWidth, i.naturalHeight]); again(); };
      i.src = url;
    }
    return sizes.get(url);
  };
  /** Whether one background of `e` lies behind most of the box, and is not just a line or a small sign at its edge. */
  const covers = (e, r, image, size, repeat, place, again) => {
    const [rx, ry = rx] = { 'repeat-x': [true, false], 'repeat-y': [false, true] }[repeat] || repeat.split(' ').map((x) => x !== 'no-repeat');
    if (rx && ry || size === 'cover') return true;
    const area = e.getBoundingClientRect();
    let [w, h] = [area.width, area.height];
    if (size !== 'contain') {
      const [a, b = 'auto'] = cut(size, ' ');
      [w, h] = [a === 'auto' ? 0 : long(a, w), b === 'auto' ? 0 : long(b, h)];
    }
    if (/gradient\(/.test(image)) [w, h] = [w || area.width, h || area.height];
    else if (size === 'contain' || !w || !h) {
      const real = natural(image, again);
      if (!real || !real[0] || !real[1]) return false;
      const by = size === 'contain' ? Math.min(w / real[0], h / real[1]) : w ? w / real[0] : h ? h / real[1] : 1;
      [w, h] = [real[0] * by, real[1] * by];
    }
    const [left, top] = cut(place, ' ');
    const share = (from, length, low, high) => (Math.min(from + length, high) - Math.max(from, low)) / (high - low);
    return (rx || share(area.left + long(left, area.width - w), w, r.left, r.right) >= .6) && (ry || share(area.top + long(top, area.height - h), h, r.top, r.bottom) >= .6);
  };
  /** The layers of an element from the top: brightness and opacity, or null for a picture. */
  const layers = (e, s, r, kept, again) => {
    const as = ([b, a]) => [kept ? b : surface(b), a];
    const out = [];
    for (const x of cut(s.boxShadow)) {
      const n = x.replace(/^[a-z]+\([^)]*\)/, '').match(/-?[\d.]+px/g)?.map(parseFloat);
      if (/inset/.test(x) && n && n[2] + n[3] >= 12) out.push(as(shade(x.match(/^[a-z]+\([^)]*\)/)?.[0] || 'black')));
    }
    if (s.backgroundImage !== 'none') {
      const [all, size, repeat, xs, ys] = [s.backgroundImage, s.backgroundSize, s.backgroundRepeat, s.backgroundPositionX, s.backgroundPositionY].map((x) => cut(x));
      const of = (list, i) => list[i % list.length];
      all.forEach((x, i) => {
        if (x === 'none' || !covers(e, r, x, of(size, i), of(repeat, i), `${of(xs, i)} ${of(ys, i)}`, again)) return;
        if (!/gradient\(/.test(x)) return out.push(null);
        const stops = (x.slice(x.indexOf('(') + 1).match(/(?:rgba?|color|oklab|oklch|lab|lch)\([^()]*\)/g) || []).map(shade).map(as);
        const dense = stops.reduce((n, c) => n + c[1], 0);
        if (dense) out.push([stops.reduce((n, c) => n + c[0] * c[1], 0) / dense, dense / stops.length]);
      });
    }
    out.push(as(shade(s.backgroundColor)));
    return out;
  };
  const above = (e) => e.assignedSlot || e.parentElement || e.getRootNode().host;
  /** The elements behind the start of the text, from the box down. */
  const behind = (box, r) => {
    const [x, y] = [r.left + Math.min(30, r.width / 2), r.top + Math.min(20, r.height / 2)];
    let all = [];
    for (let root = box.getRootNode(); root?.elementsFromPoint; root = root.host?.getRootNode()) all.push(...root.elementsFromPoint(x, y));
    all = [...new Set(all)];
    if (all.includes(box)) return all.slice(all.indexOf(box));
    all = [];
    for (let e = box; e; e = above(e)) all.push(e);
    return all;
  };
  /** How bright it is there, if a picture were white, and whether there is one. */
  const ground = (box, r, kept, again) => {
    let [sum, left] = [0, 1];
    for (const e of behind(box, r)) {
      const s = styleOf(e);
      const wide = e !== box && e.getBoundingClientRect().width >= r.width * .6;
      const picture = wide && (/^(img|video|canvas|svg|iframe|object|embed)$/i.test(e.localName) || ['::before', '::after'].some((p) => {
        const q = styleOf(e, p);
        return !/^(none|normal)$/.test(q.content) && /absolute|fixed/.test(q.position) && /url\(/.test(q.backgroundImage) && q.opacity > .1
          && parseFloat(q.width) >= r.width * .6 && parseFloat(q.height) >= r.height * .6; // not just a small sign
      }));
      for (const l of picture ? [null] : layers(e, s, r, e === box ? kept : own(s), again)) {
        if (!l) return [sum + left * 255, true];
        sum += left * l[1] * l[0];
        left *= 1 - l[1];
        if (left < .04) return [sum, false];
      }
    }
    // A page that wants to stay light is white where it has no color.
    const root = styleOf(document.documentElement).colorScheme;
    return [sum + left * (/only/.test(root) && !/dark/.test(root) ? 255 : 18), false];
  };

  // ---- mending

  /** Gives a box the look that `needs` finds for it, on top of its own style. `needs` can try some on. */
  const dress = (box, needs) => {
    const { style } = box;
    const old = worn.get(box);
    const bare = old ? old.bare : !box.hasAttribute('style');
    let base = style.cssText;
    if (old && base === old.mine) base = old.base;
    else if (old) {
      // The page has changed something meanwhile. Only what is still from here goes.
      for (const [n, mine, ...was] of old.list) {
        if (style.getPropertyValue(n) !== mine) continue;
        if (was[0]) style.setProperty(n, ...was); else style.removeProperty(n);
      }
      base = style.cssText;
    }
    const wear = (look) => {
      style.cssText = base;
      return Object.entries(look).map(([n, v]) => {
        const was = [style.getPropertyValue(n), style.getPropertyPriority(n)];
        style.setProperty(n, v, 'important');
        return [n, style.getPropertyValue(n), ...was];
      });
    };
    const still = { transition: 'none' }; // or the box would glide from one look to the other while it is measured
    let look = {};
    try {
      look = needs((x) => wear({ ...x, ...still }));
      wear({ ...look, ...still });
      void styleOf(box).color;
    } finally {
      const list = wear(look);
      if (worn.size > 50) for (const x of worn.keys()) if (!x.isConnected) worn.delete(x);
      if (list.length) worn.set(box, { base, bare, list, mine: style.cssText }); else worn.delete(box);
      if (bare && !style.cssText) box.removeAttribute('style');
    }
  };
  /** Whether the letters stand out as the box is now. */
  const readable = (box, r, again) => {
    const s = styleOf(box);
    const [ink, seen] = shade(s.webkitTextFillColor);
    if (seen < .3) return true; // something else draws the letters
    return s.mixBlendMode === 'normal' && contrast(own(s) ? ink : letters(ink), ground(box, r, own(s), again)[0]) >= LEAST;
  };
  /** The look for a box that cannot be read as it is. */
  const cure = (box, r, again, tryOn) => {
    const { mixBlendMode, boxShadow, color, webkitTextFillColor } = styleOf(box);
    const picture = ground(box, r, own(styleOf(box)), again)[1];
    if (mixBlendMode === 'normal') {
      tryOn(LIGHT);
      const ink = shade(styleOf(box).webkitTextFillColor)[0]; // as the site made it
      if (picture && ink >= 150) return {}; // made for a dark picture
      if (!picture && readable(box, r, again)) return LIGHT;
    }
    const out = { ...DARK };
    if (/inset/.test(boxShadow)) out['box-shadow'] = 'none';
    if (!box.matches(TYPED) && webkitTextFillColor === color) delete out['-webkit-text-fill-color']; // its parts can have colors of their own
    return out;
  };
  const look = (box) => {
    const r = box.getBoundingClientRect();
    if (r.width < 24 || r.height < 12 || !box.isConnected) return;
    const again = () => calmly(() => look(box));
    if (!worn.has(box)) {
      if (readable(box, r, again)) return doubted.delete(box);
      // Colors pass through others while a page is built or something fades in. Only what lasts counts.
      if (!doubted.has(box)) { doubted.add(box); return later(again, 150); }
    }
    doubted.delete(box);
    if (!darkened()) return undress(box);
    dress(box, (tryOn) => { tryOn({}); return readable(box, r, again) ? {} : cure(box, r, again, tryOn); });
  };
  const undress = (box) => { if (worn.has(box)) dress(box, () => ({})); };
  const calmly = (f) => { try { f(); } catch { /* the page has replaced something this needs */ } };
  const boxOf = (e) => {
    if (e?.matches?.(TYPED)) return e;
    if (!e?.isContentEditable) return null;
    while (e.parentElement?.isContentEditable) e = e.parentElement;
    return e;
  };

  addEventListener('focusin', (e) => calmly(() => {
    const box = boxOf(e.composedPath()[0]);
    if (!box) return;
    if (!darkened()) return undress(box);
    look(box);
    for (const ms of [350, 1000]) later(() => calmly(() => look(box)), ms); // it may change slowly when it is chosen
  }), true);
  addEventListener('input', (e) => calmly(() => {
    const box = boxOf(e.composedPath()[0]);
    if (!box || e.timeStamp - (typedIn.get(box) ?? -1000) < 500) return;
    typedIn.set(box, e.timeStamp);
    if (darkened()) look(box); else undress(box);
  }), true);
  const sweep = () => calmly(() => {
    const all = [...document.querySelectorAll(`${TYPED},[contenteditable]`)].slice(0, 100).filter((e) => { const r = e.getBoundingClientRect(); return r.bottom > 0 && r.top < innerHeight; });
    if (!all.length && !worn.size) return;
    for (const box of worn.keys()) if (!box.isConnected) worn.delete(box);
    if (darkened()) for (const box of new Set([...all.map(boxOf).filter(Boolean), ...worn.keys()])) calmly(() => look(box));
    else for (const box of [...worn.keys()]) calmly(() => undress(box));
  });
  addEventListener('oxide-dark', () => later(() => { good = 0; sweep(); }, 300)); // darkening was turned on or off for the open page
  if (document.readyState === 'complete') later(sweep, 100); else addEventListener('load', () => later(sweep, 200));
})();

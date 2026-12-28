// Animation helpers. Every duration is multiplied by the speed the user chose; at 0 nothing moves.
// The list in the page is always right at once: animations only show how it got there.

const root = document.documentElement;
const OUT = 'cubic-bezier(.2, 0, 0, 1)';
let pace;
export const newPace = () => {
  const v = parseFloat(getComputedStyle(root).getPropertyValue('--pace'));
  pace = v >= 0 ? v : 1;
};
matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change', newPace);
export const rate = () => {
  if (document.hidden) return 0;
  if (pace === undefined) newPace();
  return pace;
};

/** Plays keyframes once. Returns nothing when motion is off. */
export function play(el, frames, ms = 160, easing = OUT) {
  const r = rate();
  return r && el ? el.animate(frames, { duration: ms * r, easing }) : undefined;
}
export const POP = [{ opacity: 0, scale: 0.7 }, { opacity: 1, scale: 1 }];
export const FADE = [{ opacity: 0 }, { opacity: 1 }];
export const RISE = [{ opacity: 0, translate: '0 8px' }, { opacity: 1, translate: '0 0' }];

const seen = (b) => b.right > 0 && b.left < innerWidth && b.bottom > 0 && b.top < innerHeight;

/** Runs `change`, then slides what stayed from where it was on screen to where it belongs, and fades in what is new. */
export function flow(els, change, ms = 180, enter = FADE) {
  if (!rate()) return change();
  const was = new Map(els().map((e) => [e, e.getBoundingClientRect()]));
  change();
  const now = els();
  for (const e of now) e.slide?.cancel();
  const at = now.map((e) => e.getBoundingClientRect());
  now.forEach((e, i) => {
    const [a, b] = [was.get(e), at[i]];
    if (!a) return seen(b) && play(e, enter, ms);
    const [x, y] = [a.left - b.left, a.top - b.top];
    if ((Math.abs(x) >= 1 || Math.abs(y) >= 1) && (seen(a) || seen(b))) e.slide = play(e, [{ translate: `${x}px ${y}px` }, { translate: '0 0' }], ms);
  });
}

/** Takes an element out of its list at once and lets it fade where it stood. `name` replaces its class. */
export function leave(el, layer, name) {
  const [b, p] = [el.getBoundingClientRect(), layer.getBoundingClientRect()];
  const a = seen(b) && play(el, [{ opacity: 1 }, { opacity: 0 }], 110, 'linear');
  if (!a) return el.remove();
  el.slide?.cancel();
  if (name) el.className = name;
  el.inert = true;
  Object.assign(el.style, { position: 'absolute', left: `${b.left - p.left + layer.scrollLeft}px`, top: `${b.top - p.top + layer.scrollTop}px`, width: `${b.width}px`, height: `${b.height}px`, margin: 0, translate: 'none', pointerEvents: 'none' });
  layer.append(el);
  a.onfinish = a.oncancel = () => el.remove();
}

/** Replaces an element's content only when `key` changes; anything but the first content fades in. */
export function swap(el, key, make) {
  if (el.key === key) return;
  const first = el.key === undefined;
  el.key = key;
  el.replaceChildren(...[make()].flat());
  if (!first) play(el.firstElementChild, POP, 130);
}

/**
 * Keeps one element per item. `make(item)` builds it, `update(el, item)` refreshes it. An element whose `sign(item)`
 * changed is built again. What went fades out on `layer`, the rest slides together.
 */
export function keyed(box, items, { id, sign = () => '', make, update, layer = box, gone = 'gone', still = false, enter }) {
  const had = box.kept || new Map();
  const kept = new Map();
  const fresh = [];
  const list = items.map((x) => {
    const k = String(id(x));
    let el = had.get(k);
    if (!el || el.sign !== sign(x)) {
      const old = el;
      el = make(x);
      el.sign = sign(x);
      if (old) { old.replaceWith(el); fresh.push(el); }
    }
    kept.set(k, el);
    return el;
  });
  const first = !box.kept;
  const order = [...kept.keys()].join('\n');
  const place = () => {
    for (const [k, el] of had) if (!kept.has(k)) { if (still || first) el.remove(); else leave(el, layer, gone); }
    let at = box.firstElementChild;
    for (const el of list) {
      while (at?.inert) at = at.nextElementSibling;
      if (at === el) at = at.nextElementSibling; else box.insertBefore(el, at);
    }
  };
  if (first || order !== box.order) { if (first || still) place(); else flow(() => [...box.children].filter((e) => !e.inert), place, 180, enter); }
  box.kept = kept;
  box.order = order;
  if (!first) for (const el of fresh) play(el, FADE, 130);
  if (update) items.forEach((x, i) => update(list[i], x));
  return list;
}

/** Waits until a color change has faded over, calling `f` on every frame. */
export function during(ms, f) {
  const end = performance.now() + ms * rate();
  const step = () => { const more = performance.now() < end; f(!more); if (more) requestAnimationFrame(step); };
  step();
}

// Finds what a right-click meant and outlines it, so the user can hide it for good.
// Runs once per question with the place clicked and how many steps outwards to go. Keeps nothing in the page but the outline.
(([px, py, up, draw]) => {
  const MARK = 'oxide-outline';
  document.querySelector(MARK)?.remove();
  if (!draw) return null;
  let el = document.elementFromPoint(px / devicePixelRatio, py / devicePixelRatio);
  if (!el) return { found: false };
  const root = document.documentElement;
  const usable = (e) => e && e !== root && e !== document.body;
  // Something that fills its parent stands for the parent: hiding only the picture would leave an empty frame.
  const same = (a, b) => { const [x, y] = [a.getBoundingClientRect(), b.getBoundingClientRect()]; return Math.abs(x.width - y.width) < 4 && Math.abs(x.height - y.height) < 4; };
  const outward = (e) => { let p = e.parentElement; while (usable(p) && usable(p.parentElement) && same(p, p.parentElement)) p = p.parentElement; return usable(p) ? p : null; };
  while (usable(el) && usable(el.parentElement) && same(el, el.parentElement)) el = el.parentElement;
  let steps = 0;
  while (steps < up && outward(el)) { el = outward(el); steps++; }
  if (!usable(el)) return { found: false };

  const one = (s) => { try { return document.querySelectorAll(s).length === 1; } catch { return false; } };
  // Names with long numbers or random letters are new on every visit and would never match again.
  const steady = (n) => n.length < 40 && !/\d{3,}|[a-z]\d+[a-z]\d*|[A-Z]\w*[a-z][A-Z]\w*\d/.test(n);
  const part = (e) => {
    const tag = e.localName;
    if (e.id && steady(e.id)) return `#${CSS.escape(e.id)}`;
    const names = [...e.classList].filter(steady).slice(0, 3).map((c) => `.${CSS.escape(c)}`).join('');
    const twins = [...(e.parentElement?.children || [])].filter((s) => s.localName === tag);
    return tag + names + (names && twins.filter((s) => s.matches(tag + names)).length === 1 || twins.length === 1 ? '' : `:nth-of-type(${twins.indexOf(e) + 1})`);
  };
  let sel = '';
  for (let e = el; e && e !== root; e = e.parentElement) {
    sel = sel ? `${part(e)} > ${sel}` : part(e);
    if (one(sel)) break;
  }
  if (!one(sel)) return { found: false };

  const r = el.getBoundingClientRect();
  const m = document.createElement(MARK);
  m.style.cssText = `all:initial;position:fixed;pointer-events:none;z-index:2147483647;box-sizing:border-box;border:3px solid #ff6a2b;border-radius:4px;`
    + `background:#ff6a2b33;left:${r.left}px;top:${r.top}px;width:${r.width}px;height:${r.height}px`;
  root.append(m);
  return { found: true, sel, more: !!outward(el), less: steps > 0 };
})(__ARGS__)

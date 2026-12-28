// Finds the article of a page and gives it back as plain data. Run as one expression; it changes nothing in the page.
// "check" says whether there is one worth a reading view. "read" gives { title, byline, site, date, lang, dir, words, url, image, blocks } or null.
// A block is { t, … }: p, h2, h3, h4, quote, pre and caption have `text`; ul and ol have `items` (and `start`); table has `rows` of
// cells (and `head` when the first row is one); img has src, alt, w, h and `caption`; hr has nothing.
// Text is a list of runs { s, b, i, c, sub, sup, a }, where "\n" in `s` is a line break. A list item is a list of runs that may also hold lists.
((what) => {
  'use strict';
  const read = what.includes('read');
  try {
    // A form field named "children" would hide the form's own, so what is asked of elements goes through the prototypes.
    const { apply } = Reflect;
    const getter = (on, name) => { const f = Object.getOwnPropertyDescriptor(on.prototype, name).get; return (me) => apply(f, me, []); };
    const [first, next, up, value, localName] = [getter(Node, 'firstChild'), getter(Node, 'nextSibling'), getter(Node, 'parentElement'), getter(Node, 'nodeValue'), getter(Element, 'localName')];
    const [getAttr, showing, query, near] = ['getAttribute', 'checkVisibility', 'querySelectorAll', 'closest'].map((k) => Element.prototype[k]);
    const kindOf = getter(Node, 'nodeType');
    const attr = (e, name) => apply(getAttr, e, [name]) || '';
    const all = (e, sel) => Array.prototype.slice.call(e === document ? document.querySelectorAll(sel) : apply(query, e, [sel]));
    const closest = (e, sel) => apply(near, e, [sel]);
    const tag = (e) => localName(e).toLowerCase();
    const tidy = (s) => (s || '').replace(/[\u200b\u00ad]+/g, '').replace(/\s+/g, ' ').trim();
    const { body, documentElement: root } = document;
    if (!body) return read ? null : false;

    // ---- what is never part of the text

    const VOID = new Set('script,style,template,noscript,svg,canvas,select,textarea,input,button,label,option,nav,aside,footer,dialog,menu,object,embed,audio,video,map,progress,meter,datalist,fieldset,search,frameset,head,link,meta'.split(','));
    const ROLES = new Set('navigation,complementary,banner,contentinfo,search,menu,menubar,dialog,alertdialog,alert,toolbar,tablist,tab,listbox,tree,status,tooltip,button'.split(','));
    const INLINE = new Set('a,abbr,acronym,b,bdi,bdo,big,cite,code,data,del,dfn,em,font,i,ins,kbd,mark,nobr,q,rb,rp,rt,ruby,s,samp,small,span,strike,strong,sub,sup,time,tt,u,var,wbr,math'.split(','));
    const part = (list) => new RegExp(`(?:^|[\\s_-])(?:${list})(?=$|[\\s_-]|\\d)`);
    const BAD = part('ads?|adslot|adbox|advert|adverts|advertisements?|advertising|sponsor(?:ed|s)?|promos?|promotions?|outbrain|taboola|share|sharing|sharebar|social|socials|follow-us|comments?|commentlist|disqus|respond|replies|related|recommend(?:ed|ations?)?|recirc|recirculation|'
      + 'more-(?:stories|from|articles|on|posts)|read-(?:more|next|also)|also-(?:like|read)|up-next|trending|popular|most-(?:read|viewed)|newsletters?|subscribe|subscription|signup|sign-up|paywall|regwall|cookies?|consent|gdpr|breadcrumbs?|pagination|pager|post-navigation|prev-next|'
      + 'sidebar|widget-area|site-footer|masthead|navbar|nav|navigation|menu|toolbar|popup|modal|teasers?|tags|tag-list|taglist|keywords|login|visually-hidden|visuallyhidden|sr-only|screen-reader|screen-reader-text|skip-link|noprint|print-only|mw-editsection|reflist|navbox|catlinks|hatnote|metadata|toc|'
      + 'table-of-contents|infobox|ambox|sistersitebox|printfooter|button|btn|cta|donate|donation|feedback|survey|poll|pullquote|pull-quote|author-(?:bio|box|card|info)|about-the-author|bio|jump-link|anchorjs-link|headerlink|permalink|copy-code|line-numbers-rows|gutter|lineno');
    const META = part('byline|author|authors|dateline|timestamp|published|posted-on|pubdate|date|post-meta|entry-meta|article-meta|meta|read-time|reading-time|kicker|eyebrow|category|categories|credits?|section-label');
    const GOOD = part('article|articles?-?body|body|content|entry|main|page|post|story|text|blog|prose|markdown|rich-text|chapter');
    const words = (e) => `${attr(e, 'class')} ${attr(e, 'id')}`.replace(/([a-z])([A-Z])/g, '$1-$2').toLowerCase();
    const isShown = (e) => apply(showing, e, [{ visibilityProperty: true }]);
    const never = (e, name) => VOID.has(name) || ROLES.has(attr(e, 'role').toLowerCase()) || attr(e, 'hidden') === 'hidden';
    /** Left out unless much of the text is in it. */
    const doubtful = (e, name) => (BAD.test(words(e)) && !/^(body|html|article|main|figure|picture|img|pre|tbody|tr|td)$/.test(name)) || attr(e, 'aria-hidden') === 'true';

    // ---- where the text is

    const CJK = /[\u3040-\u30ff\u3400-\u9fff\uac00-\ud7af\u0e00-\u0e7f]/g;
    const weight = (s) => s.length + (s.match(CJK)?.length || 0) * 1.5; // one of these signs says more than one letter
    let strict = true;
    let info; // element → { text, link, prose, count }
    let paras; // blocks with text of their own
    let left;
    const measure = (e, name, link, depth) => {
      const sum = { text: 0, link: 0, prose: 0, count: 0 };
      const mine = { text: 0, link: 0, marks: 0, breaks: 0 }; // the text that belongs to this block and to no block inside it
      if (depth > 400 || --left < 0) return [sum, mine, true];
      let flat = true; // nothing but inline elements inside
      for (let n = first(e); n; n = next(n)) {
        const kind = kindOf(n);
        if (kind === 3) {
          const s = value(n);
          if (s.length < 2 && !s.trim()) continue;
          const w = weight(tidy(s));
          mine.text += w;
          if (link) mine.link += w;
          mine.marks += s.match(/[,;.!?،。、，！？]/g)?.length || 0;
        } else if (kind === 1) {
          const inner = tag(n);
          if (never(n, inner) || (strict && doubtful(n, inner)) || !isShown(n)) continue;
          if (inner === 'br') { mine.breaks++; continue; }
          const inline = INLINE.has(inner);
          const [s, m, f] = measure(n, inner, link || inner === 'a', depth + 1);
          if (inline && f) { mine.text += m.text; mine.link += m.link; mine.marks += m.marks; mine.breaks += m.breaks; } else {
            flat = false;
            sum.text += s.text; sum.link += s.link; sum.prose += s.prose; sum.count += s.count;
            if (inline) { mine.text += m.text; mine.link += m.link; mine.marks += m.marks; }
          }
        }
      }
      if (INLINE.has(name) && depth) return [sum, mine, flat];
      sum.text += mine.text;
      sum.link += mine.link;
      if (mine.text >= 25 && !/^h[1-6]$/.test(name)) {
        const plain = 1 - mine.link / mine.text;
        if (mine.text >= 60 && plain > 0.5) { sum.prose += mine.text * plain; sum.count += 1 + Math.min(mine.breaks >> 1, Math.floor(mine.text / 150)); }
        paras.push([e, (1 + mine.marks + Math.min(mine.text / 100, 3)) * plain]);
      }
      info.set(e, sum);
      return [sum, mine, flat];
    };

    const find = () => {
      info = new Map();
      paras = [];
      left = read ? 200000 : 15000;
      measure(body, 'body', false, 0);
      const scores = new Map();
      for (const [p, score] of paras) {
        for (let e = up(p), level = 0; e && level < 5; e = up(e), level++) {
          if (!info.has(e)) continue;
          if (!scores.has(e)) {
            const w = words(e);
            const name = tag(e);
            scores.set(e, (GOOD.test(w) ? 25 : 0) - (BAD.test(w) ? 25 : 0) + ({ article: 15, main: 8, div: 5, section: 3, td: 3, blockquote: 3 }[name] || (/^(ul|ol|dl|li|dd|dt|th|address)$/.test(name) ? -5 : 0)));
          }
          scores.set(e, scores.get(e) + score / (level < 2 ? level + 1 : level * 3));
        }
      }
      let best = null;
      let top = 0;
      for (const [e, score] of scores) {
        const { text, link } = info.get(e);
        const s = score * (1 - link / Math.max(1, text));
        if (s > top && info.get(e).prose) [best, top] = [e, s];
      }
      if (!best) return null;
      // The rest of the text may lie next to it. Stops before anything that lists several articles.
      for (let p = up(best), n = 0; p && p !== root && n < 8; p = up(p), n++) {
        const [a, b] = [info.get(p), info.get(best)];
        if (!a) continue;
        const several = all(p, 'article').filter((x) => (info.get(x)?.prose || 0) > a.prose * 0.08).length > 1;
        if (several || a.link / a.text > 0.4) break;
        if (a.prose > b.prose * 1.12) best = p;
        if (tag(p) === 'article') { best = p; break; }
      }
      return best;
    };

    let best = find();
    const enough = () => best && info.get(best).prose >= 600;
    if (!enough()) { strict = false; const was = best && info.get(best).prose; const other = find(); if (other && info.get(other).prose > (was || 0) * 1.5) best = other; else { strict = true; best = find(); } }
    if (!best) return read ? null : false;
    const { prose, count, text: allText, link: allLinks } = info.get(best);

    // ---- what the page says about itself

    const meta = (...names) => { for (const n of names) { const s = tidy(document.querySelector(`meta[property="${n}"],meta[name="${n}"],meta[itemprop="${n}"]`)?.getAttribute('content')); if (s) return s; } return ''; };
    const facts = [];
    const gather = (o, depth) => {
      if (!o || typeof o !== 'object' || depth > 4 || facts.length > 40) return;
      if (Array.isArray(o)) { for (const x of o.slice(0, 50)) gather(x, depth + 1); return; }
      facts.push(o);
      gather(o['@graph'], depth + 1);
      gather(o.mainEntity, depth + 1);
    };
    for (const s of all(document, 'script[type="application/ld+json"]').slice(0, 12)) {
      const { textContent } = s;
      if (textContent.length < 300000) try { gather(JSON.parse(textContent.replace(/^\s*(<!--|\/\/<!\[CDATA\[)|(-->|\/\/\]\]>)\s*$/g, '')), 0); } catch { /* not valid, which is common */ }
    }
    const typed = (re) => facts.find((o) => [].concat(o['@type']).some((t) => re.test(t)));
    const story = typed(/(Article|BlogPosting|Report|Review)$/) || {};

    if (!read) {
      const area = info.get(best);
      const cards = all(best, 'h1,h2,h3,h4').filter((h) => info.has(h) && (closest(h, 'a') || (h.querySelector('a[href]:not([href^="#"])')?.textContent.length || 0) > h.textContent.length / 2)).length;
      const several = all(document, 'article').filter((a) => (info.get(a)?.prose || 0) > info.get(body).prose * 0.08).length;
      const need = (location.pathname === '/' && !story['@type'] ? 1800 : 700) * (typed(/^Product$/) || /product/.test(meta('og:type')) ? 3 : 1);
      return prose >= need && count >= 3 && prose / count >= 90 && area.link / area.text < 0.4 && cards < count * 0.4
        && (several < 3 || prose > info.get(body).prose * 0.6) && !best.isContentEditable;
    }

    // ---- title, author, date

    const unescape = (s) => (typeof s === 'string' ? tidy(s.replace(/<[^>]*>/g, '').replace(/&(#x?[\da-f]+|\w+);/gi, (m, n) => (n[0] === '#' ? String.fromCodePoint(Math.min(0x10ffff, +(n[1] === 'x' || n[1] === 'X' ? `0${n.slice(1)}` : n.slice(1)) || 32)) : { amp: '&', quot: '"', apos: "'", lt: '<', gt: '>', nbsp: ' ', ndash: '–', mdash: '—', rsquo: '’', lsquo: '‘', rdquo: '”', ldquo: '“', hellip: '…' }[n] || m))) : '');
    const key = (s) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '');
    const pageTitle = tidy(document.title);
    const site = meta('og:site_name', 'application-name') || unescape([].concat(story.publisher)[0]?.name) || location.hostname.replace(/^www\./, '');
    const textOf = (e) => tidy(e.innerText ?? e.textContent);
    const title = (() => {
      const said = unescape(story.headline) || meta('og:title', 'twitter:title');
      const heads = all(document, 'h1').filter((h) => isShown(h) && !closest(h, 'nav,aside,footer,dialog')).map((h) => [h, textOf(h).replace(/\s*[¶#§🔗]$/u, '')]).filter(([, s]) => s.length > 2 && s.length < 300 && key(s) !== key(site));
      // The heading of the page is what the reader saw, as long as the page calls itself that as well.
      const [a, b] = [key(said), key(pageTitle)];
      const same = heads.find(([, s]) => { const k = key(s); return k && (a.includes(k) || b.includes(k) || (a && k.includes(a))); });
      if (same) return same[1];
      const inside = heads.find(([h]) => best.contains(h));
      if (inside) return inside[1];
      let s = said || pageTitle;
      // "Title | Site": the part in front is the title when the page shows it on a line of its own.
      const shown = new Set((body.innerText || '').split('\n').map(key));
      for (const cut of [' | ', '｜', ' – ', ' — ', ' - ', ' · ', ' :: ', ' » ']) {
        const at = s.lastIndexOf(cut);
        if (at > 2 && (key(s.slice(at)) === key(site) || shown.has(key(s.slice(0, at))) || (at > 12 && s.length - at < s.length * 0.4))) { s = s.slice(0, at); break; }
      }
      return s || (heads[0]?.[1] ?? '');
    })();
    const BY = /^(?:(?:written |posted )?by|von|par|por|di|door|av|af|text:?|autor:?|author:?)\s+/i;
    const byline = (() => {
      const people = [].concat(story.author || []).map((p) => unescape(typeof p === 'string' ? p : p?.name)).filter((s) => s && s.length < 80 && !/^https?:/.test(s));
      if (people.length) return [...new Set(people)].slice(0, 6).join(', ');
      const said = meta('author', 'article:author', 'parsely-author', 'dc.creator', 'byl');
      if (said && !/^https?:/.test(said) && said.length < 120) return said.replace(BY, '');
      for (const e of all(document, '[rel="author"],[itemprop="author"],[class*="byline" i],[class*="author" i]').slice(0, 20)) {
        if (closest(e, '[class*="comment" i],aside,footer,nav') || !isShown(e)) continue;
        const s = textOf(e).replace(BY, '');
        if (s.length > 2 && s.length < 80 && /\p{L}{2}/u.test(s)) return s;
      }
      return '';
    })();
    const date = (() => {
      const times = all(best, 'time[datetime]').concat(all(document, 'main time[datetime],header time[datetime]')).filter((e) => !closest(e, '[class*="comment" i]')).map((e) => attr(e, 'datetime'));
      for (const s of [story.datePublished, story.dateCreated, meta('article:published_time', 'datePublished', 'parsely-pub-date', 'date', 'dc.date', 'pubdate', 'sailthru.date'), ...times.slice(0, 1)]) {
        const d = typeof s === 'string' && s.length > 5 ? new Date(s) : null;
        if (d && d.getFullYear() > 1700 && d.getTime() < Date.now() + 864e5) return /^\d{4}-\d\d-\d\d$/.test(s.trim()) ? s.trim() : d.toISOString();
      }
      return '';
    })();

    // ---- addresses

    const here = location.href.split('#')[0];
    const web = (s) => { try { const u = new URL(s, document.baseURI); return /^https?:$/.test(u.protocol) && u.href.length < 4000 ? u.href : ''; } catch { return ''; } };
    const linkOf = (a) => { const s = attr(a, 'href'); const u = s && web(s); return u && u.split('#')[0] !== here ? u : ''; };

    /** The best file of a srcset: wide enough for a large screen, but not the original for printing. */
    const bestOf = (set) => {
      const found = [...(set || '').matchAll(/(\S*[^,\s])(?:\s+([\d.]+)([wx]))?\s*(?:,|$)/g)].map((m) => ({ src: web(m[1]), n: +(m[2] || 1) * (m[3] === 'w' ? 1 : 1000), w: m[3] === 'w' ? +m[2] : 0 })).filter((c) => c.src).sort((a, b) => a.n - b.n);
      return found.find((c) => c.n >= 1600) || found.at(-1);
    };
    const LAZY = /^data-(?!.*(?:thumb|small|low|blur|placeholder|preview|lqip))[\w-]*(?:src|original|url|image|img|lazy|full)[\w-]*$/;
    const TINY = part('avatar|gravatar|logo|icon|emoji|badge|spacer|pixel|tracking|smiley|sprite|author-image|profile');
    const imageOf = (img) => {
      const list = [];
      const picture = up(img) && tag(up(img)) === 'picture' ? up(img) : null;
      if (picture) for (const s of all(picture, 'source')) { const media = attr(s, 'media'); if (!media || matchMedia(media).matches) list.push(attr(s, 'srcset') || attr(s, 'data-srcset')); }
      list.push(attr(img, 'srcset'), attr(img, 'data-srcset'), attr(img, 'data-lazy-srcset'));
      let hit = list.map(bestOf).find((c) => c && !/^data:|blank\.|placeholder|spacer|1x1/i.test(c.src));
      const plain = [];
      for (const a of Array.prototype.slice.call(img.attributes)) if (LAZY.test(a.name) && !/srcset/.test(a.name) && /^(https?:|\/|\.|[\w-]+\/)\S+$/.test(a.value.trim())) plain.push(a.value.trim());
      const src = attr(img, 'src');
      if (src && !/^data:|blank\.|placeholder|spacer|1x1|lazy.*\.(gif|svg)/i.test(src)) plain.push(src);
      if (!hit && plain.length) hit = { src: web(plain[0]), w: 0 };
      if (!hit?.src) {
        // Some pages keep the picture in a <noscript> beside an empty one.
        const n = next(img) && [next(img), next(next(img))].find((x) => x && kindOf(x) === 1 && tag(x) === 'noscript');
        const m = n && /<img[^>]+?src\s*=\s*["']([^"']+)/i.exec(n.textContent);
        hit = m ? { src: web(m[1].replaceAll('&amp;', '&')), w: 0 } : null;
      }
      if (!hit?.src) return null;
      const r = img.getBoundingClientRect();
      const real = img.naturalWidth > 2 && img.naturalHeight > 2;
      let [w, h] = real ? [img.naturalWidth, img.naturalHeight] : [parseInt(attr(img, 'width'), 10) || r.width, parseInt(attr(img, 'height'), 10) || r.height];
      if ((w && w < 100) || (h && h < 50) || (r.width > 1 && r.width < 80) || TINY.test(words(img)) || (picture && TINY.test(words(picture)))) return null;
      if (hit.w && w) [w, h] = [hit.w, h * hit.w / w];
      return { t: 'img', src: hit.src, alt: tidy(attr(img, 'alt')).slice(0, 1000), w: Math.round(w) || 0, h: Math.round(h) || 0 };
    };

    // ---- turning elements into blocks

    let out = [];
    let cur = [];
    let kindNow = 'p';
    let room = 1.9e6; // what may still be sent, in bytes
    const cost = (s) => s.length + (s.match(/[^\x00-\x7f]/g)?.length || 0) * 2 + 40;
    const plain = (runs) => runs.map((r) => r.s ?? '').join('');
    const say = (s, f) => {
      if (!s || room < 0) return;
      const last = cur.at(-1);
      if (last && last.b === f.b && last.i === f.i && last.c === f.c && last.sub === f.sub && last.sup === f.sup && last.a === f.a) last.s += s;
      else cur.push({ s, ...f });
    };
    /** Runs with the white space a browser would show. */
    const settle = (runs) => {
      let gap = true; // nothing or a space came before
      const done = [];
      for (const r of runs) {
        let s = r.s.replace(/[\u200b\u00ad]+/g, '').replace(/[ \t\r\f]+/g, ' ').replace(/ ?\n ?/g, '\n');
        if (gap) s = s.replace(/^[ \n]+/, '');
        if (!s) continue;
        gap = /[ \n]$/.test(s);
        done.push({ ...r, s });
      }
      while (done.length) {
        const last = done.at(-1);
        last.s = last.s.replace(/[\s]+$/, '');
        if (last.s) break;
        done.pop();
      }
      return done;
    };
    const put = (b) => { room -= 40 + (b.text || b.caption || []).reduce((n, r) => n + cost(r.s) + (r.a?.length || 0), 0); if (room > 0) out.push(b); };
    const flush = () => {
      const runs = settle(cur);
      cur = [];
      if (runs.length) put({ t: kindNow, text: runs });
    };
    const capture = (f) => { const was = [out, cur, kindNow]; [out, cur, kindNow] = [[], [], 'p']; f(); flush(); const got = out; [out, cur, kindNow] = was; return got; };
    const lines = (blocks) => { const runs = []; for (const b of blocks) if (b.text) { if (runs.length) runs.push({ s: '\n' }); runs.push(...b.text); } return runs; };
    const shareOf = (e) => (info.get(e)?.prose || 0) / prose;
    const skip = (e, name) => {
      if (never(e, name) || ((name === 'form' || doubtful(e, name)) && shareOf(e) < 0.35)) return true;
      if (!INLINE.has(name) && META.test(words(e)) && !/^h[1-6]$|^(figure|figcaption|img|picture|article|main)$/.test(name) && !/caption/.test(words(e)) && weight(tidy(e.textContent)) < 250 && !all(e, 'p,img').length) return true;
      return name !== 'span' && !INLINE.has(name) && getComputedStyle(e).position === 'fixed';
    };

    const inside = (e, f, open) => { for (let n = first(e); n && room > 0; n = next(n)) walk(n, f, open); };
    let depth = 0;
    const walk = (n, f, open) => { if (depth > 300) return; depth++; try { step(n, f, open); } finally { depth--; } };
    const STYLES = { b: ['b'], strong: ['b'], i: ['i'], em: ['i'], cite: ['i'], dfn: ['i'], var: ['i'], code: ['c'], kbd: ['c'], samp: ['c'], tt: ['c'], sub: ['sub'], sup: ['sup'] };

    /** `open` is set inside a closed <details>, where everything counts as hidden. */
    function step(n, f, open) {
      const kind = kindOf(n);
      if (kind === 3) return say(value(n).replace(/\s+/g, ' '), f); // a line break in the source is only a space
      if (kind !== 1) return;
      const name = tag(n);
      if (name === 'br') { if (/\n *$/.test(cur.at(-1)?.s || '')) flush(); else say('\n', f); return; }
      if (name === 'iframe') return film(n);
      if (skip(n, name) || (!open && !isShown(n) && name !== 'math')) return;
      if (name === 'math' || /(^|\s)katex(\s|$)/.test(attr(n, 'class'))) {
        const tex = tidy(n.querySelector('annotation')?.textContent) || tidy(attr(n, 'alttext')) || tidy(n.textContent);
        return say(tex.replace(/^\{\\displaystyle (.*)\}$/, '$1'), { ...f, c: true });
      }
      if (INLINE.has(name)) {
        let g = f;
        if (STYLES[name]) g = { ...f, [STYLES[name][0]]: true };
        const style = attr(n, 'style');
        if (style && /font-weight:\s*(bold|[6-9]00)/.test(style)) g = { ...g, b: true };
        if (style && /font-style:\s*italic/.test(style)) g = { ...g, i: true };
        if (name === 'a') { const a = linkOf(n); if (a) g = { ...g, a }; else if (/^[¶#§🔗]$/u.test(tidy(n.textContent))) return; }
        if (name === 'sup' && /(^|\s)reference(\s|$)/.test(attr(n, 'class'))) return;
        if (name === 'rt' || name === 'rp') return;
        if (name === 'q') say('“', g);
        inside(n, g, open);
        if (name === 'q') say('”', g);
        return;
      }
      if (name === 'img' || name === 'amp-img') return picture(n, f);
      if (name === 'picture') { const img = n.querySelector('img'); if (img) picture(img, f); return; }
      flush();
      if (/^h[1-6]$/.test(name) || attr(n, 'role') === 'heading') {
        const level = /^h/.test(name) ? +name[1] : +attr(n, 'aria-level') || 2;
        const blocks = capture(() => inside(n, {}, open));
        for (const b of blocks) if (b.t !== 'p') put(b);
        const runs = lines(blocks.filter((b) => b.t === 'p')).map(({ b, ...r }) => r);
        if (runs.length) put({ t: `h${Math.min(4, Math.max(2, level))}`, text: runs });
      } else if (name === 'hr') { if (out.length && out.at(-1).t !== 'hr') put({ t: 'hr' }); } else if (name === 'pre') {
        const s = code(n).replace(/^\n+|\s+$/g, '');
        if (s) put({ t: 'pre', text: [{ s }] });
      } else if (name === 'ul' || name === 'ol') list(n, name, open); else if (name === 'table') table(n, open);
      else if (name === 'figure') figure(n, open);
      else if (name === 'figcaption' || /(^|[\s_-])caption(?=$|[\s_-])/.test(words(n))) caption(n, open);
      else if (name === 'details') { for (let k = first(n); k; k = next(k)) if (kindOf(k) === 1 && tag(k) === 'summary') { const text = lines(capture(() => inside(k, {}, true))); if (text.length) put({ t: 'h4', text }); } else { walk(k, f, true); } flush(); } else {
        const was = kindNow;
        if (name === 'blockquote') kindNow = 'quote';
        inside(n, name === 'dt' ? { ...f, b: true } : f, open);
        flush();
        kindNow = was;
      }
    }
    function code(e) {
      let s = '';
      for (let n = first(e); n; n = next(n)) {
        if (kindOf(n) === 3) s += value(n);
        else if (kindOf(n) === 1) {
          const name = tag(n);
          if (name === 'br') s += '\n';
          else if (!VOID.has(name) && !doubtful(n, name)) {
            const inner = code(n);
            const block = /^(div|li|p|tr)$/.test(name) || (inner && !inner.endsWith('\n') && getComputedStyle(n).display === 'block');
            s += block && s && !s.endsWith('\n') ? `\n${inner}` : inner;
            if (block && !s.endsWith('\n')) s += '\n';
          }
        }
      }
      return s;
    }
    const WATCH = 'Watch the video on';
    const seen = new Set();
    function picture(img, f) {
      const alt = tidy(attr(img, 'alt'));
      const r = img.getBoundingClientRect();
      if (alt && r.height > 0 && r.height < 40 && r.width < 400 && cur.length) return say(alt, f); // a formula or a sign within a line
      const b = imageOf(img);
      // The same picture in another size is still the same.
      const id = b?.src.replace(/([?&])(?:w|h|q|s|sz|width|height|quality|dpr|fit|crop|resize|auto|format|ssl)=[^&]*/g, '$1');
      if (!b || seen.has(id)) return;
      seen.add(id);
      flush();
      put(b);
    }
    function film(e) {
      const src = web(attr(e, 'src') || attr(e, 'data-src'));
      const m = src && /^https?:\/\/(?:www\.)?(?:(youtube(?:-nocookie)?)\.com\/embed\/([\w-]+)|(player\.vimeo)\.com\/video\/(\d+))/.exec(src);
      if (!m || !isShown(e)) return;
      flush();
      put({ t: 'p', text: [{ s: `${WATCH} ${m[1] ? 'YouTube' : 'Vimeo'}`, a: m[1] ? `https://www.youtube.com/watch?v=${m[2]}` : `https://vimeo.com/${m[4]}` }] });
    }
    function caption(e, open) {
      const text = lines(capture(() => inside(e, {}, open)));
      if (!text.length) return;
      const last = out.at(-1);
      if (last?.t === 'img' && !last.caption) { last.caption = text; if (last.alt === plain(text)) last.alt = ''; } else put({ t: 'caption', text });
    }
    function figure(e, open) {
      const caps = all(e, 'figcaption');
      const at = out.length;
      for (let n = first(e); n; n = next(n)) if (n !== caps[0]) walk(n, {}, open);
      flush();
      if (caps[0] && isShown(caps[0]) && out.length > at) { if (out.at(-1).t !== 'img' || out.at(-1).caption) put({ t: 'caption', text: lines(capture(() => inside(caps[0], {}, open))) }); else caption(caps[0], open); }
      const b = out.at(-1);
      if (b?.t === 'caption' && !b.text.length) out.pop();
    }
    const RELATED = /^(?:read (?:more|also|next)|see also|related|more (?:on|from)|you may also|recommended|don.t miss|also read|further reading:|lire aussi|à lire|mehr zum thema|lesen sie|auch interessant|lees ook|leia (?:também|mais)|lea también|te puede interesar|leggi anche|czytaj (?:też|także|więcej)|läs (?:också|mer)|les også|læs også|関連記事)/i;
    function list(e, name, open) {
      const { text, link } = info.get(e) || {};
      const items = [];
      let fat = false; // its items are small articles, not lines
      const rows = [];
      for (let n = first(e); n; n = next(n)) {
        if (kindOf(n) !== 1) continue;
        const inner = tag(n);
        if (inner !== 'li' && inner !== 'ul' && inner !== 'ol' && inner !== 'div') continue;
        if (skip(n, inner) || (!open && !isShown(n))) continue;
        const blocks = capture(() => (inner === 'li' || inner === 'div' ? inside(n, {}, open) : walk(n, {}, open)));
        if (!blocks.length) continue;
        rows.push(blocks);
        if (blocks.some((b) => !/^(p|ul|ol|quote)$/.test(b.t)) || blocks.filter((b) => b.t === 'p').length > 3) fat = true;
      }
      // Headlines that lead elsewhere, under "Related" or with a picture each.
      const before = out.at(-1);
      const related = before?.text && RELATED.test(plain(before.text));
      if (text && link / text > 0.85 && (related || (fat && rows.length > 1))) { if (related) out.pop(); return; }
      if (fat) { for (const blocks of rows) for (const b of blocks) put(b); return; }
      for (const blocks of rows) {
        const item = [];
        for (const b of blocks) { if (b.text) { if (item.length) item.push({ s: '\n' }); item.push(...b.text); } else item.push(b); }
        room -= item.reduce((s, r) => s + (r.s ? cost(r.s) + (r.a?.length || 0) : 0), 20);
        if (room > 0) items.push(item);
      }
      if (items.length) { const start = parseInt(attr(e, 'start'), 10); put({ t: name, items, ...(name === 'ol' && start > 1 ? { start } : {}) }); }
    }
    function table(e, open) {
      const trs = all(e, 'tr').filter((r) => closest(r, 'table') === e && (open || isShown(r)));
      const cellsOf = (r) => { const c = []; for (let n = first(r); n; n = next(n)) if (kindOf(n) === 1 && /^t[dh]$/.test(tag(n))) c.push(n); return c; };
      const grid = trs.map(cellsOf);
      const wide = Math.max(0, ...grid.map((r) => r.length));
      const heads = grid.length ? grid[0].filter((c) => tag(c) === 'th').length : 0;
      const cells = grid.reduce((s, r) => s + r.length, 0);
      const longest = Math.max(0, ...grid.flat().map((c) => tidy(c.textContent).length));
      // Old pages are laid out with tables. A real one has a head, or many short cells.
      const data = wide > 1 && grid.length > 1 && !all(e, 'table').length && attr(e, 'role') !== 'presentation' && (heads || all(e, 'thead,caption').length || (cells >= 6 && longest < 300));
      if (!data) { for (const r of grid) for (const c of r) { inside(c, {}, open); flush(); } return; }
      const cap = all(e, 'caption')[0];
      if (cap) { const text = lines(capture(() => inside(cap, {}, open))); if (text.length) put({ t: 'caption', text }); }
      const rows = [];
      for (const r of grid.slice(0, 1000)) {
        const row = [];
        for (const c of r.slice(0, 40)) {
          const runs = lines(capture(() => inside(c, {}, open)));
          row.push(runs);
          for (let i = Math.min(20, parseInt(attr(c, 'colspan'), 10) || 1); i > 1; i--) row.push([]);
          room -= runs.reduce((s, x) => s + cost(x.s) + (x.a?.length || 0), 10);
        }
        if (room > 0) rows.push(row);
      }
      if (rows.some((r) => r.some((c) => c.length))) put({ t: 'table', rows, ...(heads && heads === grid[0].length ? { head: true } : {}) });
    }

    inside(best, {}, false);
    flush();

    // ---- what is left over around the text

    const JUNK = /^(?:advertisement|advert|ad|anzeige|werbung|publicité|publicidad|pubblicità|advertentie|reklam[ae]?|sponsored.{0,20}|share(?: this)?(?: article| story| post)?:?|story continues below.*|article continues (?:after|below).*|skip (?:to|past|advertisement).*|loading\W*|comments?|print|save|copy link|\d+ min(?:ute)?s?(?: read)?|image source.*|\d+ comments?)$/i;
    const [titleKey, byKey] = [key(title), key(byline)];
    const linked = (runs) => runs.reduce((s, r) => s + (r.a ? r.s.length : 0), 0) / Math.max(1, plain(runs).length);
    const prosePlain = out.filter((b) => b.t === 'p').map((b) => key(plain(b.text)));
    let started = false;
    let blocks = out.filter((b, i) => {
      if (!b.text) return true;
      const s = plain(b.text).trim();
      const k = key(s);
      if (!k && b.t !== 'pre') return false;
      if (k === titleKey && (/^h[2-4]$/.test(b.t) || !started)) return false;
      if (b.t !== 'pre' && s.length < 90 && JUNK.test(s)) return false;
      if (b.t === 'p' && linked(b.text) > 0.5 && RELATED.test(s)) return false;
      if (b.t === 'quote' && k.length > 30 && prosePlain.some((p) => p.includes(k))) return false; // a sentence of the text, shown large
      if (!started && b.t === 'p' && i < 10 && s.length < 140) {
        // Who and when, which the reading view shows itself.
        if ((byKey && k.includes(byKey) && k.length < byKey.length + 60) || (BY.test(s) && s.length < 80 && !/[.!?]$/.test(s)) || (/\d{4}|\d:\d\d/.test(s) && s.length < 60 && !Number.isNaN(Date.parse(s.replace(/^\D+?(?=\w{3,9} \d|\d)|(?:at|um|à|,)? \d\d?:\d\d.*$/g, '')))) || linked(b.text) === 1 && s.length < 40) return false;
      }
      if (b.t === 'p' && s.length > 140) started = true;
      return true;
    });
    const last = () => blocks.at(-1);
    while (blocks.length && (/^h[r2-4]$/.test(last().t) || (last().t === 'p' && linked(last().text) > 0.9 && plain(last().text).length < 120 && !last().text[0].s.startsWith(WATCH)))) blocks.pop();
    blocks = blocks.filter((b, i) => b.t !== 'hr' || (i > 0 && blocks[i - 1].t !== 'hr'));

    const everything = [];
    const take = (runs) => { for (const r of runs) { if (r.s) everything.push(r.s); if (r.items) r.items.forEach(take); } };
    for (const b of blocks) { if (b.text) take(b.text); if (b.items) b.items.forEach(take); if (b.rows) for (const r of b.rows) r.forEach(take); }
    const total = everything.join(' ');
    const signs = total.match(CJK)?.length || 0;
    const count2 = Math.round((total.replace(CJK, ' ').match(/[\p{L}\p{N}][\p{L}\p{N}'’-]*/gu)?.length || 0) + signs / 2);
    if (count2 < 40 || !blocks.some((b) => b.text && b.t !== 'caption')) return null;
    const lang = [attr(closest(best, '[lang]') || root, 'lang'), attr(root, 'lang'), meta('og:locale').replace('_', '-')].find((s) => /^[a-z]{2,3}(-[a-z\d]{2,8})*$/i.test(s)) || '';
    const cover = [].concat(story.image || [])[0];
    return {
      title: title.slice(0, 500), byline: byline.slice(0, 300), site: site.slice(0, 100), date, lang, dir: getComputedStyle(best).direction === 'rtl' ? 'rtl' : 'ltr',
      words: count2, url: location.href, image: web(meta('og:image', 'twitter:image') || (typeof cover === 'string' ? cover : cover?.url) || ''), blocks,
    };
  } catch { return read ? null : false; }
})('__WHAT__')

// The reading view, drawn from an article that extract.js took out of a page, with the bridge to Rust made up.
// With OXIDE_SHOTS set to a folder it also leaves pictures there to look at.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { each, fill, near, ok, same, sleep, ui, until } from './edge.mjs';

const CSP = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https: http:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
// What Rust writes for the standard colours.
const LOOK = `:root{--strip:#d3d8dd;--surface:#f7f8f9;--raised:#ffffff;--field:#e8ebee;--line:#dce0e4;--text:#1d2125;--muted:#59626b;--accent:#b0451a;--accent-text:#ffffff;--good:#2c7a4b;--bad:#b3261e;--accent-soft:#b0451a1a;}
@media (prefers-color-scheme:dark){:root{--strip:#1a1c1f;--surface:#26292d;--raised:#2e3237;--field:#1b1d20;--line:#393e44;--text:#eceef0;--muted:#a0a8b0;--accent:#ff8e60;--accent-text:#14161a;--accent-soft:#ff8e6026;}}:root{--pace:1}`;
const SKY = (a, b, c) => `<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="900" viewBox="0 0 1600 900"><defs><linearGradient id="s" x2="0" y2="1"><stop stop-color="${a}"/><stop offset=".62" stop-color="${b}"/></linearGradient><linearGradient id="w" x2="0" y2="1"><stop stop-color="${b}"/><stop offset="1" stop-color="${c}"/></linearGradient></defs>
  <rect width="1600" height="900" fill="url(#s)"/><circle cx="1130" cy="470" r="64" fill="#fff4dc" opacity=".9"/><rect y="560" width="1600" height="340" fill="url(#w)"/><path d="M0 560q200-46 420-30t380 22 420-34 380 42z" fill="${c}" opacity=".45"/><path d="M0 640h720v26H0z" fill="${c}"/><path d="M560 640v-250h14v250zM567 396l190 60-3 8-190-52z" fill="${c}"/><path d="M1090 640h80l-8 4h-64zM1070 700h120l-10 5h-100zM1040 780h180l-14 7h-152z" fill="#fff4dc" opacity=".55"/></svg>`;
const STORY = `<!doctype html><html lang="en"><head><title>The crane at the end of the wall | Tidewater Review</title><meta property="og:site_name" content="Tidewater Review">
<script type="application/ld+json">{"@type":"Article","headline":"The crane at the end of the wall","datePublished":"2026-10-18","author":{"name":"Ines Falk"}}</script></head><body><article><h1>The crane at the end of the wall</h1>
<p>The harbour was built in 1874, when the town still lived from herring, and for sixty years nothing about it changed except the names of the boats that lay along the wall. Then the railway came, and with it merchants who had never seen the sea.</p>
<p>They bought sheds on the quay, painted them green, and filled them with coal, timber, and <a href="/machines">machines for farms far inland</a>. What is left today is a wall of granite blocks, each numbered by hand, and a crane that has not moved since the winter of 1962.</p>
<figure><img src="/sky.svg" width="1600" height="900" alt="A crane on a harbour wall at dusk"><figcaption>The old crane in October, seen from the ferry. It has been painted at least eleven times. <span>Photo: Ines Falk</span></figcaption></figure>
<h2>A question of colour</h2><p>The council would like to restore it, but no two members agree on what it looked like. Photographs show it <em>black</em>, <em>red</em>, and, for one summer during the war, striped. “We had the money in the spring,” says the harbour master, “and by the autumn we had four committees.”</p>
<blockquote><p>It was grey. It was always grey. People remember the colour of the sky behind it.</p></blockquote>
<p>In the end a painter settled the matter by scraping a patch the size of a coin and counting the layers underneath, the oldest of which was a grey that nobody had proposed. <strong>He found eleven.</strong> The paint shop mixed it from a formula, <code>RAL 7030</code>, and H<sub>2</sub>O.</p>
<h3>What the numbers say</h3><p>The town keeps careful records of everything the crane ever lifted, and they fill three shelves in the library:</p>
<ul><li>coal, from the north, mostly in the winter months when the roads were closed</li><li>timber, which came back as furniture</li><li>one locomotive, in two halves<ol><li>the boiler first</li><li>the wheels a week later</li></ol></li></ul>
<table><caption>Loads by decade</caption><thead><tr><th>Decade<th>Main cargo<th>Loads<th>Heaviest, t</thead><tr><td>1880s<td>Herring, salt<td>4,120<td>1.5<tr><td>1920s<td>Coal, timber<td>18,960<td>12.0<tr><td>1950s<td>Machines<td>7,204<td>11.8</table>
<p>The last entry is a piano. It was lifted ashore on a still evening in November, and the man at the lever wrote beside it, in pencil, that it had been in tune.</p>
<pre><code>1962-11-04  19:40   piano, upright      0.24 t   calm
1962-11-05  --:--   ice in the harbour, no lifting</code></pre>
<h2>Walking there</h2><p>People still come to look at it. They park by the old weighbridge, walk to the end, and turn round, because there is nowhere else to go, and because the wind usually makes the decision for them. On clear days one can see the lighthouse, eleven miles out, and on very clear days the ship that is always about to arrive.</p><hr><p>Bring a coat.</p></article>`;
const BRIDGE = `(() => { const subs = []; const said = window.said = [];
  Object.defineProperty(window.chrome ||= {}, 'webview', { value: { addEventListener: (n, f) => subs.push(f), postMessage: (m) => { said.push(m); if (m.cmd === 'read.get') setTimeout(() => window.hear({ re: m.id, data: JSON.parse(DATA) })); } } });
  window.hear = (data) => subs.forEach((f) => f({ data })); window.broken = []; addEventListener('securitypolicyviolation', (e) => broken.push(e.violatedDirective + ' ' + e.blockedURI)); })()`;
const bridge = (data) => `window.DATA = ${JSON.stringify(JSON.stringify(data))};${BRIDGE}`;
const SETTINGS = { read_size: 19, read_width: 65, read_font: 'serif', read_paper: 'page' };

export async function run(edge, tabs) {
  const files = { '/': 'reader.html', '/reader.js': 'reader.js', '/reader.css': 'reader.css', '/common.js': 'common.js', '/common.css': 'common.css', '/motion.js': 'motion.js' };
  const type = (f) => ({ html: 'text/html; charset=utf-8', js: 'text/javascript; charset=utf-8', css: 'text/css; charset=utf-8' })[f.split('.').pop()];
  for (const [path, f] of Object.entries(files)) edge.routes.set(`reader.test${path}`, () => [type(f), ui(f), { 'Content-Security-Policy': CSP }]);
  edge.routes.set('reader.test/look.css', ['text/css', LOOK]);
  edge.routes.set('/sky.svg', ['image/svg+xml', SKY('#3d5568', '#d9a27c', '#22313d')]);
  const shots = process.env.OXIDE_SHOTS;
  if (shots) mkdirSync(shots, { recursive: true });

  const size = (t, width, height) => t.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  const [first] = tabs;
  await first.scripts([]);
  await first.show(STORY);
  const article = await first.eval(fill(ui('extract.js'), { __WHAT__: 'read' }));
  const url = await first.eval('location.href');
  const open = async (t, data, { width = 1280, height = 900, scheme = 'light' } = {}) => {
    await size(t, width, height);
    await t.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: scheme }] });
    await t.scripts([bridge(data)]);
    await t.go('/', 'reader.test');
    await until('the reading view', () => t.eval('!!document.querySelector("#app > main")'));
    await sleep(350);
  };
  const lum = `(c) => { const p = document.createElement('canvas').getContext('2d', { willReadFrequently: true }); p.fillStyle = c; p.fillRect(0, 0, 1, 1); const [r, g, b] = [...p.getImageData(0, 0, 1, 1).data].map((v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * r + 0.7152 * g + 0.0722 * b; }`;
  const contrast = `((pairs) => { const l = ${lum}; const s = getComputedStyle(document.documentElement); return pairs.map(([a, b]) => { const [x, y] = [a, b].map((n) => l(s.getPropertyValue('--' + n))); return +((Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)).toFixed(2); }); })([['text', 'surface'], ['muted', 'surface'], ['accent', 'surface'], ['muted', 'field'], ['text', 'field'], ['accent-text', 'accent'], ['muted', 'raised']])`;
  const fine = async (t) => { same(await t.eval('broken'), [], 'what the content security policy stopped'); ok(!t.errors().length, `page errors: ${t.errors()}`); };

  const cases = [
    ['it shows the whole article', async (t) => {
      await open(t, { article, url, settings: SETTINGS });
      same(await t.eval('document.title'), 'The crane at the end of the wall', 'the title');
      same(await t.eval('document.querySelector(".facts").textContent'), `Ines Falk18 October 2026${article.words > 345 ? 2 : 1} min read`, 'who and when');
      same(await t.eval('[...document.querySelector(".text").children].map((e) => e.localName).join(" ")'), 'p p figure h2 p blockquote p h3 p ul figure p pre h2 p hr p', 'the elements');
      same(await t.eval('[document.querySelector(".text a").href, document.querySelector("figure img").referrerPolicy, document.querySelector("figure img").loading, document.querySelectorAll("li ol li").length, document.querySelectorAll("thead th.n").length]'), [`${new URL(url).origin}/machines`, 'no-referrer', 'lazy', 2, 2], 'details');
      const line = await t.eval(`(() => { const p = document.querySelector('.text > p'); const r = document.createRange(); const n = p.firstChild; let [lines, top] = [[], -1]; for (let i = 0; i < n.length; i++) { r.setStart(n, i); r.setEnd(n, i + 1); const y = r.getBoundingClientRect().top; if (y > top + 5) { lines.push(0); top = y; } lines[lines.length - 1]++; } return lines.slice(0, -1).reduce((a, b) => a + b, 0) / (lines.length - 1); })()`);
      near(line, 62, 'characters in a line', 6);
      await fine(t);
    }],
    ['the toolbar changes and saves the settings', async (t) => {
      await open(t, { article, url, settings: SETTINGS });
      const at = (label) => `document.querySelector('[aria-label="${label}"]')`;
      await t.eval(`${at('Larger text')}.click(); ${at('Shorter lines')}.click(); ${at('Letters without serifs')}.click(); ${at('Dark paper')}.click()`);
      same(await t.eval('said.filter((m) => m.cmd === "settings.set").map((m) => m.args)'), [{ read_size: 20 }, { read_width: 60 }, { read_font: 'sans' }, { read_paper: 'dark' }], 'what was saved');
      same(await t.eval(`[getComputedStyle(document.querySelector('article')).fontSize, document.documentElement.dataset.paper, ${at('Dark paper')}.getAttribute('aria-pressed'), ${at('Sepia paper')}.getAttribute('aria-pressed')]`), ['20px', 'dark', 'true', 'false'], 'how it looks');
      await t.eval(`for (let i = 0; i < 20; i++) ${at('Larger text')}.click(); for (let i = 0; i < 20; i++) ${at('Longer lines')}.click()`);
      same(await t.eval(`[said.at(-1).args.read_width, ${at('Larger text')}.disabled, ${at('Longer lines')}.disabled]`), [100, true, true], 'the limits');
      // The line being read stays put when the text changes.
      await t.eval('scrollTo(0, document.querySelectorAll(".text h2")[0].offsetTop - 120)');
      await sleep(150);
      const top = 'document.querySelectorAll(".text h2")[0].getBoundingClientRect().top';
      const was = await t.eval(top);
      await t.eval(`${at('Smaller text')}.click(); ${at('Smaller text')}.click()`);
      near(await t.eval(top), was, 'where the line being read is', 2);
      await t.eval('document.querySelector(".back").click()');
      same(await t.eval('said.at(-1).cmd'), 'read.leave', 'the way back');
      await fine(t);
    }],
    ['settings changed elsewhere arrive', async (t) => {
      await open(t, { article, url, settings: SETTINGS });
      await t.eval(`DATA = JSON.stringify({ article: null, url: '', settings: ${JSON.stringify({ ...SETTINGS, read_paper: 'sepia', read_size: 24 })} }); hear({ type: 'changed', what: 'settings' })`);
      await until('the new paper', () => t.eval('document.documentElement.dataset.paper === "sepia" && getComputedStyle(document.querySelector("article")).fontSize === "24px"'));
    }],
    ['nothing to read', async (t) => {
      await open(t, { article: null, url, settings: SETTINGS });
      ok(await t.eval('document.body.innerText.includes("There is no article")'), 'it says so');
      await t.eval('document.querySelector(".btn").click()');
      same(await t.eval('said.at(-1).cmd'), 'read.leave', 'the way back');
      if (shots) await t.shot(join(shots, 'nothing.png'));
      await fine(t);
    }],
    ['an article that means harm', async (t) => {
      const bad = { title: '<img src=x onerror=alert(1)>', byline: '<b>me</b>', site: 5, date: 'never', lang: '"><x', dir: 'up', words: 'many', blocks: [{ t: 'p', text: [{ s: '<script>alert(1)</script>', a: 'javascript:alert(1)' }, { s: 'x', a: 'data:text/html,x' }, null, { s: 7 }] }, { t: 'img', src: 'javascript:alert(1)' }, { t: 'img', src: 'http://none.test/gone.png', caption: [{ s: 'gone' }] }, { t: 'script', text: [{ s: 'x' }] }, { t: 'table' }, { t: 'ul' }] };
      await open(t, { article: bad, url: 'javascript:1', settings: SETTINGS });
      same(await t.eval('[document.querySelectorAll("article script, article a, h1 *").length, document.querySelector("h1").textContent]'), [0, bad.title], 'what became of it');
      await until('the missing picture to go', () => t.eval('!document.querySelector("article img") && !document.body.innerText.includes("gone")'));
      await fine(t);
    }],
    ...['light', 'sepia', 'dark', 'page', 'page-dark'].map((name) => [`${name} paper is easy to read`, async (t) => {
      const [paper, dark] = name.split('-');
      await open(t, { article, url, settings: { ...SETTINGS, read_paper: paper } }, { scheme: dark || (paper === 'dark' ? 'light' : 'light') });
      const c = await t.eval(contrast);
      ok(c.every((n) => n >= 4.5) && c[0] >= 7, `contrast ${c}`);
      if (!shots) return;
      await t.shot(join(shots, `${name}.png`));
      await t.eval('scrollTo(0, 1180)');
      await sleep(400);
      await t.shot(join(shots, `${name}-2.png`));
      if (name !== 'light') return;
      await t.eval('scrollTo(0, 1e6)');
      await sleep(400);
      await t.shot(join(shots, 'end.png'));
    }]),
    ['it fits a narrow window', async (t) => {
      await open(t, { article, url, settings: { ...SETTINGS, read_paper: 'light', read_size: 18 } }, { width: 400, height: 860 });
      ok(await t.eval('document.documentElement.scrollWidth <= document.documentElement.clientWidth'), 'nothing sticks out sideways');
      if (shots) await t.shot(join(shots, 'narrow.png'));
      await t.eval('document.querySelector(".more-sets").click()');
      await sleep(250);
      ok(await t.eval('(() => { const r = document.querySelector(".sets").getBoundingClientRect(); return r.width > 200 && r.left >= 0 && r.right <= 400; })()'), 'the settings open inside the window');
      if (shots) await t.shot(join(shots, 'narrow-open.png'));
      await t.eval('document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })); scrollTo(0, 1500)');
      await sleep(400);
      if (shots) await t.shot(join(shots, 'narrow-2.png'));
      await size(t, 1280, 800);
    }],
    ['sans, and print', async (t) => {
      await open(t, { article, url, settings: { ...SETTINGS, read_font: 'sans', read_paper: 'dark', read_width: 80, read_size: 17 } });
      if (shots) await t.shot(join(shots, 'sans.png'));
      await t.send('Emulation.setEmulatedMedia', { media: 'print' });
      same(await t.eval('[getComputedStyle(document.querySelector(".bar-top")).display, getComputedStyle(document.body).backgroundColor]'), ['none', 'rgb(255, 255, 255)'], 'on paper');
      if (shots) await t.shot(join(shots, 'print.png'));
      await t.send('Emulation.setEmulatedMedia', { media: '' });
    }],
  ];
  const bad = await each(tabs, cases, (t, [, check]) => check(t));
  return [cases.length, bad];
}

// Volume of single tabs, cookie notices, the reading view and shortcuts of one's own.
import { execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep, until } from './browser.mjs';
import { suite } from './kit.mjs';

const SOUND = '<audio id="a" src="data:audio/wav;base64,UklGRiQAAABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YQAAAAA="></audio>';
const NOTICE = `<title>Shop</title><h1>Shop</h1><div id="cookie-banner" class="cookie-consent" style="position:fixed;bottom:0;left:0;right:0;padding:20px;background:#fff">
  <p>We use cookies to improve your experience and to show you ads. See our cookie policy.</p><button onclick="said='yes';this.parentNode.remove()">Accept all</button> <button onclick="said='no';this.parentNode.remove()">Reject all</button></div>`;
const TEXT = 'The old mill stood by the river for two hundred years before anyone thought of measuring it, and when they did, they found that it leaned a little further every spring. ';
const STORY = `<title>The leaning mill</title><nav><a href="/a">Home</a> <a href="/b">News</a></nav><article><h1>The leaning mill</h1><p class="byline">By Ada Reed</p>${Array.from({ length: 9 }, (_, i) => `<p>${i + 1}. ${TEXT.repeat(3)}</p>`).join('')}<p>See <a href="/plain?linked">the plans</a> and <a href="javascript:alert(1)">this</a>.</p></article><aside class="sidebar">Buy a mill</aside>`;

suite('extras', 9552, async (b, s, check) => {
  const server = createServer((q, r) => {
    const path = q.url.split('?')[0];
    r.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
    const port = server.address().port;
    r.end(`<!doctype html>${path === '/sound' ? `<title>Sound</title>${SOUND}<iframe src="/inner?near"></iframe><iframe src="http://far.known.test:${port}/outer"></iframe>`
      : path === '/outer' ? `<title>Outer</title>${SOUND}<iframe src="http://deep.evil.test:${port}/inner?deep"></iframe>`
        : path === '/inner' ? `<title>Inner</title>${SOUND}` : path === '/shop' ? NOTICE : path === '/story' ? STORY : '<title>Plain</title>'}`);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const at = (host, path) => `http://${host}:${server.address().port}${path}`;
  await b.start({ map: ['MAP *.known.test 127.0.0.1', 'MAP *.evil.test 127.0.0.1', 'MAP *.shop.test 127.0.0.1'] });
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");
  const menu = () => b.menu.eval("document.querySelector('#root').innerText");

  // ---- volume. A world of its own sees what is really set, not what the page is told.
  await b.go(at('www.shop.test', '/sound'));
  const main = await b.page(at('www.shop.test', '/sound'));
  const real = async (page) => {
    const { frameTree } = await page.send('Page.getFrameTree');
    const out = [];
    const each = async (f) => {
      const { executionContextId } = await page.send('Page.createIsolatedWorld', { frameId: f.frame.id });
      out.push((await page.send('Runtime.evaluate', { contextId: executionContextId, expression: "document.querySelector('audio')?.volume" })).result.value);
      for (const c of f.childFrames || []) await each(c);
    };
    await each(frameTree);
    return out;
  };
  const inner = async () => Promise.all((await b.targets()).filter((t) => t.type === 'iframe').map((t) => b.pageOf(t)));
  const levels = async () => { try { return await now(); } catch { return []; } }; // frames that go while asked
  const now = async () => (await Promise.all([main, ...await inner()].map(real))).flat().filter((x) => x !== undefined).map((x) => Math.round(x * 100));
  await until('frames', async () => (await levels()).length === 4);
  check('every tab starts at full volume', (await levels()).every((x) => x === 100), await levels());
  const id = await b.ui.eval("+document.querySelector('.tab.on').dataset.id || document.querySelector('.tab.on').data.id");
  for (const to of [80, 55, 30]) await b.tell('tab.volume', { id, to });
  const all = async (x) => !!(await until(`${x}%`, async () => { const l = await levels(); return l.length === 4 && l.every((y) => y === x); }, 4000).catch(() => false));
  check('a quieter tab is quieter in every frame', await all(30), await levels());
  check('and its page is told nothing', (await main.eval('a.volume')) === 1, await main.eval('a.volume'));
  await b.cmd('nav.reload');
  await sleep(400);
  check('it stays that way after loading again', await all(30), await levels());
  await b.tell('tab.volume', { id, to: 100 });
  check('and can be made loud again', await all(100), await levels());
  await b.go(at('www.shop.test', '/sound?second'), true);
  const second = await b.page(at('www.shop.test', '/sound?second'));
  const own = async () => (await real(second).catch(() => []))[0]; // its frames may still be loading
  check('other tabs are not touched', !!(await until('its volume', async () => (await own()) === 1, 4000).catch(() => false)), await own());

  // ---- cookie notices
  await b.go(at('www.shop.test', '/shop'));
  const shop = await b.page(at('www.shop.test', '/shop'));
  const said = (page) => until('answer', () => page.eval("typeof said==='string'&&said"), 5000).catch(() => page.eval("document.querySelector('#cookie-banner')?'nothing':'hidden'"));
  check('a cookie notice is answered with no', (await said(shop)) === 'no', await said(shop));
  await b.ui.click('#site');
  await until('menu', async () => (await menu()).includes('cookie notices'));
  await b.menu.eval("[...document.querySelectorAll('.opt')].find((e)=>e.textContent.includes('cookie notices')).querySelector('input').click()");
  await sleep(1500);
  check('it stays on sites you leave out', await shop.eval("!!document.querySelector('#cookie-banner')&&typeof said==='undefined'"), await shop.eval("[!!document.querySelector('#cookie-banner'),typeof said]"));
  await b.tell('focusPage');
  await b.cmd('open.settings');
  const st = await b.page('oxide://settings');
  const off = await until('list', () => st.eval("document.querySelector('[aria-label=\"Sites where cookie notices stay\"]').value.includes('shop.test')"), 3000).catch(() => false);
  check('and Settings lists them', off);
  await st.eval("chrome.webview.postMessage({cmd:'settings.set',args:{cookie_notices:false,cookie_off:[]}})");
  await sleep(200);
  await b.go(at('other.shop.test', '/shop'), true);
  const plain = await b.page(at('other.shop.test', '/shop'));
  await sleep(1500);
  check('and none is touched when this is off', await plain.eval("!!document.querySelector('#cookie-banner')"));

  // ---- reading view
  const nav = () => b.ui.eval("({offered:!document.querySelector('#article').hidden,address:document.querySelector('#url').value})");
  await b.go(at('www.shop.test', '/plain'), true);
  await sleep(900);
  check('the reading view is not offered without an article', !(await nav()).offered);
  await b.go(at('www.shop.test', '/story'));
  check('it is offered for an article', !!(await until('button', async () => (await nav()).offered, 4000).catch(() => false)));
  const story = await b.page(at('www.shop.test', '/story'));
  await story.eval("document.cookie = 'signed=in; path=/'");
  await b.ui.click('#article');
  const reader = await b.page('oxide://reader/');
  const words = await until('article', async () => { const x = await reader.eval("document.body.innerText"); return x.includes('leaning mill') && x; });
  check('it shows the article and nothing around it', words.includes('9. The old mill') && words.includes('Ada Reed') && !words.includes('Buy a mill') && !words.includes('News'), words.slice(0, 300));
  check('the address stays that of the site', (await nav()).address.endsWith('/story') && (await nav()).address.includes('shop.test'), await nav());
  check('script links are gone', await reader.eval("![...document.querySelectorAll('a')].some((a)=>!/^https?:/.test(a.href))"));
  await reader.eval("[...document.querySelectorAll('.kind')].find((e)=>e.dataset.v==='sepia').click()");
  await sleep(300);
  check('its paper is kept', JSON.parse(readFileSync(join(b.dir, 'settings.json'), 'utf8')).read_paper === 'sepia');
  await reader.click('a[href*="linked"]');
  check('links in it work', !!(await until('link', async () => (await active()).url.endsWith('/plain?linked'), 4000).catch(() => false)), await active());
  await b.cmd('nav.back');
  check('Back returns to it', !!(await until('reader', async () => (await active()).url.startsWith('oxide://reader/'), 4000).catch(() => false)) && !!(await until('text', () => reader.eval("document.body.innerText.includes('leaning mill')"), 4000).catch(() => false)));
  const mill = (await active()).id;
  await b.tell('tab.duplicate', { id: mill });
  check('a copy of its tab opens the page itself', !!(await until('copy', async () => (await active()).id !== mill && (await active()).url.endsWith('/story'), 4000).catch(() => false)), await active());
  const twin = await b.page(at('www.shop.test', '/story'));
  const signed = await until('the cookie', () => twin.eval('document.cookie'), 3000).catch(() => '');
  await b.tell('tab.close', { id: (await active()).id });
  await b.tell('tab.activate', { id: mill });
  await until('reader', async () => (await active()).url.startsWith('oxide://reader/'));
  await b.tell('site.clear');
  await sleep(600);
  await b.cmd('page.read');
  check('and it can be left again', !!(await until('page', async () => (await active()).url.endsWith('/story'), 4000).catch(() => false)), await active());

  check('site data deleted in the reading view is that of the website', signed.includes('signed=in') && !(await (await b.page(at('www.shop.test', '/story'))).eval('document.cookie')).includes('signed'), signed);

  // ---- shortcuts
  const F8 = 0x77;
  const send = (vk) => execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(import.meta.dirname, 'press.ps1'), String(b.proc.pid), String(vk)]).toString().trim();
  await b.go('oxide://settings/#keys', true);
  const st2 = await b.page('oxide://settings/#keys');
  const line = (name) => st2.eval(`(()=>{const e=[...document.querySelectorAll('.keyed')].find((e)=>e.firstChild.textContent===${JSON.stringify(name)});return e&&[...e.querySelectorAll('kbd')].map((k)=>k.textContent).join('|')+(e.querySelector('.reset').hidden?'':' changed')})()`);
  const press = (name, label) => st2.eval(`[...document.querySelectorAll('.keyed')].find((e)=>e.firstChild.textContent===${JSON.stringify(name)}).querySelector(${JSON.stringify(label)}).click()`);
  await until('its rows', async () => (await line('Close tab')) !== undefined && (await line('Close tab')) !== null);
  check('Settings lists the shortcuts', (await line('New tab')) === 'Ctrl + T' && (await line('Close tab')) === 'Ctrl + W|Ctrl + F4', [await line('New tab'), await line('Close tab')]);
  await press('Close tab', '.keycap button');
  check('a key can be taken away', !!(await until('gone', async () => (await line('Close tab')) === 'Ctrl + F4 changed', 3000).catch(() => false)), await line('Close tab'));
  await press('Close tab', '.reset');
  check('and brought back', !!(await until('back', async () => (await line('Close tab')) === 'Ctrl + W|Ctrl + F4', 3000).catch(() => false)), await line('Close tab'));
  await press('Close tab', '.btn');
  await sleep(200);
  const to = send(F8);
  check('a new key can be recorded', !!(await until('recorded', async () => (await line('Close tab')) === 'Ctrl + W|Ctrl + F4|F8 changed', 3000).catch(() => false)), [await line('Close tab'), to]);
  await b.go(at('other.shop.test', '/plain'), true);
  await b.page(at('other.shop.test', '/plain'));
  const count = () => b.ui.eval("document.querySelectorAll('.tab').length");
  const had = await count();
  await sleep(300);
  send(F8);
  check('and works on pages', !!(await until('closed', async () => (await count()) === had - 1, 3000).catch(() => false)), [had, await count()]);

  server.closeAllConnections();
  server.close();
});

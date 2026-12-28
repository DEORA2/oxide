import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { suite } from './kit.mjs';
import { drawn, scratch, sleep, until } from './browser.mjs';

const PAGE = `<!doctype html><meta charset="utf-8"><title>Tools</title><style>body{margin:0;font:16px sans-serif}div,p{margin:20px}</style>
<p><a id="link" href="/two?from=menu">A link</a> <input id="field" value="text"></p>
<div id="outer"><div class="promo-box"><b id="promo">Promo</b><i>x</i></div><span id="keep">keep</span></div>
<p id="plain" style="height:40px">plain</p><video id="clip" muted width="160"></video><script>
const c=document.createElement('canvas'),x=c.getContext('2d');setInterval(()=>{x.fillStyle='#'+(Math.random()*4096|0).toString(16).padStart(3,'0');x.fillRect(0,0,300,150)},40);clip.srcObject=c.captureStream();clip.play()</script><div style="height:3000px">tall</div>`;

/** Another website: a page to try things on, search ideas, and a download that breaks off once or until it is mended. */
async function tricks() {
  const hits = [];
  const server = createServer((q, r) => {
    hits.push(q.url);
    if (q.url.startsWith('/ideas')) { r.writeHead(200, { 'Content-Type': 'application/json' }); return r.end(JSON.stringify(['x', ['rust language', 'rust remover']])); }
    if (q.url.startsWith('/broken.bin')) {
      r.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Content-Disposition': 'attachment; filename="broken.bin"', 'Content-Length': 200000 });
      const once = q.url.includes('once');
      if (once ? hits.filter((h) => h === q.url).length > 1 : site.mended) return r.end(Buffer.alloc(200000, 1));
      r.write(Buffer.alloc(50000, 1));
      return setTimeout(() => r.destroy(), 300);
    }
    r.writeHead(200, { 'Content-Type': 'text/html', 'Cache-Control': 'no-store' });
    r.end(q.url.startsWith('/two') ? '<title>Second</title>two' : PAGE);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const site = { hits, mended: false, port: server.address().port, close: () => { server.closeAllConnections(); server.close(); } };
  return site;
}

/** A folder that looks like another browser's. */
function otherBrowser(root) {
  rmSync(root, { recursive: true, force: true });
  const dir = join(root, 'Google', 'Chrome', 'User Data', 'Default');
  mkdirSync(dir, { recursive: true });
  const url = (name, url) => ({ type: 'url', name, url });
  writeFileSync(join(dir, 'Bookmarks'), JSON.stringify({ roots: { bookmark_bar: { children: [url('One', 'https://one.example/'), { type: 'folder', name: 'Trips', children: [url('Two', 'https://two.example/')] }] }, other: { children: [] } } }));
  const db = new DatabaseSync(join(dir, 'History'));
  db.exec('CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER)');
  const add = db.prepare('INSERT INTO urls(url,title,visit_count,typed_count,last_visit_time,hidden) VALUES(?,?,?,0,?,?)');
  const when = (BigInt(Date.now()) + 11644473600000n) * 1000n;
  add.run('https://visited.example/', 'Visited there', 4, when, 0);
  add.run('https://hidden.example/', 'Hidden', 1, when, 1);
  db.close();
}

suite('tools', 9461, async (b, s, check) => {
  const site = await tricks();
  const browsers = scratch('other-browsers');
  otherBrowser(browsers);
  const saved = resolve(scratch('tools-saved'));
  rmSync(saved, { recursive: true, force: true });
  mkdirSync(saved, { recursive: true });
  const root = `http://shop.oxide-site.test:${site.port}`;
  const template = `http://127.0.0.1:${site.port}/find?q=%s`;
  const testKey = `OxideTest${process.pid}`; // never the real places in the registry
  // An earlier version is registered: its command let an address add options.
  const place = `HKCU\\Software\\${testKey}\\Software\\Classes\\OxideHTML\\shell\\open\\command`;
  spawnSync('reg', ['add', place, '/ve', '/d', `"${resolve(b.exe)}" "%1"`, '/f']);
  await b.start({ env: { OXIDE_TEST_BROWSERS: browsers, OXIDE_TEST_KEY: testKey },
    settings: { download_dir: saved, search: 'custom', search_custom: template, search_suggest: `http://127.0.0.1:${site.port}/ideas?q=%s`, ask_notify: false } });
  const tabs = () => b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>t.data)");
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");
  const titled = (t) => until(t, async () => (await active())?.title === t);
  const text = () => b.menu.eval("document.querySelector('#root').innerText");
  const shows = (what) => until(what, async () => { const t = await text(); return t.includes(what) && t; }, 5000).catch(async (e) => { throw new Error(`${e.message}; the menu says ${JSON.stringify((await text()).slice(0, 80))}, the page ${JSON.stringify(await (await b.page(`${root}/`)).eval("[document.visibilityState,...['pointerdown','contextmenu'].map((x)=>performance.eventCounts.get(x))]"))}`); });
  const press = (label) => b.menu.eval(`(()=>{const e=[...document.querySelectorAll('#root button')].find(e=>e.innerText.trim().startsWith(${JSON.stringify(label)}));if(!e)throw new Error('no button '+${JSON.stringify(label)});e.click()})()`);
  let calls = 1e6;
  const ask = (page, cmd, args = {}) => page.eval(`new Promise(d=>{const f=(e)=>{if(e.data.re===${++calls}){chrome.webview.removeEventListener('message',f);d(e.data.data)}};chrome.webview.addEventListener('message',f);chrome.webview.postMessage(${JSON.stringify({ cmd, args, id: calls })})})`);
  const right = async (p, sel) => {
    const at = await p.eval(`(()=>{const r=document.querySelector('${sel}').getBoundingClientRect();return{x:r.x+r.width/2,y:r.y+r.height/2}})()`);
    for (const type of ['mousePressed', 'mouseReleased']) await p.send('Input.dispatchMouseEvent', { type, ...at, button: 'right', clickCount: 1 });
  };
  const gone = () => until('menu gone', async () => (await text()) === '');

  await b.go(`${root}/`);
  await titled('Tools');
  await b.go('oxide://downloads/', true);
  const p2 = await b.page('oxide://downloads/');
  // Each of the browser's pages may only ask for its own things.
  const own = {};
  for (const n of ['settings', 'bookmarks', 'history']) { await b.go(`oxide://${n}/`, true); own[n] = await b.page(`oxide://${n}/`); }
  await b.cmd('tab.1');
  await titled('Tools');
  const p = await b.page(`${root}/`);

  // ---- the page's own menu
  await drawn(p);
  await right(p, '#link');
  check('a right-click on a link offers to open it', /Open link in new tab[^]*Open link in private window[^]*Copy link/.test(await shows('Open link').catch(text)), await text());
  await press('Open link in new tab');
  check('the link opens behind this page', !!(await until('tab', async () => (await tabs()).some((t) => t.url.endsWith('/two?from=menu'))).catch(() => false)) && (await active()).title === 'Tools', await tabs());
  await right(p, '#field');
  await sleep(500);
  check('text fields keep the menu with spelling help', (await text()) === '', await text());
  for (const type of ['keyDown', 'keyUp']) await p.send('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
  await b.ui.eval("chrome.webview.postMessage({cmd:'focusPage',args:{}})");
  await sleep(300);
  await right(p, '#plain');
  await shows('Take a screenshot');
  await b.tell('overlay.hide');
  await gone();
  await right(p, '#plain');
  check('the menu opens again after it was closed', !!(await shows('Take a screenshot').catch(() => false)));

  // ---- screenshots
  await press('Take a screenshot');
  const pngs = () => readdirSync(saved).filter((f) => f.endsWith('.png')).sort();
  const size = (f) => { const d = readFileSync(join(saved, f)); return [d.readUInt32BE(16), d.readUInt32BE(20)]; };
  await until('picture', () => pngs().length === 1);
  await until('note', () => b.ui.eval("/Screenshot saved/.test(document.querySelector('#note').textContent)&&!document.querySelector('#note').hidden"));
  await sleep(1100);
  await b.cmd('page.shotfull');
  await until('second picture', () => pngs().length === 2);
  await until('second note', async () => (await ask(p2, 'downloads.list')).length === 2);
  const sizes = pngs().map(size);
  const [view, whole] = sizes[0][1] < sizes[1][1] ? sizes : [sizes[1], sizes[0]];
  check('screenshots show the screen or the whole page', whole[1] > 3000 && view[1] < 2500 && view[0] > 300, sizes);
  await b.cmd('tab.1');
  await titled('Tools');

  // ---- hiding something
  const seen = (sel) => p.eval(`(()=>{const e=document.querySelector('${sel}');return !!e&&getComputedStyle(e).display!=='none'&&e.getClientRects().length>0})()`);
  const outline = () => p.eval("(()=>{const e=document.querySelector('oxide-outline');return e&&Math.round(e.getBoundingClientRect().width)})()");
  await right(p, '#promo');
  await shows('Hide this element');
  await press('Hide this element');
  await shows('Hide this for good?');
  const small = await outline();
  await press('Bigger');
  const big = await until('a larger outline', async () => { const w = await outline(); return w > small && w; }).catch(outline);
  check('what will be hidden is outlined and can grow', small > 0 && big > small, [small, big]);
  await press('Hide');
  check('it disappears, and only it', !!(await until('hidden', async () => !(await seen('.promo-box'))).catch(() => false)) && (await seen('#keep')) && !(await outline()), [await seen('.promo-box'), await seen('#keep'), await outline()]);
  await p.eval('location.reload()').catch(() => {});
  await sleep(700);
  check('it stays hidden after a reload', !(await seen('.promo-box')) && (await seen('#keep')));
  await b.ui.click('#shield');
  await shows('You hid 1 thing');
  await press('Show again');
  check('the shield menu brings it back', !!(await until('shown', () => seen('.promo-box')).catch(() => false)));
  await right(p, '#promo');
  await shows('Hide this element');
  await press('Hide this element');
  await shows('Hide this for good?');
  await press('Cancel');
  await gone();
  check('cancelling removes the outline', !!(await until('no outline', async () => (await outline()) === null).catch(() => false)) && (await seen('.promo-box')));

  // ---- lists of pages and tabs
  await b.go(`${root}/two?a`); await titled('Second');
  await b.go(`${root}/two?b`); await until('b', async () => (await active()).url.endsWith('?b'));
  await b.ui.eval("document.querySelector('#back').dispatchEvent(new MouseEvent('contextmenu',{bubbles:true}))");
  await shows('Tools');
  await press('Tools');
  check('Back can jump several pages', !!(await titled('Tools').catch(() => false)), await active());
  check('and Forward still leads on', await b.ui.eval("!document.querySelector('#fwd').disabled"));
  await b.go(`${root}/two?closing`, true);
  await until('tab', async () => (await active()).url.endsWith('?closing') && (await active()).title === 'Second');
  const id = (await active()).id;
  await b.tell('tab.close', { id });
  await until('closed', async () => !(await tabs()).some((t) => t.id === id));
  await b.ui.click('#menu');
  await shows('Recently closed');
  await press('Recently closed');
  await shows('Forget this list');
  await press('Second');
  check('a closed tab can be picked from the list', !!(await until('back', async () => (await active()).url.endsWith('?closing')).catch(() => false)), await active());
  await b.cmd('tabs.search');
  await until('search field', () => b.menu.eval("document.activeElement?.matches('.find input')"));
  await b.menu.send('Input.insertText', { text: 'tools' });
  await sleep(100);
  const found = await b.menu.eval("[...document.querySelectorAll('.tabrow .cut')].map(e=>e.textContent)");
  for (const type of ['keyDown', 'keyUp']) await b.menu.send('Input.dispatchKeyEvent', { type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
  check('open tabs can be searched', found.join() === 'Tools' && !!(await titled('Tools').catch(() => false)), [found, await active()]);

  // ---- the address bar
  await b.cmd('focus.address');
  await until('focus', () => b.ui.eval("document.activeElement?.id==='url'"));
  await b.ui.send('Input.insertText', { text: 'sho' });
  const typed = await until('completion', () => b.ui.eval("(()=>{const u=document.querySelector('#url');return u.value.length>3&&[u.value,u.selectionStart,u.selectionEnd]})()"), 3000).catch(() => b.ui.eval("document.querySelector('#url').value"));
  const host = `shop.oxide-site.test:${site.port}`;
  check('a known address is finished while typing', JSON.stringify(typed) === JSON.stringify([host, 3, host.length]), typed);
  await b.ui.eval("document.querySelector('#url').select()");
  await b.ui.send('Input.insertText', { text: 'rust' });
  await sleep(500);
  check('search ideas are off until you turn them on', !site.hits.some((h) => h.startsWith('/ideas')));
  await ask(own.settings, 'settings.set', { suggest_live: true });
  await b.ui.eval("document.querySelector('#url').select()");
  await b.ui.send('Input.insertText', { text: 'rusty' });
  check('then they appear below', !!(await shows('rust language').catch(() => false)) && site.hits.filter((h) => h.startsWith('/ideas')).join() === '/ideas?q=rusty', [await text(), site.hits.filter((h) => h.startsWith('/ideas'))]);
  await b.ui.eval("document.querySelector('#url').select()");
  await b.ui.send('Input.insertText', { text: 'secret.example/path' });
  await sleep(500);
  check('addresses are never sent to the search engine', !site.hits.some((h) => h.includes('secret')), site.hits.slice(-3));
  await ask(own.settings, 'settings.set', { search_words: [{ word: '@x', name: 'Shop', url: `${root}/two?word=%s` }] });
  await b.go('@x big shoes');
  check('a search word looks on its own site', !!(await until('word', async () => (await active()).url === `${root}/two?word=big+shoes`).catch(() => false)), (await active()).url);

  // ---- permissions, site data and dark pages
  await b.go(`http://127.0.0.1:${site.port}/perm`); await titled('Tools');
  const q = await b.page(`http://127.0.0.1:${site.port}/perm`);
  check('notification questions can be turned off', (await q.eval('Notification.requestPermission()')) === 'denied', await q.eval('Notification.permission'));
  await b.ui.click('#site');
  await shows('Camera');
  await b.menu.eval("(()=>{const e=document.querySelector('select[aria-label=Camera]');e.value='allow';e.dispatchEvent(new Event('change'))})()");
  const camera = () => q.eval("navigator.permissions.query({name:'camera'}).then(s=>s.state)");
  check('a site can be allowed to use the camera', !!(await until('granted', async () => (await camera()) === 'granted', 4000).catch(() => false)), await camera());
  await own.settings.eval("window.perms=[];chrome.webview.addEventListener('message',(e)=>{if(e.data.type==='perms')window.perms=e.data.list});chrome.webview.postMessage({cmd:'perms.list',args:{}})");
  const listed = await until('list', () => own.settings.eval('window.perms.length&&window.perms'), 4000).catch(() => []);
  check('the settings list what was allowed', listed.some((x) => x.kind === 'camera' && x.state === 'allow' && x.origin.includes('127.0.0.1')), listed);
  await q.eval("localStorage.x=1;document.cookie='k=1;max-age=999'");
  await ask(b.ui, 'site.clear');
  await sleep(1200);
  check('the data of one site can be deleted', (await q.eval("(localStorage.x??'')+document.cookie")) === '', await q.eval("(localStorage.x??'')+document.cookie"));
  const color = async (page) => {
    const { data } = await page.send('Page.captureScreenshot', { format: 'png' });
    return b.ui.eval(`(async()=>{const i=new Image;i.src='data:image/png;base64,${data}';await i.decode();const c=new OffscreenCanvas(1,1).getContext('2d');c.drawImage(i,-i.width+30,-i.height+30);return c.getImageData(0,0,1,1).data[0]})()`);
  };
  const before = await color(q);
  await ask(own.settings, 'settings.set', { theme: 'dark', dark_pages: true });
  const after = await until('dark page', async () => { const c = await color(q); return c < 90 && [c]; }, 5000).catch(async () => [await color(q)]);
  check('pages without a dark look can be darkened', before > 200 && after[0] < 90, [before, after]);
  await ask(b.ui, 'dark.site', { host: '127.0.0.1', on: false });
  check('but not on sites you leave out', !!(await until('light page', async () => (await color(q)) > 200, 5000).catch(() => false)), await color(q));
  await ask(own.settings, 'settings.set', { dark_pages: false });

  // ---- video in a window of its own
  await b.go(`${root}/`); await until('page', async () => (await active()).url === `${root}/`);
  await until('playing', () => p.eval("document.querySelector('#clip').videoWidth>0"));
  await b.cmd('page.pip');
  check('a video can be popped out', !!(await until('small window', () => p.eval('!!document.pictureInPictureElement'), 4000).catch(() => false)), await b.ui.eval("document.querySelector('#note').textContent"));
  await b.cmd('page.pip');
  check('and put back', !!(await until('back', () => p.eval('!document.pictureInPictureElement'), 4000).catch(() => false)));
  await b.go(`${root}/two`); await titled('Second');
  await b.cmd('page.pip');
  check('without a video it says so', !!(await until('note', () => b.ui.eval("/No video/.test(document.querySelector('#note').textContent)"), 3000).catch(() => false)));

  // ---- downloads
  const files = async () => (await ask(p2, 'downloads.list')).filter((d) => d.name.startsWith('broken'));
  await b.go(`${root}/broken.bin?once`);
  await until('one file', async () => (await files()).some((d) => d.state === 'done'), 8000);
  check('a dropped connection is picked up again as the same download', (await files()).length === 1, await files());
  await ask(p2, 'downloads.act', { id: (await files())[0].id, what: 'forget' });
  await b.go(`${root}/broken.bin`);
  const broken = await until('failure', async () => (await files()).find((d) => d.state === 'failed'), 15000).catch(async () => (await files())[0]);
  site.mended = true;
  check('a broken download can be tried again', broken.again === true, broken);
  await ask(p2, 'downloads.act', { id: broken.id, what: 'retry' });
  const ok = await until('second try', async () => (await ask(p2, 'downloads.list')).find((d) => d.name.startsWith('broken') && d.state === 'done'), 8000).catch(() => null);
  check('and then arrives', !!ok && existsSync(ok.path) && readFileSync(ok.path).length === 200000 && (await files()).length === 1, await ask(p2, 'downloads.list'));

  // ---- from other browsers, and being the default
  check('finds other browsers', JSON.stringify(await ask(own.settings, 'import.sources')) === '[{"name":"Chrome"}]', await ask(own.settings, 'import.sources'));
  await own.settings.eval("chrome.webview.addEventListener('message',(e)=>{if(e.data.type==='imported')window.imported=e.data})");
  await ask(own.settings, 'import.run', { index: 0, history: true });
  const got = await until('import', () => own.settings.eval('window.imported'));
  const marks = await ask(own.bookmarks, 'bookmarks.list');
  const hist = await ask(own.history, 'history.list', { query: 'example' });
  check('copies bookmarks with folders, and history', got.bookmarks === 2 && got.history === 1 && marks.map((m) => `${m.folder}/${m.title}`).sort().join() === '/One,Trips/Two' && hist.length === 1 && hist[0].title === 'Visited there', [got, marks, hist]);
  check('leaves nothing behind', !readdirSync(b.dir).some((f) => f.startsWith('import-')), readdirSync(b.dir));
  const command = spawnSync('reg', ['query', place, '/ve']).stdout.toString();
  check('brings an old registration up to date', command.includes('--open "%1"') && !(await ask(own.settings, 'default.get')).moved, command);
  await ask(own.settings, 'default.set');
  const set = await ask(own.settings, 'default.get');
  await ask(own.settings, 'default.undo');
  const undone = await ask(own.settings, 'default.get');
  spawnSync('reg', ['delete', `HKCU\\Software\\${testKey}`, '/f']);
  check('can offer itself as the default browser and take that back', set.registered && !set.moved && !set.isDefault && !undone.registered, [set, undone]);
  for (const x of [p, q, p2, ...Object.values(own)]) if (x.errors().length) check('no script errors in pages', false, x.errors());
  site.close();
});

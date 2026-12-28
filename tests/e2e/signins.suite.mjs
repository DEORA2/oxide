// Sign-ins move from one browser to another: here from one Oxide, with the helper loaded, to a second one.
import { existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { suite } from './kit.mjs';
import { Browser, scratch, sleep, until } from './browser.mjs';

suite('signins', 9469, async (b, s, check) => {
  let seen = '';
  const server = createServer((q, r) => {
    if (q.url === '/me') seen = q.headers.cookie || '';
    r.writeHead(200, { 'Content-Type': 'text/html', ...(q.url === '/in' && { 'Set-Cookie': [`id=${Buffer.from('ünï%20=1').toString('latin1')}; Max-Age=9000; HttpOnly`, 'tab=only'] }) });
    r.end(`<!doctype html><title>${q.url}</title>`);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const at = (path) => `http://shop.oxide-site.test:${server.address().port}${path}`;
  const later = Math.round(Date.now() / 1000) + 90000;

  // The browsers it finds are made up.
  const others = scratch('signins-others');
  rmSync(others, { recursive: true, force: true });
  mkdirSync(join(others, 'BraveSoftware/Brave-Browser/User Data'), { recursive: true });
  writeFileSync(join(others, 'BraveSoftware/Brave-Browser/User Data/Local State'), '{}');
  const fox = join(others, 'Mozilla/Firefox/Profiles/ab12.default-release');
  mkdirSync(fox, { recursive: true });
  const db = new DatabaseSync(join(fox, 'cookies.sqlite'));
  db.exec(`CREATE TABLE moz_cookies(id INTEGER PRIMARY KEY, originAttributes TEXT NOT NULL DEFAULT '', name TEXT, value TEXT, host TEXT, path TEXT, expiry INTEGER, isSecure INTEGER, isHttpOnly INTEGER, sameSite INTEGER);
    INSERT INTO moz_cookies(name,value,host,path,expiry,isSecure,isHttpOnly,sameSite) VALUES ('fox','yes','.fox.example','/',${later}000,1,1,0),('old','x','.fox.example','/',1000,0,0,0),('ad','x','.doubleclick.net','/',${later}000,1,0,0)`);
  db.close();

  await b.start({ env: { OXIDE_TEST_BROWSERS: others } });
  await b.cmd('open.settings');
  const st = await b.page('oxide://settings');
  await until('settings', () => st.eval("!!document.querySelector('#import select')"));
  check('finds the other browsers', (await st.eval("[...document.querySelectorAll('#import option')].map((o) => o.textContent).join()")) === 'Brave,Firefox');
  await st.eval("chrome.webview.addEventListener('message', (e) => { if (e.data.type === 'signins') window.got = e.data; })");
  const press = (text) => st.eval(`[...document.querySelectorAll('#import .btn')].find((x) => x.textContent === ${JSON.stringify(text)}).click()`);
  const choose = (i) => st.eval(`document.querySelector('#import select').value = ${i}`);
  const result = async () => { const r = await until('the result', () => st.eval('window.got'), 15000); await st.eval('window.got = null'); return r; };
  const cookies = async (br) => (await br.ui.send('Storage.getCookies')).cookies.map((c) => ({ name: c.name, value: c.value, domain: c.domain, path: c.path, secure: c.secure, httpOnly: c.httpOnly, sameSite: c.sameSite, session: c.session, expires: c.session ? 0 : Math.round(c.expires), partition: c.partitionKey?.topLevelSite })).sort((x, y) => (x.name < y.name ? -1 : 1));

  // ---- straight from Firefox
  await choose(1);
  await press('Bring sign-ins over');
  const r1 = await result();
  const foxes = await cookies(b);
  check('reads Firefox', r1.cookies === 1 && r1.ads === 1 && foxes.length === 1 && foxes[0].name === 'fox' && foxes[0].secure && foxes[0].httpOnly && foxes[0].expires === later, [r1, foxes]);

  // ---- through the helper
  await choose(0);
  await press('Bring sign-ins over');
  await until('the steps', () => st.eval("document.querySelectorAll('#import li').length === 4"));
  const folder = join(b.dir, 'Send to Oxide');
  check('puts the helper in a folder', ['manifest.json', 'work.js', 'send.html', 'send.js', 'to.json', 'icon.png'].every((f) => existsSync(join(folder, f))));

  const a = new Browser(b.exe, scratch('signins-a'), b.port + 10);
  await a.start({ args: [`--load-extension=${folder}`] });
  await a.confirm('.btn.main');
  const page = async (br, url) => { await br.go(url, true); return br.page(url); };
  const shop = await page(a, at('/in'));
  await shop.eval("localStorage.token = 'q\"</script>ü'; localStorage.setItem('__proto__', 'p'); localStorage.setItem('length', 'l')");
  for (const c of [
    { name: '__Host-safe', value: 'h', url: 'https://bank.example/', path: '/', secure: true, httpOnly: true, sameSite: 'Strict', expires: later },
    { name: 'wide', value: 'w', domain: '.bank.example', path: '/a', secure: true, sameSite: 'None', expires: later },
    { name: 'part', value: 'p', url: 'https://frame.example/', path: '/', secure: true, sameSite: 'None', partitionKey: { topLevelSite: 'https://bank.example', hasCrossSiteAncestor: true } },
    { name: 'track', value: 't', domain: '.doubleclick.net', path: '/', secure: true, sameSite: 'None', expires: later },
  ]) if (!(await a.ui.send('Network.setCookie', c)).success) throw new Error(`could not prepare ${c.name}`);
  const before = (await cookies(a)).filter((c) => c.name !== 'track');

  const opened = await a.page(/^chrome-extension:.*send\.html/, 8000).catch(() => null);
  check('the helper opens its page by itself', !!opened, (await a.targets()).map((t) => t.url));
  if (opened) {
    await until('its text', () => opened.eval("document.querySelector('#from').textContent === 'Brave'"));
    await opened.eval("document.querySelector('#send').click()");
    const r2 = await result();
    const after = (await cookies(b)).filter((c) => c.name !== 'fox');
    check('every cookie arrives as it was', JSON.stringify(after) === JSON.stringify(before) && after.length === 5 && r2.cookies === 5, [r2, before, after]);
    check('cookies of ad servers stay behind', r2.ads === 1, r2);
    check('says so', /5 cookies from 3 sites copied, and the local storage of 1 site/.test(await st.eval("document.querySelector('.move').textContent")), await st.eval("document.querySelector('.move').textContent"));
    const me = await page(b, at('/me'));
    check('the site knows the user', seen.includes('id=') && seen.includes('tab=only') && !/doubleclick/.test(seen), seen);
    check('local storage came along', (await me.eval('localStorage.token')) === 'q"</script>ü' && (await me.eval("localStorage.getItem('__proto__') + localStorage.getItem('length')")) === 'pl', await me.eval('Object.keys(localStorage).join()'));
    const said = await a.page(/^http:\/\/127\.0\.0\.1:\d+\/k/, 4000).then((p) => p.eval('document.title')).catch((e) => e.message);
    check('the other browser is told', said === 'Sent to Oxide', said);
    check('the helper removes itself', !!(await until('gone', async () => !(await a.targets()).some((t) => t.url.startsWith('chrome-extension:')), 5000).catch(() => false)), (await a.targets()).map((t) => t.url));
    const again = await fetch((await a.targets()).find((t) => /^http:\/\/127/.test(t.url)).url, { method: 'POST', body: 'data={"cookies":[]}' }).then((x) => x.status, () => 'closed');
    check('nothing can be sent twice', again === 'closed' || again === 410, again);
  }

  // ---- changing one's mind, with the helper already loaded over there
  await choose(0);
  await press('Bring sign-ins over');
  await until('the steps', () => st.eval("document.querySelectorAll('#import li').length === 4"));
  await st.eval('location.reload()');
  await sleep(300);
  check('Settings still knows after a reload', !!(await until('the steps', () => st.eval("document.querySelectorAll('#import li').length === 4 && document.querySelector('#import .btn.main').disabled"), 5000).catch(() => false)));
  await a.stop();
  const c = new Browser(b.exe, scratch('signins-c'), b.port + 20);
  await c.start({ args: [`--load-extension=${folder}`] });
  await c.confirm('.btn.main');
  await until('the helper', () => c.page(/^chrome-extension:.*send\.html/, 8000));

  await press('Cancel');
  await sleep(300);
  check('cancelling removes the helper', !existsSync(folder) && !(await st.eval("document.querySelector('.move').textContent")));
  check('and the helper leaves the other browser too', !!(await until('gone', async () => !(await c.targets()).some((t) => t.url.startsWith('chrome-extension:')), 9000).catch(() => false)), (await c.targets()).map((t) => t.url));
  await c.stop();
  server.closeAllConnections();
  server.close();
});

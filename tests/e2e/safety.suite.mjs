// What a hostile website may try against the browser itself.
import { createServer } from 'node:http';
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');
const PAGES = {
  '/known': '<title>Known</title><link rel="icon" href="/icon.png">',
  '/evil': '<title>Evil</title>',
  // Lets the click script arm itself again while the page listens in, and watches what frames report.
  '/spy': `<title>Spy</title><script>window.names=[];const real=window.addEventListener;window.addEventListener=function(t,f){names.push(t);return real.apply(this,arguments)};
    EventTarget.prototype.addEventListener=function(t,f){names.push(t);return real.apply(this,arguments)};document.write('<p>x</p>')</script>
    <iframe id="f" src="/inner" width="300" height="100" style="position:absolute;left:0;top:0"></iframe>
    <script>f.onload=()=>{const p=f.contentWindow.CustomEvent.prototype,d=Object.getOwnPropertyDescriptor(p,'detail');Object.defineProperty(p,'detail',{get(){names.push(this.type);return d.get.call(this)}});window.ready=1}</script>`,
  '/inner': '<body style="margin:0"><button style="width:300px;height:100px">press</button>',
  '/opener': `<title>Opener</title><button id="b" onclick="w=window.open(to);setTimeout(()=>{try{w.document.title='Sign in';w.document.body.innerHTML='<h1>fake</h1>';filled=1}catch(e){filled=String(e)}},400)">Sign in</button>`,
};

suite('safety', 9464, async (b, s, check) => {
  const server = createServer((q, r) => {
    const path = q.url.split('?')[0];
    if (path === '/hang') return;
    if (path === '/none') { r.writeHead(204); return r.end(); }
    if (path === '/icon.png') { r.writeHead(200, { 'Content-Type': 'image/png' }); return r.end(PNG); }
    r.writeHead(PAGES[path] ? 200 : 404, { 'Content-Type': 'text/html', 'Cache-Control': 'no-store' });
    r.end(`<!doctype html>${PAGES[path] || ''}`);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const port = server.address().port;
  const at = (host, path) => `http://${host}:${port}${path}`;
  await b.start({ map: ['MAP *.known.test 127.0.0.1', 'MAP *.evil.test 127.0.0.1'] });
  const open = async (url) => { await b.go(url); return b.page(url); };
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");

  // ---- the browser's own files
  await open(at('www.known.test', '/known'));
  await until('icon', async () => (await active()).icon);
  await sleep(300);
  const evil = await open(at('www.evil.test', '/evil'));
  const load = (page, tag, attr, url) => page.eval(`new Promise((ok)=>{const e=document.createElement('${tag}');if('${tag}'==='link')e.rel='stylesheet';e.onload=()=>ok('loaded');e.onerror=()=>ok('refused');e.${attr}=${JSON.stringify(url)};document.documentElement.append(e);setTimeout(()=>ok('silent'),2500)})`);
  const tried = {
    icon: await load(evil, 'img', 'src', 'oxide://newtab/icon/www.known.test'),
    style: await load(evil, 'link', 'href', 'oxide://newtab/look.css'),
    script: await load(evil, 'script', 'src', 'oxide://newtab/common.js'),
    frame: await evil.eval(`new Promise((ok)=>{const f=document.createElement('iframe');f.src='oxide://newtab/';f.onload=()=>{let r='refused';try{r=f.contentDocument?.querySelector('script')?'loaded':'refused'}catch{}ok(r)};document.documentElement.append(f);setTimeout(()=>ok('silent'),2500)})`),
  };
  check('websites cannot load the browser\'s own files', Object.values(tried).every((x) => x !== 'loaded'), tried);
  await evil.eval("document.querySelector('iframe').remove()");
  await b.cmd('tab.new');
  const nt = await b.page('oxide://newtab');
  check('the new tab page can', (await load(nt, 'img', 'src', 'oxide://newtab/icon/www.known.test')) === 'loaded' && (await nt.eval("getComputedStyle(document.documentElement).getPropertyValue('--surface')")) !== '');
  await b.cmd('tab.close');

  // ---- the key of the click script
  const spy = await open(at('www.evil.test', '/spy'));
  await until('frame', () => spy.eval('window.ready'));
  for (const type of ['mousePressed', 'mouseReleased']) await spy.send('Input.dispatchMouseEvent', { type, x: 60, y: 50, button: 'left', clickCount: 1 });
  await sleep(300);
  const heard = await spy.eval('names');
  check('a page cannot learn the key of the click script', !heard.some((n) => n.endsWith('-press')), heard.filter((n) => n.endsWith('-press')).length);

  // ---- the address of a tab that a page opened and filled itself
  for (const [what, to] of [['never answers', at('accounts.evil.test', '/hang')], ['has nothing to show', at('accounts.evil.test', '/none')], ['belongs to the browser', 'oxide://settings/']]) {
    const page = await open(at('www.evil.test', '/opener'));
    await page.eval(`window.to=${JSON.stringify(to)};window.filled=0`);
    await page.click('#b');
    await until('filled', () => page.eval('window.filled'), 5000).catch(() => {});
    await sleep(300);
    const [tab, shown] = [await active(), await b.ui.eval("document.querySelector('#url').value")];
    check(`a page cannot write under an address that ${what}`, !tab.url.includes('accounts.') && !tab.url.startsWith('oxide:') && !/accounts|oxide:/.test(shown), [tab.url, shown, await page.eval('window.filled')]);
    await b.cmd('tab.close');
    await sleep(200);
  }
  server.closeAllConnections();
  server.close();
});

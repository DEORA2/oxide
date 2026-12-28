// Shared by the suites: a local website to browse, and result reporting.
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { Browser, scratch } from './browser.mjs';

const PAGES = {
  '/video': readFileSync(new URL('video.html', import.meta.url), 'utf8'),
  '/': '<title>Home</title><h1>Home</h1><a id="next" href="/two">Two</a><a id="blank" href="/two" target="_blank">New window</a>',
  '/two': '<title>Second page</title><h1>Two</h1>',
  '/ads': `<title>Ads</title><div class="ad_banner" id="generic">ad</div><div id="mine" class="my-promo">promo</div><p id="keep">text</p>
    <iframe id="frame" src="/adframe/inner.html"></iframe><script src="/adserver/banner.js"></script><script src="/app.js"></script>
    <script>setTimeout(()=>{const d=document.createElement('div');d.className='MarketGid_container';d.id='late';d.textContent='late';document.body.append(d)},150)</script>`,
  '/popup': `<title>Popups</title><button id="b" onclick="window.open('/two')">open</button><script>window.auto=window.open('/two?auto')</script>`,
  '/patient': `<title>Patient</title><script>let n=0;setInterval(()=>{if(navigator.userActivation.hasBeenActive&&!n++)window.open('/two?waited')},1)</script>`,
  '/insist': '<title>Insists</title>',
  '/deck': '<title></title><body><script>document.title=`${location.search[1]} page`;document.body.append(document.title)</script>',
  '/links': '<title>Links</title><a id="l" href="/two?utm_source=link&id=2">link</a><form method="post" action="/two?utm_source=form&id=3"><input name="a" value="b"><button id="f">send</button></form>',
  '/attack': '<title>Attack</title><a id="s" href="oxide://settings/">settings</a>',
  '/adframe/inner.html': '<p>frame</p>',
};
export async function site() {
  const hits = [];
  const server = createServer((q, r) => {
    const path = q.url.split('?')[0];
    const hit = { method: q.method, url: q.url, headers: q.headers, body: '' };
    hits.push(hit);
    q.on('data', (d) => { hit.body += d; });
    if (path === '/bounce') { r.writeHead(302, { Location: '/two?utm_source=bounce&id=9' }); return r.end(); }
    if (path === '/insist' && !q.url.includes('utm_')) { r.writeHead(302, { Location: '/insist?utm_source=always' }); return r.end(); }
    if (path === '/file.bin') {
      r.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Content-Disposition': 'attachment; filename="oxide test file.bin"', 'Content-Length': 300000 });
      return r.end(Buffer.alloc(300000, 7));
    }
    if (path.endsWith('.js')) { r.writeHead(200, { 'Content-Type': 'text/javascript', 'Cache-Control': 'no-store' }); return r.end(`(window.ran??=[]).push(${JSON.stringify(path)})`); }
    const body = PAGES[path];
    r.writeHead(body ? 200 : 404, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
    r.end(`<!doctype html><meta charset="utf-8">${body || '<title>Not found</title>'}`);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const root = `http://127.0.0.1:${server.address().port}`;
  return { root, hits, count: (p) => hits.filter((h) => h.url.startsWith(p)).length, close: () => { server.closeAllConnections(); server.close(); } };
}

export async function suite(name, port, body) {
  const exe = process.argv[2];
  // OXIDE_TEST_RUN lets copies of one suite run at the same time.
  const run = +(process.env.OXIDE_TEST_RUN || 0);
  const b = new Browser(exe, scratch(name + (run || '')), port + run * 10);
  const s = await site();
  let failed = 0;
  const check = (what, ok, detail) => { if (!ok) failed++; console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok || detail === undefined ? '' : `\n       got ${JSON.stringify(detail)}`}`); };
  try { await body(b, s, check); } catch (e) { failed++; console.log(`FAIL ${name} stopped early: ${e.message}${e instanceof TypeError ? `\n${e.stack}` : ''}`); }
  try {
    if (b.ui) check('no script errors in the toolbar or menus', !b.ui.errors().length && !b.menu?.errors().length, [...b.ui.errors(), ...(b.menu?.errors() || [])]);
    if (b.proc?.exitCode === null) check('closes cleanly', (await b.stop()) === 0, b.proc.exitCode);
  } catch (e) { failed++; console.log(`FAIL ${e.message}`); b.proc?.kill(); }
  if (b.log) console.log(`     browser log: ${b.log.trim()}`);
  s.close();
  process.exit(failed ? 1 : 0);
}

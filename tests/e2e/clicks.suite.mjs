import { createServer } from 'node:http';
import { Browser, drawn, scratch, sleep, until } from './browser.mjs';
import { ALLOWED, STOPPED } from './clicks.cases.mjs';

// Each page is opened and pressed with real input. Four browsers share the work.
// node clicks.suite.mjs <exe> [part of a name]   runs only the pages whose name contains it.
const [exe, only] = process.argv.slice(2);
const cases = [...STOPPED.map((c) => ({ stop: true, c })), ...ALLOWED.map((c) => ({ stop: false, c }))]
  .map(({ stop, c: [name, html, o = {}] }, i) => ({ stop, name, html, o, i })).filter((c) => !only || c.name.includes(only));
const hits = [];
const server = createServer((q, r) => {
  hits.push(q.url);
  const u = new URL(q.url, 'http://x');
  const send = (html) => { r.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' }); r.end(html); };
  const go = (to) => { r.writeHead(302, { Location: to }); r.end(); };
  const [, kind, n, sub] = u.pathname.split('/');
  const c = cases.find((x) => x.i === +n);
  // Every page gets addresses of its own, so the pages can run at the same time.
  const own = (html) => html.replaceAll('/two?', `/two?c${n}-`).replaceAll('/go-ad', `/go-ad/${n}`).replaceAll('/pop/', `/f/${n}/`);
  if (kind === 'c') return send(`<!doctype html><meta charset="utf-8"><title>Case ${n}</title><script>const X='//x.oxide-ads.test:'+location.port,AD=X+'/two?c${n}-ad',OK=X+'/two?c${n}-ok'</script>${own(c.html)}`);
  if (kind === 'f') return send(`<!doctype html><meta charset="utf-8">${own(c.o.frames[`/pop/${sub}`])}`);
  if (kind === 'go-ad') return go(`http://x.oxide-ads.test:${server.address().port}/two?c${n}-ad`);
  if (kind === 'out') return go(u.searchParams.get('url'));
  send(`<!doctype html><title>Two</title><h1>${u.search}</h1>`);
});
await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
const root = `http://shop.oxide-site.test:${server.address().port}`;

async function run(b, { stop, html, o, i }) {
  const hit = (what) => hits.some((h) => h.startsWith(`/two?c${i}-${what}`));
  const p = await b.pageOf(await until('a tab', async () => (await b.targets()).find((t) => t.type === 'page' && t.id === b.main)));
  await b.go(`${root}/c/${i}`);
  await until('the page', () => p.eval(`document.readyState === 'complete' && location.pathname === '/c/${i}'`));
  await drawn(p);
  await p.eval('new Promise((r) => { setTimeout(r, 300); requestAnimationFrame(() => requestAnimationFrame(() => r())); })');
  if (o.frames || /<iframe/.test(html)) await sleep(500); // presses reach a frame only once it has been drawn
  const at = await p.eval("(() => { const e = document.querySelector('#go'); if (!e) return null; const r = e.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()");
  const mouse = (type, extra = {}) => p.send('Input.dispatchMouseEvent', { type, ...at, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1, ...extra });
  const click = async (extra) => { await mouse('mousePressed', extra); await mouse('mouseReleased', extra); };
  const key = async (k, code, text) => { for (const type of ['keyDown', 'keyUp']) await p.send('Input.dispatchKeyEvent', { type, key: k, code: k, windowsVirtualKeyCode: code, ...(type === 'keyDown' && { text }) }); };
  const tabsBefore = await b.tabs();
  if (o.act === 'move') { await mouse('mouseMoved', { x: at.x - 30 }); await mouse('mouseMoved'); await sleep(80); await click(); }
  else if (o.act === 'type') { await p.eval("document.querySelector('#go').focus()"); await key('a', 65, 'a'); }
  else if (o.act === 'enter') { await p.eval("document.querySelector('#go').focus()"); await key('Enter', 13, '\r'); }
  else if (o.act === 'double') { await click(); await click({ clickCount: 2 }); }
  else if (o.act === 'ctrl') await click({ modifiers: 2 });
  else if (o.act === 'twice') { await mouse('mouseMoved', { x: at.x - 20 }); await mouse('mouseMoved'); await click(); for (let n = 0; n < 6; n++) { await sleep(30); await mouse('mouseMoved', { x: at.x + n }); } await sleep(700); await click(); }
  else await click();
  if (o.act === 'back') { await sleep(400); await b.cmd('nav.back'); }

  const problems = [];
  if (o.inside) { // presses the link in the tab that has just opened
    const t = await until('the tab in between', async () => (await b.targets()).find((x) => x.url.endsWith(o.inside)));
    const q = await b.pageOf(t);
    await until('its link', () => q.eval("document.readyState === 'complete' && !!document.querySelector('#go')?.href"));
    await sleep(400);
    await q.click('#go');
  }
  const opened = (t) => t.startsWith('/') ? hit(t.slice(5)) : null;
  if (stop) {
    await sleep(o.wait ?? 1300);
    if (hit('ad') && !o.sent) problems.push('the ad loaded');
    if (!o.tab) await until('it to close', async () => (await b.tabs()) <= tabsBefore, 3000).catch(() => problems.push('a tab was left open'));

  } else if (!o.tab && !o.file) await until('the page it should open', () => hit('ok'), o.wait ?? 4000).catch(() => problems.push('it did not open'));
  if (o.tab) await until('the other tab', async () => opened(o.tab) ?? (await b.targets()).some((t) => t.id !== b.main && t.url.startsWith(o.tab)), 3000).catch(() => problems.push('the honest tab did not open'));
  if (stop && !o.quiet && o.wait !== 0 && (await p.eval(`location.pathname === '/c/${i}'`))) {
    await b.tell('tab.activate', { id: b.first });
    await until('the note', () => b.ui.eval("!document.querySelector('#held').hidden"), 2000).catch(() => problems.push('nothing was shown in the toolbar'));
  }
  if (o.file) await until('the file', () => b.ui.eval("new Promise((ok) => { const f = (e) => { if (e.data.re === 4242) { chrome.webview.removeEventListener('message', f); ok(e.data.data.length > 0); } }; chrome.webview.addEventListener('message', f); chrome.webview.postMessage({ cmd: 'downloads.list', id: 4242, args: {} }); })"), 4000).catch(() => problems.push('no download'));
  if (o.then) await until('the page', () => p.eval(o.then), 2000).catch(async () => problems.push(`${o.then} is not true, title ${await p.eval('document.title').catch(() => '?')}`));
  if (!stop && !o.here && !o.tab && !o.file) { await sleep(500); if ((await b.tabs()) !== tabsBefore + 1) problems.push(`${(await b.tabs()) - tabsBefore} tabs opened`); }
  if (await p.eval('!!document.fullscreenElement').catch(() => false)) await p.eval('document.exitFullscreen()');
  await b.reset();
  return problems;
}

let failed = 0, next = 0;
const runs = +(process.env.OXIDE_TEST_RUN || 0) * 40;
await Promise.all(Array.from({ length: Math.min(4, cases.length) }, async (_, n) => {
  const b = new Browser(exe, scratch(`clicks${n}${runs || ''}`), 9471 + n * 10 + runs);
  await b.start({ map: ['MAP *.oxide-ads.test 127.0.0.1', 'MAP *.listed-ads.test 127.0.0.1'], settings: { shield_custom: '||listed-ads.test^$popup' } });
  b.main = (await b.page('oxide://newtab/')).target.id;
  // Right after the start a press can get lost before it reaches any page.
  await b.go(`${root}/two?warm`);
  const p = await b.pageOf((await b.targets()).find((t) => t.id === b.main));
  await until('the page', () => p.eval("location.search === '?warm' && document.readyState === 'complete' && (window.got ??= (addEventListener('click', () => (window.got = 2)), 1)) > 0"));
  await until('a press to arrive', async () => {
    for (const type of ['mousePressed', 'mouseReleased']) await p.send('Input.dispatchMouseEvent', { type, x: 200, y: 200, button: 'left', clickCount: 1 });
    return p.eval('window.got === 2');
  });
  b.tabs = () => b.ui.eval("document.querySelectorAll('.tab').length");
  const first = b.first = await b.ui.eval("document.querySelector('.tab').data.id");
  b.reset = async () => { await b.tell('tab.closeOthers', { id: first }); await until('one tab', async () => (await b.tabs()) === 1); };
  while (next < cases.length) {
    const c = cases[next++];
    const problems = await run(b, c).catch((e) => [e.message]);
    if (problems.length) { failed++; await b.reset().catch(() => {}); }
    console.log(`${problems.length ? 'FAIL' : 'ok  '} ${c.stop ? 'stops' : 'allows'} ${c.name}${problems.length ? `\n       ${problems.join('; ')}` : ''}`);
  }
  if ((await b.stop().catch((e) => e.message)) !== 0) { failed++; console.log('FAIL a browser did not close cleanly'); }
  if (b.log) console.log(`     browser log: ${b.log.trim().slice(0, 1500)}`);
}));
server.closeAllConnections();
server.close();
process.exit(failed ? 1 : 0);

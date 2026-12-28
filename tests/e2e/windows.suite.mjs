// What happens to tabs, full screen and private data when windows and tabs come and go.
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';

suite('windows', 9466, async (b, s, check) => {
  const server = createServer((q, r) => {
    r.writeHead(200, { 'Content-Type': 'text/html' });
    r.end(`<!doctype html><title>${q.url}</title><button id=go onclick="document.documentElement.requestFullscreen()">Full screen</button>`);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const at = (host, path) => `http://${host}.oxide-site.test:${server.address().port}${path}`;
  await b.start();
  const say = (ui, cmd, args = {}) => ui.eval(`chrome.webview.postMessage(${JSON.stringify({ cmd, args })})`);
  const tabs = (ui) => ui.eval("[...document.querySelectorAll('.tab')].map((t) => t.data)");
  const seen = new Set();
  const bars = async () => (await b.targets()).filter((t) => t.url.startsWith('oxide://chrome/')).map((t) => t.id);
  const newest = async () => {
    const id = await until('another window', async () => (await bars()).find((x) => !seen.has(x)));
    seen.add(id);
    const ui = await b.pageOf((await b.targets()).find((t) => t.id === id));
    await until('its tabs', () => ui.eval("document.querySelectorAll('.tab').length > 0"));
    return ui;
  };
  for (const id of await bars()) seen.add(id);

  // ---- full screen
  await b.go(at('a', '/one'));
  const one = await b.page(at('a', '/one'));
  await one.click('#go');
  const isFull = () => one.eval('!!document.fullscreenElement');
  check('a page can fill the screen', !!(await until('full screen', isFull, 3000).catch(() => false)));
  // The toolbar is hidden exactly while the window is in full screen.
  const bar = () => b.ui.eval('document.visibilityState');
  check('the toolbar makes room', !!(await until('no toolbar', async () => (await bar()) === 'hidden', 3000).catch(() => false)), await bar());
  const was = (await tabs(b.ui))[0].id;
  await b.cmd('tab.new');
  check('another tab gets the toolbar back', !!(await until('toolbar', async () => (await bar()) === 'visible', 3000).catch(() => false)), await bar());
  await sleep(300);
  await b.tell('tab.activate', { id: was });
  check('and the page is back in the window as well', !!(await until('normal size', async () => !(await isFull()), 3000).catch(() => false)) && (await bar()) === 'visible', [await isFull(), await bar()]);
  await b.cmd('tab.new');
  await b.go(at('a', '/two'));
  await until('two', async () => (await tabs(b.ui)).some((t) => t.title === '/two'));

  // ---- private windows
  await b.cmd('win.private');
  const priv = await newest();
  check('a private window says so', await priv.eval("document.documentElement.classList.contains('private')"));
  await say(priv, 'go', { text: at('secret', '/hidden') });
  await until('hidden', async () => (await tabs(priv)).some((t) => t.title === '/hidden'));
  await say(priv, 'cmd', { name: 'zoom.in' });
  await say(priv, 'shield.site', { host: 'secret.oxide-site.test', on: false });
  const zoomOf = async (ui) => (await (await b.page(at('secret', '/hidden'))).eval('devicePixelRatio')) / (await ui.eval('devicePixelRatio'));
  check('a private window can be zoomed', !!(await until('zoom', async () => (await zoomOf(priv)) > 1.05, 3000).catch(() => false)), await zoomOf(priv));
  await say(b.ui, 'shield.site', { host: 'open.oxide-site.test', on: false });
  await sleep(500);
  const kept = readFileSync(join(b.dir, 'settings.json'), 'utf8');
  check('choices made in a private window are not saved', kept.includes('open.') && !kept.includes('secret.'), kept.slice(0, 200));

  // ---- the last normal window closes while a private one stays
  const first = b.ui;
  await say(first, 'cmd', { name: 'win.close' });
  await until('one window', async () => (await bars()).length === 1);
  await say(priv, 'cmd', { name: 'win.new' });
  const next = await newest();
  b.ui = next;
  await sleep(2300); // longer than it takes to save the open tabs
  await say(next, 'cmd', { name: 'tab.reopen' });
  const urls = async () => { const all = []; for (const id of await bars()) { const p = await b.pageOf((await b.targets()).find((t) => t.id === id)); all.push(...(await tabs(p)).map((t) => t.url)); } return all; };
  check('its tabs can still be brought back', !!(await until('the tabs', async () => { const u = await urls(); return u.includes(at('a', '/one')) && u.includes(at('a', '/two')); }, 5000).catch(() => false)), await urls());

  await say(priv, 'cmd', { name: 'win.close' });
  await until('private window gone', async () => !(await urls()).some((u) => u.includes('secret')));
  await say(b.ui, 'cmd', { name: 'win.private' });
  for (const id of await bars()) if (!b.pages.has(id)) seen.delete(id);
  const again = await newest();
  await say(again, 'go', { text: at('secret', '/hidden') });
  await until('hidden', async () => (await tabs(again)).find((x) => x.title === '/hidden'));
  await sleep(300);
  check('the next private window has forgotten the zoom', Math.abs((await zoomOf(again)) - 1) < 0.01, await zoomOf(again));
  // The rest is closed one by one: the last to go ends Oxide.
  for (const id of await bars()) { const p = await b.pageOf((await b.targets()).find((x) => x.id === id)); if (p !== b.ui) { await say(p, 'cmd', { name: 'win.close' }); await sleep(300); } }
  server.closeAllConnections();
  server.close();
});

import { spawn } from 'node:child_process';
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
suite('features', 9416, async (b, s, check) => {
  const port = new URL(s.root).port;
  // plain.… answers on port 80 only, like a site that never moved to https.
  await b.start({ map: [`MAP plain.oxide-site.test:80 127.0.0.1:${port}`, 'MAP plain.oxide-site.test:443 127.0.0.1:9'] });
  const all = () => b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>t.data)");
  const names = async () => (await all()).map((t) => t.title).join();
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");
  const titled = (t) => until(t, async () => (await active())?.title === t);

  await b.go('plain.oxide-site.test/two');
  check('a site without https opens over http', !!(await until('page', async () => (await active()).url === 'http://plain.oxide-site.test/two', 8000).catch(() => false)), await active());
  await b.go(`device.oxide-site.test:${port}/two`);
  check('a device that only speaks http on its own port opens', !!(await until('page', async () => (await active()).url === `http://device.oxide-site.test:${port}/two`, 8000).catch(() => false)), await active());
  // The page before may finish just after the address was entered.
  const late = [];
  for (const ms of [0, 5, 10, 20, 35, 60, 100]) {
    await b.go(`${s.root}/?${ms}`); await sleep(ms);
    await b.go(`device.oxide-site.test:${port}/two?${ms}`);
    if (!await until('page', async () => (await active()).url === `http://device.oxide-site.test:${port}/two?${ms}`, 2500).catch(() => false)) late.push([ms, (await active()).url]);
  }
  check('also while another page is still loading', !late.length, late);

  // A second launch hands its address to the window that is already open.
  const second = (arg) => new Promise((ok) => { const p = spawn(b.exe, [`--data-dir=${b.dir}`, arg]); const t = setTimeout(() => { p.kill(); ok('still running'); }, 6000); p.on('exit', (c) => { clearTimeout(t); ok(c); }); });
  const n = (await all()).length;
  const code = await second(`${s.root}/`);
  await titled('Home').catch(() => {});
  check('opening a link from another program adds a tab here', code === 0 && (await all()).length === n + 1 && (await active()).title === 'Home', [code, await names()]);
  await second('oxide://settings/');
  await sleep(500);
  check('other programs cannot open browser pages', !(await all()).some((t) => t.url.startsWith('oxide://settings')), await names());

  await b.go(`${s.root}/links`, true); await titled('Links');
  await b.go(`${s.root}/insist`, true); await titled('Insists');
  const [from, to] = await b.ui.eval("(()=>{const t=[...document.querySelectorAll('.tab')],c=(e)=>{const r=e.getBoundingClientRect();return[r.x+r.width/2,r.y+r.height/2]};return[c(t.at(-1)),c(t[0])]})()");
  const mouse = (type, x, y) => b.ui.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
  await mouse('mousePressed', ...from);
  for (let i = 1; i <= 12; i++) { await mouse('mouseMoved', from[0] + ((to[0] - 20 - from[0]) * i) / 12, from[1]); await sleep(25); }
  await mouse('mouseReleased', to[0] - 20, to[1]);
  await sleep(400);
  check('tabs can be dragged into another order', (await names()).startsWith('Insists,'), await names());

  await b.cmd('zoom.in');
  const p = await b.page(`${s.root}/insist`);
  await until('zoom', async () => Math.abs((await active()).zoom - 110) < 1 || Math.abs((await active()).zoom - 1.1) < 0.01, 3000).catch(() => {});
  check('zoom changes the page', Math.abs((await p.eval('devicePixelRatio')) / (await b.ui.eval('devicePixelRatio')) - 1.1) < 0.02, await p.eval('devicePixelRatio'));
  await b.cmd('zoom.reset');

  await p.eval("document.cookie='keep=1;max-age=9999';localStorage.x=1");
  await b.cmd('open.clear');
  const st = await b.page('oxide://settings');
  await sleep(5500); // Chromium writes site storage to disk within five seconds, and clears only what is there
  await until('clear button', () => st.eval("!!document.querySelector('#clear .btn.main')"));
  await st.click('#clear .btn.main');
  await until('confirmation', () => st.eval("/Browsing data cleared/.test(document.body.innerText)"), 8000).catch(() => {});
  check('clearing data removes cookies and site storage', (await p.eval("document.cookie+'|'+(localStorage.x??'')")) === '|', await p.eval("document.cookie+'|'+(localStorage.x??'')"));
  await b.cmd('open.history');
  const hist = await b.page('oxide://history');
  await until('empty', () => hist.eval("!!document.querySelector('.empty')"), 3000).catch(() => {});
  check('clearing data removes history', !(await hist.eval("document.querySelector('.item')")), await hist.eval('document.body.innerText'));

  await b.go(`${s.root}/two`, true); await titled('Second page');
  const doomed = await b.page(`${s.root}/two`);
  await b.kill(doomed);
  const crash = await b.page('oxide://crash', 8000).catch(() => null);
  check('a crashed page is explained', !!crash && !!(await until('its words', async () => /stopped working/.test(await crash.eval('document.body.innerText')), 3000).catch(() => false)));
  if (crash) { await crash.click('.btn.main'); check('and can be loaded again', !!(await titled('Second page').catch(() => false)), await active()); }

  await b.cmd('page.print');
  check('print preview opens', !!(await until('preview', async () => (await b.targets()).some((t) => /print/.test(t.url)), 8000).catch(() => false)), (await b.targets()).map((t) => t.url));
  await b.kill(b.ui);
  b.pages.clear();
  await sleep(800);
  b.ui = await b.page('oxide://chrome/');
  check('the toolbar comes back if its process dies', !!(await until('tabs', async () => (await all()).length > 3, 6000).catch(() => false)));
  if (b.log) { console.log(`     expected log: ${b.log.trim()}`); b.log = ''; }
});

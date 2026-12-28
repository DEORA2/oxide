import { cpSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { suite } from './kit.mjs';
import { scratch, sleep, until } from './browser.mjs';
suite('extensions', 9413, async (b, s, check) => {
  // Chromium writes files of its own into the folder, so work on a copy.
  const dir = scratch('test-extension');
  rmSync(dir, { recursive: true, force: true });
  cpSync(fileURLToPath(new URL('extension', import.meta.url)), dir, { recursive: true });
  await b.start({ args: [`--load-extension=${dir}`] });
  const text = () => b.menu.eval("document.querySelector('#root').innerText");
  const ask = await until('permission prompt', async () => { const t = await text(); return t.includes('Oxide test extension') && t; });
  check('asks before installing, in plain words', ask.includes('Read and change all your data on all websites') && ask.includes('Block or change network requests'), ask);
  check('says that it comes from a folder and may read files', ask.includes('test-extension, not from the Chrome Web Store') && ask.includes('Read files on this computer'), ask);
  // The files may change while the question is open.
  const manifest = join(dir, 'manifest.json'), honest = readFileSync(manifest);
  writeFileSync(manifest, honest.toString().replace('"storage"', '"storage", "debugger"'));
  await b.confirm('.btn.main');
  check('does not add files that changed after the question', !!(await until('refusal', async () => (await text()).includes('changed after you were asked')).catch(() => false)), await text());
  await b.tell('overlay.hide');
  writeFileSync(manifest, honest);
  await b.stop();
  await b.start({ args: [`--load-extension=${dir}`] });
  await until('permission prompt', async () => (await text()).includes('Oxide test extension'));
  await b.confirm('.btn.main');
  const end = await until('result', async () => { const t = await text(); return /is ready|not added/.test(t) && t; });
  check('installs', end.includes('is ready'), end);
  await b.menu.click('.btn.main');
  const button = await until('toolbar button', () => b.ui.eval("document.querySelector('#exts button')?.title"));
  check('appears in the toolbar', button === 'Oxide test extension', button);

  await b.go(`${s.root}/two`);
  const p = await b.page(`${s.root}/two`);
  const got = JSON.parse(await until('content script', () => p.eval('document.documentElement.dataset.ext'), 6000).catch(() => 'null'));
  check('content script talks to the background worker and storage', got?.from === 'background' && got.visits >= 1, got);
  const st = await p.eval("fetch('/blocked-by-extension.js').then(()=>'loaded',()=>'blocked')");
  check('extension can block requests', st === 'blocked' && s.count('/blocked-by-extension.js') === 0, st);

  await b.ui.click('#exts button');
  const pop = await b.page(/^chrome-extension:.*popup\.html/, 6000).catch(() => null);
  const out = pop && (await until('popup content', async () => { const t = await pop.eval("document.querySelector('#out').textContent"); return t !== '…' && t; }).catch((e) => e.message));
  check('popup opens and runs', !!out && out.startsWith('{'), out);
  const seen = out?.startsWith('{') ? JSON.parse(out) : {};
  check('popup sees the current tab and not the browser itself', seen.current === `${s.root}/two` && seen.last === seen.current && seen.all?.join() === seen.current, seen);
  if (pop) { await sleep(700); const size = await pop.eval('[innerWidth,innerHeight]'); check('popup is sized to its content', size[0] >= 255 && size[0] <= 300 && size[1] >= 100 && size[1] <= 260, size); }
  check('popup counts as visible, so it can animate', (await pop.eval('document.visibilityState')) === 'visible' && (await pop.eval("new Promise((r)=>{requestAnimationFrame(()=>r('drawn'));setTimeout(r,1000,'not drawn')})")) === 'drawn');
  const closing = (e) => { if (e.message !== 'the page closed') throw e; }; // these clicks close the popup
  await pop.click('#new').catch(closing);
  check('popup can open a tab', !!(await b.page(/options\.html\?from-popup/, 5000).catch(() => false)));
  check('opening a tab closes the popup', !(await b.targets()).some((t) => t.url.endsWith('popup.html')));
  await sleep(400); // a click right after closing only closes, as in Chrome
  await b.ui.click('#exts button');
  const again = await b.page(/popup\.html/, 6000);
  await sleep(700); // clicks before it is drawn are lost
  await again.click('#opt').catch(closing);
  check('popup can open the options page', !!(await b.page(/options\.html$/, 5000).catch(() => false)));

  // ---- pages the extension opens by itself
  const tabs = () => b.ui.eval("[...document.querySelectorAll('.tab')].map((t) => t.data.url)");
  const opt = await b.page(/options\.html$/);
  await b.cmd('win.new'); // both windows hear of the page, and one of them opens it
  await until('a second window', async () => (await b.targets()).filter((t) => t.url.startsWith('oxide://chrome/')).length === 2);
  await sleep(500);
  const count = async () => (await b.targets()).filter((t) => t.type === 'page').length;
  const had = await count();
  for (const url of ['options.html?from-background', `${s.root}/links`]) await opt.eval(`chrome.runtime.sendMessage({ open: ${JSON.stringify(url)} })`);
  await sleep(1500);
  const now = (await b.targets()).filter((t) => t.type === 'page').map((t) => t.url);
  check('a page the extension opens in the background becomes a tab, once', now.length === had + 2 && now.some((u) => u.endsWith('?from-background')) && now.filter((u) => u === `${s.root}/links`).length === 1, [had, now]);
  const bars = (await b.targets()).filter((t) => t.url.startsWith('oxide://chrome/'));
  const shown = [];
  for (const t of bars) shown.push(...await (await b.pageOf(t)).eval("[...document.querySelectorAll('.tab')].map((t) => t.data.url)"));
  check('and Oxide shows it', shown.some((u) => u.endsWith('?from-background')) && shown.includes(`${s.root}/links`), shown);
  for (const t of bars) { const ui = await b.pageOf(t); if (ui !== b.ui) await ui.eval("chrome.webview.postMessage({ cmd: 'cmd', args: { name: 'win.close' } })"); }
  await until('one window', async () => (await b.targets()).filter((t) => t.url.startsWith('oxide://chrome/')).length === 1);
  const secret = `file:///${b.dir.replaceAll('\\', '/')}/settings.json`;
  await opt.eval(`chrome.runtime.sendMessage({ open: ${JSON.stringify(secret)} })`);
  const asks = await until('question', async () => { const t = await b.menu.eval("document.querySelector('#root').innerText"); return t.includes('Open this file?') && t; }, 4000).catch(() => '');
  check('an extension cannot open a file without a question', asks.includes('settings.json') && !(await tabs()).some((u) => u.startsWith('file:')), [asks, await tabs()]);
  await b.menu.click('.btn.main');
  await sleep(300);
  check('a click made just as it appears does not answer it', !(await tabs()).some((u) => u.startsWith('file:')), await tabs());
  await b.confirm('.btn.main');
  check('and the user can open it', !!(await until('file', async () => (await tabs()).some((u) => u.startsWith('file:')), 4000).catch(() => false)), await tabs());
  await b.cmd('tab.close');
  await b.go(`${s.root}/`, true);
  const ahead = await b.page(`${s.root}/`);
  await until('its tab', async () => (await tabs()).includes(`${s.root}/`));
  const before = (await tabs()).length;
  await ahead.eval(`(() => { const e = document.createElement('script'); e.type = 'speculationrules'; e.textContent = JSON.stringify({ prerender: [{ urls: ['/two'], eagerness: 'immediate' }] }); document.head.append(e); })()`);
  await sleep(1000);
  check('a page that is only being prepared does not', (await tabs()).length === before, await tabs());

  await b.cmd('open.extensions');
  const ep = await b.page('oxide://extensions');
  await until('list', () => ep.eval("document.querySelector('.ext h2')?.textContent"));
  await ep.click('.ext .switch');
  await until('turned off', () => ep.eval("!!document.querySelector('.ext.off')"));
  check('can be turned off', !(await b.ui.eval("document.querySelector('#exts button')")));
  await ep.click('.ext .switch');
  await until('turned on', () => ep.eval("!!document.querySelector('.ext:not(.off)')"));
  check('closes cleanly before restarting', (await b.stop()) === 0);
  await b.start({ fresh: false });
  check('still installed after a restart', !!(await until('toolbar button', () => b.ui.eval("document.querySelector('#exts button')?.title")).catch(() => false)));
  await b.stop();
  writeFileSync(join(b.dir, 'extensions', 'registry.json'), '{"a list that was cut o');
  await b.start({ fresh: false });
  check('found again when the list of extensions is damaged, also one from a folder', !!(await until('toolbar button', () => b.ui.eval("document.querySelector('#exts button')?.title === 'Oxide test extension'")).catch(() => false)), b.log);
  const ep2 = await b.page('oxide://extensions');
  await until('the list', () => ep2.eval("document.querySelectorAll('.ext').length"));
  check('and nothing but that', (await ep2.eval("document.querySelectorAll('.ext').length")) === 1, await ep2.eval("document.body.innerText"));
  await ep2.click('.ext .danger'); await sleep(100); await ep2.click('.ext .danger');
  check('can be removed', !!(await until('removed', () => ep2.eval("!document.querySelector('.ext')"), 5000).catch(() => false)));
});

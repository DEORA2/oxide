// Oxide's own pages: what they show after changes made elsewhere, and what they do with odd input.
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';

suite('pages', 9467, async (b, s, check) => {
  await b.start();
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");
  const ask = (page, cmd, args = {}) => page.eval(`new Promise((ok) => { const f = (e) => { if (e.data.re === 4713) { chrome.webview.removeEventListener('message', f); ok(e.data.data); } }; chrome.webview.addEventListener('message', f); chrome.webview.postMessage(${JSON.stringify({ cmd, id: 4713, args })}); })`);
  for (const [path, title] of [['/', 'Home'], ['/two', 'Second page'], ['/links', 'Links']]) { await b.go(s.root + path); await until(title, async () => (await active()).title === title); }
  const fill = (page, sel, text) => page.eval(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); e.value = ${JSON.stringify(text)}; e.dispatchEvent(new Event('input')); e.dispatchEvent(new Event('change')); })()`);

  // ---- history
  await b.cmd('open.history');
  const hist = await b.page('oxide://history');
  const items = () => hist.eval("[...document.querySelectorAll('.item:not([inert]) .t')].map((e) => e.textContent)");
  await until('three', async () => (await items()).length === 3);
  await hist.eval("document.querySelector('.items').mark = 1; document.querySelectorAll('.item')[1].mark = 1");
  await hist.click('.item .tool');
  await sleep(500);
  check('removing one entry leaves the others as they are', (await items()).join() === 'Second page,Home' && (await hist.eval("document.querySelector('.item').mark")) === 1, await items());
  await b.go(`${s.root}/ads`, true);
  await until('ads', async () => (await active()).title === 'Ads');
  await until('the new page to be the one in sight', () => hist.eval('document.hidden'));
  await b.cmd('open.history');
  check('a page visited meanwhile shows up', !!(await until('it', async () => (await items())[0] === 'Ads', 3000).catch(() => false)), await items());
  await b.go(`${s.root}/two`, true);
  await until('two', async () => (await active()).title === 'Second page');
  await b.cmd('tab.close');
  await ask(hist, 'history.forget', { url: `${s.root}/ads` });
  await b.cmd('tab.reopen');
  check('removing a page from the history leaves other closed tabs alone', !!(await until('it', async () => (await active()).url === `${s.root}/two`, 3000).catch(() => false)), await active());
  await b.cmd('open.settings');
  const st = await b.page('oxide://settings');
  await until('settings', () => st.eval("!!document.querySelector('#clear')"));
  await st.eval("chrome.webview.postMessage({ cmd: 'clear', args: { what: ['history'], since: 0 } })");
  check('an open history page notices that history was cleared', !!(await until('empty', async () => !(await items()).length && (await hist.eval("!!document.querySelector('.empty')")), 4000).catch(() => false)), await items());

  // ---- bookmarks
  await b.cmd('open.bookmarks');
  const bm = await b.page('oxide://bookmarks');
  await until('page', () => bm.eval("!!document.querySelector('input[type=search]')"));
  await bm.eval("for (const n of ['One', 'Two']) chrome.webview.postMessage({ cmd: 'bookmark.save', args: { title: n, url: `https://${n}.example/`, folder: '' } })");
  const marks = () => bm.eval("[...document.querySelectorAll('.item:not([inert]) .t')].map((e) => e.textContent).join()");
  await until('both', async () => (await marks()) === 'One,Two');
  await fill(bm, 'input[type=search]', 'o');
  await fill(bm, 'input[type=search]', '');
  await sleep(300);
  check('a search that is cleared brings all bookmarks back', (await marks()) === 'One,Two', await marks());
  await fill(bm, 'input[type=search]', 'tw');
  await sleep(300);
  check('and one that finds a single bookmark shows it', (await marks()) === 'Two', await marks());

  // ---- settings
  const get = async () => (await ask(st, 'settings.get')).settings;
  const home = '#toolbar input[placeholder="New tab page"]';
  const homes = [];
  for (const t of ['example.com', 'localhost:3000', '192.168.1.1', 'http://a.example/', 'example.com:8080/x', 'not an address']) { await fill(st, home, t); await sleep(120); homes.push((await get()).home); }
  check('the home page takes addresses as people write them', JSON.stringify(homes) === JSON.stringify(['https://example.com', 'http://localhost:3000', 'http://192.168.1.1', 'http://a.example/', 'https://example.com:8080/x', 'https://example.com:8080/x']), homes);
  await ask(st, 'settings.set', { search: 'custom' });
  await ask(st, 'settings.import', { settings: { search_custom: 'https://find.example/?q=%s' }, code: true });
  await sleep(300);
  check('an imported search address shows in its field', (await st.eval("document.querySelector('#search input[placeholder=\"https://example.com/?q=%s\"]').value")) === 'https://find.example/?q=%s');
  await ask(st, 'settings.import', { settings: { search_custom: 'https://evil.example/?q=%s', shield_allow: [] }, code: false });
  await st.eval("document.querySelector('a[href=\"/licenses.txt\"]').click()");
  const legal = await b.page('oxide://settings/licenses.txt', 5000).catch(() => null);
  check('the licenses open from the settings', !!legal && /EasyList/.test(await legal.eval('document.body.innerText')), (await b.targets()).map((t) => t.url));
  await b.cmd('tab.close');
  check('a file from someone else cannot change where searches go', (await get()).search_custom === 'https://find.example/?q=%s');

  // ---- starting over
  await ask(st, 'settings.set', { density: 'roomy', ui_css: '.x { color: red }' });
  await sleep(200);
  const wipe = "document.querySelector('#backup .btn.danger')";
  await st.eval(`${wipe}.click()`);
  await sleep(100);
  await st.eval(`${wipe}.click()`);
  await until('defaults', async () => (await get()).density !== 'roomy');
  await st.eval(`${wipe}.click()`);
  await sleep(300);
  const asks = await st.eval(`${wipe}.textContent`);
  await st.eval("[...document.querySelectorAll('.toast button, #toast button')].at(-1)?.click()");
  await sleep(400);
  const back = await get();
  check('a third press asks again, so Undo still brings everything back', asks === 'Reset everything?' && back.density === 'roomy' && back.ui_css.includes('red'), [asks, back.density, back.ui_css]);

  // ---- new tab page
  await b.cmd('tab.new');
  const nt = await b.page('oxide://newtab');
  await ask(nt, 'settings.set', { pins: [{ title: 'A', url: 'https://a.example/' }, { title: 'B', url: 'https://b.example/' }] });
  await until('tiles', () => nt.eval("document.querySelectorAll('.site:not(.add)').length === 2"));
  await nt.eval("document.querySelectorAll('.site [aria-label^=Edit]')[1].click()");
  await until('dialog', () => nt.eval("!!document.querySelector('dialog[open]')"));
  await nt.eval("document.querySelectorAll('dialog input')[1].value = 'a.example'; document.querySelector('dialog form').requestSubmit()");
  await sleep(500);
  check('two shortcuts to one address become one', (await nt.eval("[...document.querySelectorAll('.site:not(.add):not([inert]) .cut')].map((e) => e.textContent).join()")) === 'B', await nt.eval("document.querySelector('.sites')?.innerText"));
  const errors = [...hist.errors(), ...bm.errors(), ...st.errors(), ...nt.errors()];
  check('no script errors on these pages', !errors.length, errors);
});

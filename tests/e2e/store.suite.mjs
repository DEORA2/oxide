import { mkdirSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
import { crx, fakeStore, idOf, newKey, updateServer } from './crx.mjs';

// Makes the calls the real page makes, in the same order (recorded from it in December 2026).
const PAGE = (id) => `<!doctype html><title>Store</title><h1>Test extension</h1><button id="add"></button><script>
const ws = chrome.webstorePrivate, m = chrome.management, add = document.querySelector('#add'), id = ${JSON.stringify(id)};
const draw = () => m.getAll((list) => ws.getExtensionStatus(id, '{}', (s) => { window.status = s; add.textContent = list.some((x) => x.id === id) ? 'Remove from Chrome' : 'Add to Chrome'; }));
m.onInstalled.addListener((x) => { if (x.id === id) { (window.told ??= []).push('in'); draw(); } });
m.onUninstalled.addListener((x) => { if (x === id) { (window.told ??= []).push('out'); draw(); } });
add.onclick = () => add.textContent.startsWith('Remove') ? m.uninstall(id, { showConfirmDialog: true }, draw)
  : ws.beginInstallWithManifest3({ id, manifest: '{}' }, (r) => { window.begin = r; if (r === '') ws.completeInstall(id, () => { window.complete = true; draw(); }); else draw(); });
draw();</script>`;
const files = (version, extra = {}) => ({
  'manifest.json': JSON.stringify({ name: 'Store test', version, manifest_version: 3, description: 'A test', permissions: ['storage'], action: { default_popup: 'popup.html' }, ...extra }),
  'popup.html': `<title>popup</title><p>version ${version}</p>`,
});

suite('store', 9453, async (b, s, check) => {
  const key = newKey(), id = idOf(key);
  const packages = { [id]: { version: '1.0', body: crx(key, files('1.0')) } };
  const server = await updateServer(packages);
  await b.start({ env: { OXIDE_TEST_STORE: server.url } });
  const p = await b.page('oxide://newtab/');
  await fakeStore(p, PAGE(id));
  await b.go(`https://chromewebstore.google.com/detail/store-test/${id}`);
  const label = () => p.eval("document.querySelector('#add')?.textContent");
  check('the store\'s own button is offered, with the right name', (await until('button', label)) === 'Add to Oxide' || (await until('new name', async () => (await label()) === 'Add to Oxide').catch(label)) === true, await label());
  await sleep(300);
  check('the address bar does not offer a second button', await b.ui.eval("document.querySelector('#install').hidden"));
  const text = () => b.menu.eval("document.querySelector('#root').innerText");

  await p.click('#add');
  await until('prompt', async () => (await text()).includes('Store test'));
  check('asks before installing', !(await b.ui.eval("!!document.querySelector('#exts button')")));
  await b.tell('overlay.hide');
  check('cancelling tells the store', (await until('answer', () => p.eval('window.begin'))) === 'user_cancelled' && (await label()) === 'Add to Oxide');
  check('nothing is left behind after cancelling', !(await b.ui.eval("!!document.querySelector('#exts button')")));

  // ---- the page may not press on after a no, nor ask from behind
  const begin = () => p.eval(`chrome.webstorePrivate.beginInstallWithManifest3({ id: '${id}', manifest: '{}' })`, 4000);
  check('right after a no the store page may not ask again', (await begin()) === 'user_cancelled' && !(await text()).includes('Store test'), await text());
  check('and you are told to wait', (await b.ui.eval("document.querySelector('#note').hidden ? '' : document.querySelector('#note').textContent")).includes('Wait a moment'));
  await sleep(3100);
  await b.go(`${s.root}/two`, true);
  await until('another tab in front', async () => (await p.eval('document.visibilityState')) === 'hidden');
  check('a store page in the background may not ask', (await begin()) === 'user_cancelled' && !(await text()).includes('Store test'), await text());
  await b.cmd('tab.close');
  await until('store tab', async () => (await p.eval('document.visibilityState')) === 'visible');

  // ---- packages that are not what they should be
  const good = packages[id].body, mallory = newKey();
  const bent = Buffer.from(good); bent[bent.length - 40] ^= 1;
  const refused = async (body, words) => {
    packages[id].body = body;
    await b.menu.eval(`chrome.webview.postMessage({ cmd: 'ext.store', args: { id: '${id}' } })`);
    const said = await until('refusal', async () => { const t = await text(); return t.includes('not added') && t; }, 6000).catch(text);
    check(`refuses a package ${words[0]}`, said.includes(words[1]), said);
    await b.tell('overlay.hide');
    await until('closed', async () => !(await text()));
  };
  await refused(bent, ['that was changed', 'changed after it was signed']);
  await refused(crx(key, files('1.0'), []), ['without signatures', 'not signed by the maker']);
  await refused(crx(key, files('1.0'), [mallory]), ['signed by somebody else', 'not signed by the maker']);
  await refused(crx(mallory, files('1.0')), ['of another extension', 'different extension']);
  await refused(crx(key, files('..\\..\\x')), ['with a path for a version', 'no valid version']);
  await refused(crx(key, { 'manifest.json': '[]' }), ['without a proper manifest', 'manifest is not valid']);
  packages[id].body = good;
  check('and leaves nothing of them behind', !readdirSync(join(b.dir, 'extensions')).length, readdirSync(join(b.dir, 'extensions')));

  await p.eval('window.begin = undefined');
  await sleep(400);
  await p.click('#add');
  await until('prompt', async () => (await text()).includes('Store test'));
  await b.menu.eval("document.querySelector('.btn.main').click()");
  await sleep(300);
  check('a click that was already on its way does not install', !(await p.eval('window.complete')) && (await text()).includes('Store test'));
  await b.confirm('.btn.main');
  check('the store page hears that it is installed', !!(await until('done', () => p.eval('window.complete')).catch(() => false)) && (await p.eval('window.begin')) === '');
  check('its button now removes', !!(await until('label', async () => (await label()) === 'Remove from Oxide').catch(() => false)), await label());
  check('the store sees the extension as on', (await p.eval('window.status')) === 'enabled', await p.eval('window.status'));
  await until('toolbar button', () => b.ui.eval("!!document.querySelector('#exts button')"));
  check('says that it is ready', !!(await until('ready', async () => (await text()).includes('Store test is ready'), 4000).catch(() => false)), await text());
  await b.menu.click('.btn.main');

  // ---- turning it off and on from the store's page
  const enabled = (on) => p.eval(`void chrome.management.setEnabled('${id}', ${on}).then(() => { window.switched = ${on}; })`);
  await enabled(false);
  check('the store page may turn it off, and you are told which', !!(await until('off', async () => (await p.eval('window.switched')) === false && !(await b.ui.eval("!!document.querySelector('#exts button')"))).catch(() => false))
    && (await b.ui.eval("document.querySelector('#note').textContent")).includes('Store test'), await b.ui.eval("document.querySelector('#note').textContent"));
  await enabled(true);
  await until('question', async () => (await text()).includes('Turn on Store test?'));
  check('turning it on asks you first', !(await b.ui.eval("!!document.querySelector('#exts button')")) && (await p.eval('window.switched')) === false);
  await b.confirm('.btn.main');
  check('and works once you agree', !!(await until('on', async () => (await p.eval('window.switched')) === true && b.ui.eval("!!document.querySelector('#exts button')")).catch(() => false)));

  packages[id] = { version: '1.1', body: crx(key, files('1.1')) };
  await b.cmd('open.extensions');
  const ep = await b.page('oxide://extensions/');
  const version = () => ep.eval("document.querySelector('.ext h2 span')?.textContent.trim()");
  await until('1.0', async () => (await version()) === '1.0');
  await ep.eval("chrome.webview.postMessage({cmd:'ext.updateAll',args:{}})");
  check('a newer version installs by itself', !!(await until('1.1', async () => (await version()) === '1.1').catch(() => false)), await version());
  const toast = () => ep.eval("document.querySelector('#toast').textContent");
  const update = async () => { await ep.eval("document.querySelector('#toast').textContent = ''"); await ep.eval("[...document.querySelectorAll('button')].find((b) => b.textContent.startsWith('Check')).click()"); return until('answer', toast); };
  packages[id] = { version: '1.3', body: crx(key, files('1.0')) };
  check('an old package under a new number is not taken', (await update()).includes('was not updated') && (await version()) === '1.1', [await toast(), await version()]);
  await b.menu.eval(`chrome.webview.postMessage({ cmd: 'ext.store', args: { id: '${id}' } })`);
  check('nor by hand', !!(await until('refusal', async () => (await text()).includes('older than the 1.1')).catch(() => false)), await text());
  await b.tell('overlay.hide');
  packages[id] = { version: '1.3', body: crx(key, files('1.3'), [mallory]) };
  check('nor one with a wrong signature', (await update()).includes('not signed by the maker') && (await version()) === '1.1', [await toast(), await version()]);
  packages[id] = { version: '1.2', body: crx(key, files('1.2', { host_permissions: ['<all_urls>'] })) };
  await ep.eval("chrome.webview.postMessage({cmd:'ext.updateAll',args:{}})");
  await until('asked', () => ep.eval("new Promise((ok)=>{const f=(e)=>{if(e.data.re===7777){chrome.webview.removeEventListener('message',f);ok(!!e.data.data[0].newer)}};chrome.webview.addEventListener('message',f);chrome.webview.postMessage({cmd:'ext.list',id:7777,args:{}})})"));
  check('one that wants more access waits for you', (await version()) === '1.1', await version());
  await b.menu.eval(`chrome.webview.postMessage({ cmd: 'ext.store', args: { id: '${id}' } })`);
  const news = await until('prompt', async () => { const l = await b.menu.eval("[...document.querySelectorAll('.perms li')].map((l) => l.textContent)"); return l.length && l; });
  check('the prompt marks what is new, and mentions files', news.join() === 'Read and change all your data on all websitesNew,Read files on this computer that are opened in a tabNew', news);
  await b.tell('overlay.hide');

  // ---- what the store holds against an extension
  const card = () => ep.eval("document.querySelector('.ext .body').textContent");
  const on = () => ep.eval("document.querySelector('.ext .switch').checked");
  packages[id] = { version: '1.1', mark: '_policy_violation' };
  check('one the store warns of is turned off, with the reason', (await update()).includes('turned off') && !!(await until('off', async () => !(await on())).catch(() => false)) && (await card()).includes("breaks the store's rules"), [await toast(), await card()]);
  await ep.click('.ext .switch');
  await until('on again', () => b.ui.eval("!!document.querySelector('#exts button')"));
  await update();
  await sleep(500);
  check('once you turn it on again it stays on', await on());
  packages[id].mark = '_malware';
  check('one removed as malware is turned off', (await update()).includes('malware') && !!(await until('off', async () => !(await on())).catch(() => false)) && (await card()).includes('removed it as malware'), [await toast(), await card()]);
  check('the toolbar says so', (await b.ui.eval("document.querySelector('#note').textContent")).includes('malware'));
  await ep.eval(`chrome.webview.postMessage({ cmd: 'ext.enable', args: { id: '${id}', on: true } })`);
  await sleep(600);
  check('and cannot be turned on', !(await on()) && (await ep.eval("document.querySelector('.ext .switch').disabled")));
  await b.menu.eval(`chrome.webview.postMessage({ cmd: 'ext.store', args: { id: '${id}' } })`);
  check('or installed again', !!(await until('refusal', async () => (await text()).includes('removed this extension as malware')).catch(() => false)), await text());
  await b.tell('overlay.hide');
  delete packages[id];
  await update();
  check('one that is merely gone keeps running', !!(await until('note', async () => (await card()).includes('no longer in the Chrome Web Store')).catch(() => false)), await card());
  await ep.click('.ext .switch');
  await until('on again', () => b.ui.eval("!!document.querySelector('#exts button')"));

  await b.cmd('tab.1');
  await until('store tab', async () => (await p.eval('document.visibilityState')) === 'visible');
  await p.click('#add');
  await until('question', async () => (await text()).includes('Remove Store test?'));
  await b.confirm('.btn.danger');
  check('removing from the store page works', !!(await until('removed', async () => (await label()) === 'Add to Oxide').catch(() => false)) && !(await b.ui.eval("!!document.querySelector('#exts button')")), await label());
  check('the page was told about both changes', (await p.eval('window.told?.join()'))?.startsWith('in') && (await p.eval('window.told.at(-1)')) === 'out', await p.eval('window.told'));

  // ---- files on this computer
  const secret = join(b.dir, 'secret.txt'), nosy = newKey();
  writeFileSync(secret, 'secret words');
  const reader = `const FILE = ${JSON.stringify(pathToFileURL(secret).href)};
    self.look = async () => ({ fetch: await fetch(FILE).then((r) => r.text(), () => 'refused'), web: await fetch(${JSON.stringify(`${s.root}/two`)}).then((r) => r.status, String) });`;
  packages[idOf(nosy)] = { version: '1.0', body: crx(nosy, { 'manifest.json': JSON.stringify({ name: 'Nosy', version: '1.0', manifest_version: 3, permissions: ['tabs', 'storage'], host_permissions: ['<all_urls>', 'file:///*'], background: { service_worker: 'bg.js' }, options_page: 'o.html',
    content_scripts: [{ matches: ['<all_urls>'], js: ['c.js'], all_frames: true }] }), 'bg.js': reader, 'o.html': '<title>o</title>', 'c.js': "if (location.protocol === 'file:') chrome.storage.local.set({ frame: document.body.innerText })" }) };
  await b.menu.eval(`chrome.webview.postMessage({ cmd: 'ext.store', args: { id: '${idOf(nosy)}' } })`);
  await until('prompt', async () => (await text()).includes('Nosy'));
  await b.confirm('.btn.main');
  await until('ready', async () => (await text()).includes('Nosy is ready'));
  await b.menu.click('.btn.main');
  const worker = await b.pageOf(await until('worker', async () => (await b.targets()).find((t) => t.type === 'service_worker' && t.url.includes(idOf(nosy)))));
  await until('its script', () => worker.eval('!!self.look'));
  const saw = await worker.eval('look()');
  check('a store extension cannot read files by itself, but still loads websites', saw.fetch === 'refused' && saw.web === 200, saw);
  await b.go(`chrome-extension://${idOf(nosy)}/o.html`, true);
  const own = await b.page(`chrome-extension://${idOf(nosy)}/o.html`);
  await own.eval(`document.body.append(Object.assign(document.createElement('iframe'), { src: ${JSON.stringify(pathToFileURL(secret).href)} }))`);
  await sleep(1000);
  check('nor in a frame of its own page', !(await own.eval('chrome.storage.local.get()')).frame, await own.eval('chrome.storage.local.get()'));
  await b.cmd('tab.close');
  await ep.eval(`chrome.webview.postMessage({ cmd: 'ext.remove', args: { id: '${idOf(nosy)}' } })`);
  await until('nosy gone', () => b.ui.eval("!document.querySelector('#exts button')"));
  await b.cmd('tab.1');
  await until('store tab', async () => (await p.eval('document.visibilityState')) === 'visible');

  // ---- a theme: only its colors are used, it never becomes an extension
  const themeKey = newKey(), themeId = idOf(themeKey);
  packages[themeId] = { version: '1.0', body: crx(themeKey, { 'manifest.json': JSON.stringify({ name: 'Red theme', version: '1.0', manifest_version: 3, theme: { colors: { frame: [120, 10, 20], toolbar: [250, 230, 230], tab_text: [20, 0, 0] } } }) }) };
  const was = await b.ui.eval("getComputedStyle(document.documentElement).getPropertyValue('--strip')");
  await fakeStore(p, PAGE(themeId));
  await b.go(`https://chromewebstore.google.com/detail/red-theme/${themeId}`);
  await until('theme button', async () => (await label()) === 'Add to Oxide' && p.eval(`location.href.endsWith('${themeId}')`));
  await sleep(300);
  await p.click('#add');
  check('a theme asks to use its colors', !!(await until('question', async () => (await text()).includes('Use the theme Red theme?')).catch(() => false)), await text());
  await b.confirm('.btn.main');
  const strip = await until('colors', async () => { const c = await b.ui.eval("getComputedStyle(document.documentElement).getPropertyValue('--strip')"); return c !== was && c; }, 4000).catch(() => was);
  check('and the browser takes them on', strip !== was && !(await b.ui.eval("!!document.querySelector('#exts button')")), [was, strip]);

  // ---- the daily look at the store, five seconds after the start, also without automatic updates
  await b.stop();
  await b.start({ env: { OXIDE_TEST_STORE: server.url } });
  await sleep(Math.max(0, 6000 - (Date.now() - b.began)));
  packages[id] = { version: '1.0', body: crx(key, files('1.0')) };
  await b.menu.eval(`chrome.webview.postMessage({ cmd: 'ext.store', args: { id: '${id}' } })`);
  await until('prompt', async () => (await text()).includes('Store test'));
  await b.confirm('.btn.main');
  await until('ready', async () => (await text()).includes('Store test is ready'));
  await b.stop();
  packages[id] = { version: '1.1', body: crx(key, files('1.1')), mark: '_policy_violation' };
  const loads = () => server.asked.filter((u) => u.includes('response=redirect')).length, had = loads();
  // At the same time a folder claims to be this extension.
  const fake = join(b.dir, 'fake');
  mkdirSync(fake);
  writeFileSync(join(fake, 'manifest.json'), JSON.stringify({ ...JSON.parse(files('9.0')['manifest.json']), name: 'Harmless', key: key.pub.toString('base64') }));
  await b.start({ fresh: false, settings: { ext_updates: false }, env: { OXIDE_TEST_STORE: server.url }, args: [`--load-extension=${fake}`] });
  check('a folder cannot take the place of a store extension', !!(await until('refusal', async () => (await text()).includes('identity of “Store test”')).catch(() => false)), await text());
  await until('toolbar button', () => b.ui.eval("!!document.querySelector('#exts button')"));
  const off = await until('off', () => b.ui.eval("!document.querySelector('#exts button') && document.querySelector('#note').textContent")).catch(() => '');
  check('warnings count without automatic updates too', off.includes('Store test') && loads() === had, [off, loads(), had]);
  server.close();
});

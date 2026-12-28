import { existsSync, mkdirSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
suite('data', 9414, async (b, s, check) => {
  const folder2 = join(b.dir, 'saved files');
  await b.start({ settings: { download_dir: resolve(folder2) } });
  mkdirSync(folder2, { recursive: true });
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");
  await b.go(`${s.root}/two`);
  await until('page', async () => (await active()).title === 'Second page');

  await b.cmd('bookmark.toggle');
  await until('bookmark menu', () => b.menu.eval("document.querySelector('h1')?.textContent==='Bookmark added'"));
  await b.menu.eval("document.querySelectorAll('.input')[1].value='Work';document.querySelector('form').requestSubmit()");
  const folder = await until('folder on the bar', () => b.ui.eval("[...document.querySelectorAll('.mark')].map(m=>m.textContent).join()").then((t)=>t==='Work'&&t), 4000).catch(() => '');
  check('bookmark saved into a folder on the bar', folder === 'Work', folder);

  await b.cmd('open.history');
  const hist = await b.page('oxide://history');
  const row = await until('history', () => hist.eval("document.querySelector('.item .t')?.textContent"));
  check('history lists the visit', row === 'Second page', row);
  await hist.click('.item .tool');
  check('history entry can be removed', !!(await until('gone', () => hist.eval("!document.querySelector('.item')"), 4000).catch(() => false)));

  await b.cmd('open.bookmarks');
  const bm = await b.page('oxide://bookmarks');
  await until('import button', () => bm.eval("!!document.querySelector('input[type=file]')"));
  const html = '<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><p><DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Bar</H3><DL><p><DT><A HREF="https://a.example/">A &amp; B</A></DL><p><DT><H3>Reading</H3><DL><p><DT><A HREF="https://b.example/">B</A><DT><A HREF="javascript:alert(1)">bad</A></DL><p></DL>';
  await bm.eval(`(()=>{const f=document.querySelector('input[type=file]');const d=new DataTransfer;d.items.add(new File([${JSON.stringify(html)}],'b.html'));f.files=d.files;f.dispatchEvent(new Event('change'))})()`);
  const got = await until('import', async () => { const t = await bm.eval("[...document.querySelectorAll('h2,.item .t')].map(e=>e.textContent)"); return t.length >= 6 && t; }, 4000).catch(() => bm.eval("document.body.innerText"));
  check('imports a bookmarks file and skips script links', JSON.stringify(got) === JSON.stringify(['Bookmarks bar', 'A & B', 'Reading', 'B', 'Work', 'Second page']), got);

  await b.go(`${s.root}/file.bin`, true);
  await b.cmd('open.downloads');
  const dl = await b.page('oxide://downloads');
  const ask = () => dl.eval(`new Promise(d=>{const f=(e)=>{if(e.data.re===77777){chrome.webview.removeEventListener('message',f);d(e.data.data)}};chrome.webview.addEventListener('message',f);chrome.webview.postMessage({cmd:'downloads.list',id:77777,args:{}})})`);
  const d = await until('download', async () => { const x = (await ask())[0]; return x?.state === 'done' && x; }, 8000).catch(ask);
  check('file downloads into the chosen folder', d?.path && dirname(d.path) === resolve(folder2) && existsSync(d.path) && statSync(d.path).size === 300000, d);
  const text = await until('download row', async () => { const t = await dl.eval("document.querySelector('.dl')?.innerText"); return t?.includes('293 KB') && t; }, 3000).catch(() => dl.eval('document.body.innerText'));
  check('download is listed with its size', text.replaceAll('\n', '').includes('oxide test file.bin') && text.includes('293 KB'), text);

  // Small files that finish at once in a new tab: WebView2 loses the end of some of these.
  for (let i = 0; i < 6; i++) { await b.go(`${s.root}/file.bin?${i}`, true); await sleep(150); }
  const seven = await until('all done', async () => { const x = await ask(); return x.length === 7 && x.every((d) => d.state === 'done') && x; }, 8000).catch(ask);
  check('several quick downloads all finish', seven.length === 7 && seven.every((d) => d.state === 'done' && statSync(d.path).size === 300000), seven.map((d) => d.state));
  await b.cmd('tab.new');
  await until('new tab', async () => (await active()).url === 'oxide://newtab/');
  await until('its page', async () => (await b.targets()).some((t) => t.url === 'oxide://newtab/'));
  await sleep(200);
  await b.go(`${s.root}/file.bin?here`);
  await until('eighth', async () => (await ask()).length === 8);
  await sleep(500);
  const here = [];
  for (const t of (await b.targets()).filter((t) => t.url === 'oxide://newtab/')) { const p = await b.pageOf(t); here.push(await Promise.race([sleep(1500, 'silent'), p.eval(`new Promise(d=>{const f=(e)=>{if(e.data.re===66666)d('answers')};chrome.webview.addEventListener('message',f);chrome.webview.postMessage({cmd:'info',id:66666,args:{}})})`)])); }
  check('a page of ours still works after starting a download', here.length > 0 && here.every((x) => x === 'answers'), here);

  await b.cmd('open.settings');
  const st = await b.page('oxide://settings');
  await until('settings', () => st.eval("!!document.querySelector('#blocking')"));
  await st.eval("(()=>{const e=[...document.querySelectorAll('select')][0];e.value='light';e.dispatchEvent(new Event('change'))})()");
  await until('light theme', () => b.ui.eval("matchMedia('(prefers-color-scheme: light)').matches"), 4000).catch(() => {});
  check('theme applies to the whole browser', await b.ui.eval("matchMedia('(prefers-color-scheme: light)').matches"));
  await st.eval("chrome.webview.postMessage({cmd:'settings.set',args:{gpc:true,shield:'nonsense'}})");
  await sleep(200);
  await b.go(`${s.root}/two?after`, true);
  await until('page', async () => (await active()).url.endsWith('?after'));
  check('a malformed setting is ignored as a whole', !s.hits.at(-1).headers['sec-gpc'], s.hits.at(-1).headers['sec-gpc']);
  await st.eval("chrome.webview.postMessage({cmd:'settings.set',args:{gpc:true}})");
  await sleep(200);
  await b.go(`${s.root}/two?gpc`, true);
  await until('request', () => s.hits.some((h) => h.url === '/two?gpc'));
  check('privacy signal is sent when turned on', s.hits.find((h) => h.url === '/two?gpc').headers['sec-gpc'] === '1');

  await b.cmd('win.private');
  const main = b.ui;
  const other = await until('private window', async () => (await b.targets()).find((t) => t.url.startsWith('oxide://chrome') && t.id !== main.target.id));
  const { Browser } = await import('./browser.mjs');
  const pb = Object.assign(Object.create(Browser.prototype), b, { pages: new Map() });
  pb.targets = async () => (await b.targets()).filter((t) => t.id === other.id);
  pb.ui = await pb.page('oxide://chrome');
  await until('private toolbar', () => pb.ui.eval("document.documentElement.classList.contains('private')"));
  await pb.go(`${s.root}/?secret`);
  await until('private page', () => s.hits.some((h) => h.url === '/?secret'));
  await sleep(600);
  const h2 = await b.page('oxide://history');
  const found = await h2.eval(`new Promise(d=>{const f=(e)=>{if(e.data.re===88888)d(e.data.data)};chrome.webview.addEventListener('message',f);chrome.webview.postMessage({cmd:'history.list',id:88888,args:{query:'secret'}})})`);
  check('private browsing leaves no history', found.length === 0, found);
  await pb.cmd('win.close');
  await until('private window closed', async () => (await b.targets()).filter((t) => t.url.startsWith('oxide://chrome')).length === 1);
});

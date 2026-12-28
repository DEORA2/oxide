import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
suite('browsing', 9412, async (b, s, check) => {
  await b.start();
  const tabs = () => b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>t.data.title||t.data.url)");
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");
  const address = () => b.ui.eval("document.querySelector('#url').value");
  await b.go(`${s.root}/`);
  const p = await b.page(`${s.root}/`);
  await until('title', async () => (await active()).title === 'Home');
  check('address bar shows the page', (await address()) === s.root, await address());
  await p.eval("chrome.webview?.postMessage({cmd:'go',args:{text:'oxide://settings/',newTab:true}}); chrome.webview?.postMessage({cmd:'cmd',args:{name:'tab.new'}})");
  await sleep(500);
  check('messages from websites are not acted on', (await tabs()).length === 1 && (await active()).title === 'Home', await tabs());

  await p.click('#next');
  await until('second page', async () => (await active()).title === 'Second page');
  await b.cmd('nav.back');
  await until('back', async () => (await active()).title === 'Home');
  await b.cmd('nav.forward');
  await until('forward', async () => (await active()).title === 'Second page');
  check('links, back and forward', true);
  await b.cmd('nav.back'); await until('home', async () => (await active()).title === 'Home');
  await b.cmd('nav.back');
  const back = await b.page('oxide://newtab');
  check('going back to the new tab page works', await until('new tab page', () => back.eval("!!document.querySelector('.new form')"), 6000).catch(() => false));

  await b.go(`${s.root}/attack`);
  const a = await b.page(`${s.root}/attack`);
  await a.click('#s').catch(() => {});
  await a.eval("location.href='oxide://settings/'").catch(() => {});
  await a.eval("window.open('oxide://settings/')").catch(() => {});
  await sleep(700);
  check('websites cannot open browser pages', !(await b.targets()).some((t) => t.url.startsWith('oxide://settings')), (await b.targets()).map((t) => t.url));
  check('websites cannot read browser pages', (await a.eval("fetch('oxide://settings/').then(()=>'read',()=>'refused')")) === 'refused');

  await b.go(`${s.root}/two`, true);
  await until('two tabs', async () => (await active())?.title === 'Second page');
  await b.cmd('tab.new');
  await until('new tab', async () => (await active())?.url.startsWith('oxide://newtab'));
  const id = (await b.ui.eval("[...document.querySelectorAll('.tab')].find(t=>t.data.title==='Second page').data")).id;
  await b.tell('tab.pin', { id, on: true });
  await until('pinned first', async () => (await tabs())[0] === 'Second page');
  check('pinned tab moves to the front', true);
  const n = (await tabs()).length;
  await b.tell('tab.activate', { id });
  await b.cmd('tab.close');
  await until('closed', async () => (await tabs()).length === n - 1);
  await b.cmd('tab.reopen');
  await until('reopened', async () => (await tabs()).length === n && (await active()).title === 'Second page');
  check('closed tab can be reopened', true);

  const port = new URL(s.root).port;
  await b.go(`127.0.0.1:${port}/two`);
  await until('typed address', async () => (await active()).url === `${s.root}/two`);
  check('typed local address opens', true);
  await b.go(`localhost.localdomain.test:${port}/`);
  await sleep(300);
  const sug = await b.ui.eval(`new Promise(d=>{const f=(e)=>{if(e.data.re===99999){chrome.webview.removeEventListener('message',f);d(e.data.data)}};chrome.webview.addEventListener('message',f);chrome.webview.postMessage({cmd:'suggest',id:99999,args:{text:'second',rect:{left:100,right:700,bottom:78}}})})`);
  check('address bar suggests from history', sug.some((x) => x.kind === 'history' && x.title === 'Second page'), sug);
  await b.tell('overlay.hide');

  await b.go(`${s.root}/`);
  await until('home again', async () => (await active()).title === 'Home');
  await sleep(1800); // session is saved after a short pause
  const was = await tabs();
  check('closes cleanly before restarting', (await b.stop()) === 0);
  await b.start({ fresh: false });
  await until('restored title', async () => (await active()).title === 'Home').catch(() => {});
  const now = await tabs();
  check('tabs come back after a restart', JSON.stringify(now) === JSON.stringify(was), { was, now });
  await b.page(s.root);
  await sleep(500);
  const live = (await b.targets()).filter((t) => t.url.startsWith(s.root)).length;
  check('only the active tab is loaded at start', live === 1, live);
});

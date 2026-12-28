// How a new tab comes into sight, and where its tab can be clicked.
import { createServer } from 'node:http';
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
import { deck } from './deck.mjs';

suite('opening', 9542, async (b, s, check) => {
  const { all, active, is, mouse, tab } = await deck(b, s, check);
  const dark = '<body style="background:#143">words';
  const server = createServer((q, r) => {
    const u = new URL(q.url, 'http://x');
    if (u.pathname === '/favicon.ico') { r.writeHead(404); return r.end(); }
    r.writeHead(200, { 'Content-Type': 'text/html' });
    if (u.pathname === '/old') return r.end(`<title>Old</title><script>window.log=[];document.addEventListener('visibilitychange',()=>log.push([document.visibilityState,Date.now()]))</script>${dark}<button onclick="const w=window.open('');w.document.write('<title>Written</title><p>written by its opener')">write</button>`);
    if (u.pathname === '/asks') return r.end('<script>alert(1)</script>');
    setTimeout(() => r.end(`<title>New</title>${u.searchParams.has('empty') ? '' : dark}`), +u.searchParams.get('ms') || 0);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const root = `http://127.0.0.1:${server.address().port}`;
  await b.go(`${root}/old`, true);
  const old = await b.page(`${root}/old`);
  const front = async () => { await b.tell('tab.activate', { id: (await all()).find((t) => t.title === 'Old').id }); await until('the old page', () => old.eval("document.visibilityState==='visible'")); await old.eval('window.used=1,location.reload()'); await until('it anew', () => old.eval("!window.used&&document.readyState==='complete'").catch(() => false)); await sleep(100); }; // a page may open only a few tabs
  const open = (path) => old.eval(`(window.at=Date.now(),window.made=window.open(${JSON.stringify(path)}),at)`, 5000, true);
  const gone = () => until('the old page to go', () => old.eval("log.find((l)=>l[0]==='hidden')?.[1]"), 5000);
  // Where the pages lie in the window. The toolbar begins at the left edge as well, but at the top.
  const inside = async () => { const r = (await b.stack()).filter((r) => r.top > 40 && r.width > 300); return r.length === 1 && r[0].left < 20 && r[0].left >= 0; };

  // ---- the page before stays until the new one has been painted
  await front();
  await until('the first page to be in sight', inside); // or there would be nothing to keep
  const names = b.ui.eval("new Promise((ok)=>{const s=new Set(),t=performance.now();const look=()=>{const d=document.querySelector('.tab.on')?.data;if(d)s.add(`${d.title}|${d.url}`);performance.now()-t<1200?setTimeout(look,5):ok([...s])};look()})");
  let at = await open('/new?ms=350');
  let p = await b.page(`${root}/new?ms=350`);
  const painted = await until('its first paint', () => p.eval("(()=>{const e=performance.getEntriesByType('paint')[0];return e&&performance.timeOrigin+e.startTime})()"));
  let hidden = await gone();
  check('the page before a new tab stays until the new one is painted', hidden >= painted - 5 && hidden - painted < 400, [painted - at, hidden - at]);
  check('then the new page is where it belongs', await inside(), await b.stack());
  const said = await names;
  check('a tab whose page is still coming says so, not "about:blank"', !said.some((n) => n.includes('about:blank')) && said.some((n) => n === '|') && said.some((n) => n === `New|${root}/new?ms=350`), said);

  await front();
  at = await open('/new?ms=2600');
  hidden = await gone();
  check('a slow page does not keep the one before for long', hidden - at > 600 && hidden - at < 1500, hidden - at);
  await b.page(`${root}/new?ms=2600`);
  await until('the slow page', inside, 6000).then(() => check('a slow page comes into sight', true), () => check('a slow page comes into sight', false));

  await front();
  at = await open('/new?empty&ms=1');
  hidden = await gone();
  check('a page with nothing on it comes into sight too', hidden - at < 800 && await inside(), hidden - at);

  await front();
  at = Date.now();
  await old.click('button');
  hidden = await gone();
  check('so does one that its opener writes', hidden - at < 1200 && await inside(), hidden - at);
  await is('which has the name it was given', async () => { const t = await active(); return `${t.title}|${t.url}`; }, 'Written|about:blank');

  await front();
  await old.eval("window.later=()=>{const w=window.open('about:blank');setTimeout(()=>w.location='/new?later',400)};document.querySelector('button').onclick=later");
  await old.click('button');
  p = await b.page(`${root}/new?later`);
  const came = await until('its first paint', () => p.eval("(()=>{const e=performance.getEntriesByType('paint')[0];return e&&performance.timeOrigin+e.startTime})()"));
  hidden = await gone();
  check('a tab that is opened empty and sent on afterwards shows no empty page either', hidden >= came - 5, hidden - came);

  await front();
  await old.eval("document.querySelector('button').onclick=()=>{const w=window.open('/new?ms=20000');w.document.body.innerHTML='<p>not from there</p>'}");
  await old.click('button');
  await gone();
  await until('it to come into sight', inside, 8000);
  await is('what an opener wrote never stands under an empty address', async () => (await active()).url, 'about:blank');
  await b.cmd('tab.close');

  await front();
  at = await open('/asks');
  const asked = await until('the page that asks', async () => (await inside()) && Date.now(), 6000);
  check('a page that asks something before it paints does not do so out of sight', asked - at < 3500, asked - at);
  await b.cmd('tab.close');

  await front();
  await b.cmd('tab.new');
  await gone();
  check('the new tab page comes into sight', await inside(), await b.stack());
  for (const t of (await all()).slice(6)) await b.tell('tab.close', { id: t.id });
  await is('only the first tabs are left', async () => (await all()).length, 6);
  await b.go('oxide://settings/', true);
  const st = await b.page('oxide://settings/');
  const set = (args) => st.eval(`chrome.webview.postMessage(${JSON.stringify({ cmd: 'settings.set', args })})`);

  // ---- tabs reach the upper edge
  await b.tell('tab.group', { id: (await all())[2].id, to: 0 });
  await until('a group', () => b.ui.eval("!!document.querySelector('.group')"));
  await b.tell('overlay.hide');
  await sleep(400);
  /** What a click finds at the top, bottom, left and right edge of every tab and label. */
  const missed = () => b.ui.eval(`(()=>{const bad=[],strip=document.querySelector('#strip').getBoundingClientRect();
    for(const e of document.querySelectorAll('.tab,.group,#add')){const r=e.getBoundingClientRect(),g=e.matches('.tab')?0:3;
      for(const x of [r.left+.5-g,r.left+r.width/2,r.right-1.5+g/2])for(const y of [0,1,3,6,strip.height-1]){const h=document.elementFromPoint(x,y)?.closest('.tab,.group,#add');if(h!==e)bad.push([e.className||e.id,Math.round(x-r.left),y,h?.className||h?.id||''])}}return bad})()`);
  const click = async (x, y) => { await mouse('mousePressed', x, y); await mouse('mouseReleased', x, y); };
  const middle = (l) => b.ui.eval(`(()=>{const r=(${tab(l)}).getBoundingClientRect();return r.x+r.width/2})()`);
  for (const shape of ['round', 'pill', 'square']) for (const density of ['compact', 'normal', 'roomy']) {
    await set({ tab_shape: shape, density });
    await sleep(150);
    const m = await missed();
    if (m.length) check(`no gap around tabs: ${shape}, ${density}`, false, m.slice(0, 6));
  }
  await set({ tab_shape: 'round', density: 'normal' });
  await sleep(150);
  check('no shape or size leaves a gap above or between tabs', (await missed()).length === 0, await missed());
  await b.cmd('win.max');
  await until('the large window', () => b.ui.eval("document.documentElement.classList.contains('max')"));
  await sleep(400);
  const tops = await b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>t.getBoundingClientRect().top)");
  check('in a maximized window tabs begin at the very top', tops.every((t) => t === 0) && (await missed()).length === 0, [tops, await missed()]);
  await click(await middle('D'), 0);
  await is('a click on the uppermost line of the screen chooses the tab', async () => (await active()).title[0], 'D');
  await click(0, 0);
  await is('a click into the corner of the screen chooses the first tab', async () => (await active()).title[0], 'A');
  await b.ui.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: 0, y: 0, button: 'middle', buttons: 4, clickCount: 1 });
  await b.ui.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 0, y: 0, button: 'middle', buttons: 0, clickCount: 1 });
  await is('and a middle click there closes it', async () => (await all())[0].title[0], 'B');
  const fits = await b.ui.eval("(()=>{const x=document.querySelector('.tab.on .x').getBoundingClientRect();const e=document.elementFromPoint(x.x+x.width/2,x.y+2);return !!e.closest('.x')})()");
  check('the button that closes a tab stays above that', fits);
  await b.cmd('win.min');
  await sleep(500);
  check('minimizing it changes nothing about its tabs', await b.ui.eval("document.documentElement.classList.contains('max')"));
  server.closeAllConnections(); server.close();
});

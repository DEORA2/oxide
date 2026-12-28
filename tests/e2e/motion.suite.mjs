import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';

suite('motion', 9463, async (b, s, check) => {
  await b.start({ settings: { motion: 'normal' } });
  const tabs = () => b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>t.data.id)");
  const moving = (page, sel) => page.eval(`document.getAnimations().filter(a=>a.effect.target?.closest?.('${sel}')).length`);
  const calm = (page) => until('stillness', () => page.eval("document.getAnimations().filter(a=>a.effect.getComputedTiming().iterations!==Infinity&&a.playState==='running').length===0&&!document.querySelector('.gone')"), 4000).then(() => true, () => false);
  await sleep(600);

  // ---- tabs
  await b.ui.eval("window.log=[];new MutationObserver((l)=>{for(const m of l)for(const n of m.addedNodes)if(n.matches?.('.tab'))requestAnimationFrame(()=>log.push([n.getAnimations().length,document.querySelectorAll('.tab').length]))}).observe(document.querySelector('#tabs'),{childList:true})");
  await b.cmd('tab.new');
  await until('tab', async () => (await tabs()).length === 2);
  await until('logged', () => b.ui.eval('log.length'));
  check('a new tab slides in', (await b.ui.eval('log[0][0]')) > 0, await b.ui.eval('log'));
  check('and then rests', await calm(b.ui));
  await b.cmd('tab.close');
  await until('one tab', async () => (await tabs()).length === 1);
  check('a closed tab leaves the list at once and fades', (await b.ui.eval("document.querySelectorAll('.gone').length")) <= 1 && (await calm(b.ui)));
  for (let i = 0; i < 8; i++) await b.cmd('tab.new');
  for (let i = 0; i < 5; i++) { await b.cmd('tab.close'); await b.cmd('tab.new'); await b.cmd('tab.close'); }
  await until('four tabs', async () => (await tabs()).length === 4);
  const rest = await calm(b.ui);
  const places = await b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>{const r=t.getBoundingClientRect();return[Math.round(r.left),Math.round(r.right),t.style.translate,getComputedStyle(t).opacity]})");
  check('many quick changes end in a tidy row', rest && places.every((p, i) => p[2] === '' && p[3] === '1' && (!i || p[0] >= places[i - 1][1] - 1)), places);

  // Closing tabs one after another with the mouse: the next close button moves under the pointer.
  for (let i = 0; i < 12; i++) await b.cmd('tab.new');
  await until('sixteen tabs', async () => (await tabs()).length === 16);
  await calm(b.ui);
  const third = "document.querySelectorAll('.tab')[3]";
  const width = await b.ui.eval(`${third}.offsetWidth`);
  await b.ui.eval(`${third}.querySelector('.x').click()`);
  await until('fifteen', async () => (await tabs()).length === 15);
  await sleep(300);
  const kept = await b.ui.eval(`${third}.offsetWidth`);
  await b.ui.eval("document.querySelector('#strip').dispatchEvent(new PointerEvent('pointerleave'))");
  await calm(b.ui);
  check('tab widths wait until the pointer leaves', Math.abs(kept - width) <= 1 && (await b.ui.eval(`${third}.offsetWidth`)) > width, [width, kept, await b.ui.eval(`${third}.offsetWidth`)]);
  for (let i = 0; i < 13; i++) await b.cmd('tab.close');
  await until('two', async () => (await tabs()).length === 2);

  // ---- menus
  const text = () => b.menu.eval("document.querySelector('#root').innerText");
  const open = (id) => b.ui.eval(`document.querySelector('#${id}').click()`);
  const seen = () => b.menu.eval("document.visibilityState==='visible'&&!document.querySelector('#card').matches('.wait,.empty')");
  await open('menu');
  await until('menu', async () => (await text()).includes('New private window') && (await seen()));
  check('a menu settles', await calm(b.menu));
  const whole = () => b.menu.eval("(()=>{const c=document.querySelector('#card').getBoundingClientRect();return[Math.round(c.height),Math.round(document.querySelector('#root').getBoundingClientRect().height),innerHeight,Math.round(c.bottom)]})()");
  const [tall] = await whole();
  await b.menu.eval("[...document.querySelectorAll('#root button')].find(e=>e.innerText.startsWith('Tools')).click()");
  await until('tools', async () => (await text()).includes('Task manager'));
  check('it changes size smoothly', (await b.menu.eval("document.querySelector('#card').getAnimations().length")) > 0 || (await whole())[0] < tall);
  await calm(b.menu);
  await sleep(150);
  const end = await whole();
  check('and ends as large as its content', end[0] < tall && Math.abs(end[0] - end[1]) <= 3 && end[3] <= end[2] && end[2] - end[3] < 60, end);
  await b.tell('overlay.hide');
  check('it closes completely', !!(await until('closed', async () => (await text()) === '' && (await b.menu.eval('document.visibilityState')) === 'hidden', 3000).catch(() => false)), [await text(), await b.menu.eval('document.visibilityState')]);
  await sleep(300);
  for (const id of ['menu', 'downloads', 'shield', 'extmenu', 'menu', 'downloads']) { await open(id); await sleep(40); }
  await sleep(700);
  check('switching quickly between menus ends with the last one', (await seen()) && (await text()).includes('All downloads'), await text());
  for (let i = 0; i < 5; i++) { await b.tell('overlay.hide'); await sleep(30); await open('menu'); await sleep(280); }
  await sleep(500);
  check('closing and opening in quick turns leaves a working menu', (await seen()) && (await text()).includes('New tab'), await text());
  await b.tell('overlay.hide');
  await sleep(300);

  // ---- bookmarks bar
  for (const n of ['a', 'b', 'c']) await b.tell('bookmark.save', { url: `https://${n}.example/`, title: n.toUpperCase() });
  const marks = () => b.ui.eval("[...document.querySelectorAll('.mark')].map(m=>m.textContent).join('')");
  await until('bookmarks', async () => (await marks()) === 'ABC');
  await calm(b.ui);
  const [from, to] = await b.ui.eval("(()=>{const m=[...document.querySelectorAll('.mark')],c=(e)=>{const r=e.getBoundingClientRect();return[r.x+r.width/2,r.y+r.height/2]};return[c(m[2]),c(m[0])]})()");
  const mouse = (type, x, y) => b.ui.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
  await mouse('mousePressed', ...from);
  for (let i = 1; i <= 10; i++) { await mouse('mouseMoved', from[0] + ((to[0] - 8 - from[0]) * i) / 10, from[1]); await sleep(20); }
  await mouse('mouseReleased', to[0] - 8, to[1]);
  await sleep(500);
  check('bookmarks can be dragged into another order', (await marks()) === 'CAB' && (await b.ui.eval("[...document.querySelectorAll('.mark')].every(m=>!m.style.translate)")), await marks());
  await b.go('oxide://bookmarks/');
  const bm = await b.page('oxide://bookmarks/');
  const list = await until('list', async () => { const t = await bm.eval("[...document.querySelectorAll('.item .t')].map(e=>e.textContent).join('')"); return t.length === 3 && t; });
  check('and the order is kept', list === 'CAB', list);

  // ---- smoothness: how evenly frames come while tabs open and close
  const frames = await b.ui.eval(`new Promise((ok)=>{const t=[];let last=performance.now();const end=last+1500;const step=(n)=>{t.push(n-last);last=n;n<end?requestAnimationFrame(step):ok(t.slice(2))};requestAnimationFrame(step);
    let i=0;const id=setInterval(()=>{chrome.webview.postMessage({cmd:'cmd',args:{name:i%2?'tab.close':'tab.new'}});if(++i>7)clearInterval(id)},170)})`);
  frames.sort((x, y) => x - y);
  const at = (p) => frames[Math.floor(frames.length * p)];
  console.log(`     frames while tabs open and close: ${frames.length} in 1.5 s, typical ${at(0.5).toFixed(1)} ms, slowest 5% ${at(0.95).toFixed(1)} ms, longest ${frames.at(-1).toFixed(0)} ms`);
  check('most frames arrive on time', at(0.9) < 25, [at(0.5), at(0.9), frames.at(-1)]);

  // ---- none for those who want none
  await b.ui.eval("window.log.length=0");
  await b.cmd('open.settings');
  const st = await b.page('oxide://settings');
  await st.eval("chrome.webview.postMessage({cmd:'settings.set',args:{motion:'off'}})");
  await until('no motion', () => b.ui.eval("parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--pace'))===0"));
  await sleep(100);
  await b.ui.eval("window.log.length=0");
  await b.cmd('tab.new');
  await until('logged', () => b.ui.eval('log.length'));
  check('nothing moves when animations are off', (await b.ui.eval('log[0][0]')) === 0 && (await moving(b.ui, '#tabs')) === 0, await b.ui.eval('log'));
  await st.eval("chrome.webview.postMessage({cmd:'settings.set',args:{motion:'auto'}})");
  await b.ui.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  await sleep(200);
  await b.ui.eval("window.log.length=0");
  await b.cmd('tab.new');
  await until('logged', () => b.ui.eval('log.length'));
  check('nor when Windows is set to show none', (await b.ui.eval('log[0][0]')) === 0, await b.ui.eval('log'));
});

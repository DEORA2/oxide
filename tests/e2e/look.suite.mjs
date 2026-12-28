import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';

suite('look', 9462, async (b, s, check) => {
  // A settings file from an older version that had only an on/off switch for the bookmarks bar, with one broken value.
  await b.start({ settings: { bookmarks_bar: false, tab_width: 'wide', sleep_minutes: 5 } });
  let calls = 1e6;
  const ask = (page, cmd, args = {}) => page.eval(`new Promise(d=>{const f=(e)=>{if(e.data.re===${++calls}){chrome.webview.removeEventListener('message',f);d(e.data.data)}};chrome.webview.addEventListener('message',f);chrome.webview.postMessage(${JSON.stringify({ cmd, args, id: calls })})})`);
  const color = (page, name) => page.eval(`getComputedStyle(document.documentElement).getPropertyValue('${name}').trim()`);
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");

  const nt = await b.page('oxide://newtab/');
  await b.go('oxide://settings/', true);
  const st = await b.page('oxide://settings/');
  await until('settings', () => st.eval("!!document.querySelector('#look .cards')"));
  const saved = () => ask(st, 'settings.get').then((d) => d.settings);
  const set = (change) => ask(st, 'settings.set', change);
  const now = await saved();
  check('old settings files keep working, and one bad value costs only itself', now.bookmarks_show === 'never' && now.tab_width === 220 && now.sleep_minutes === 5 && (await b.ui.eval("document.querySelector('#marks').hidden")), [now.bookmarks_show, now.tab_width, now.sleep_minutes]);

  // ---- colors
  await set({ theme: 'light' });
  await until('light', async () => (await color(b.ui, '--surface')) !== '' && b.ui.eval("matchMedia('(prefers-color-scheme: light)').matches"));
  const before = await color(b.ui, '--strip');
  await st.eval("[...document.querySelectorAll('#look .cards [role=radio]')].find(e=>e.textContent==='Ocean').click()");
  const everywhere = async (name) => [await color(b.ui, name), await color(b.menu, name), await color(st, name), await color(nt, name)];
  const alike = await until('new colors', async () => { const c = await everywhere('--strip'); return c.every((x) => x === c[0]) && c[0] !== before && c; }, 4000).catch(() => everywhere('--strip'));
  check('a color theme reaches the toolbar, menus and pages', alike.every((x) => x === alike[0]) && alike[0] !== before, [before, alike]);
  await st.eval("(()=>{const e=document.querySelector('[aria-label=\"Any other accent color\"]');e.value='#ffee00';e.dispatchEvent(new Event('input',{bubbles:true}))})()");
  await until('accent', async () => (await saved()).accent === '#ffee00');
  const lum = (c) => { const v = (c.startsWith('#') ? [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16)) : c.match(/\d+/g).map(Number)).map((x) => ((x / 255) <= 0.04045 ? x / 255 / 12.92 : ((x / 255 + 0.055) / 1.055) ** 2.4)); return 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]; };
  const contrast = (a, c) => { const [x, y] = [lum(a), lum(c)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
  await sleep(200);
  const [acc, surface] = [await color(b.ui, '--accent'), await color(b.ui, '--surface')];
  check('an accent that would be unreadable is darkened until it is', acc !== '#ffee00' && contrast(acc, surface) >= 4.5, [acc, surface]);

  // ---- sizes: what Windows gives the toolbar has to be what the page needs
  await set({ bookmarks_show: 'always' });
  const fits = () => b.ui.eval("[document.querySelector('#marks').getBoundingClientRect().bottom,innerHeight]");
  const wrong = [];
  for (const density of ['compact', 'normal', 'roomy']) for (const ui_size of [90, 100, 125, 150]) {
    await set({ density, ui_size });
    const r = await until('fit', async () => { const [a, h] = await fits(); return Math.abs(a - h) <= 1 && [a, h]; }, 1500).catch(() => null);
    if (!r) wrong.push([density, ui_size, ...(await fits())]);
  }
  check('the toolbar has the right height in every spacing and size', !wrong.length, wrong);
  await set({ density: 'normal', ui_size: 100 });

  // ---- toolbar
  await set({ toolbar: ['menu', 'home', 'home', 'shield', 'back'] });
  const order = await until('buttons', async () => { const o = await b.ui.eval("[...document.querySelectorAll('#bar > :not([hidden])')].map(e=>e.id).filter(i=>i&&i!=='line').join()"); return o.startsWith('home') && o; }, 3000).catch(() => '');
  check('buttons can be chosen and moved, and the address bar always stays', order === 'home,shield,back,address,menu', order);
  await until('Reset button', () => st.eval("!document.querySelector('#toolbar .reset').hidden&&document.querySelectorAll('#toolbar .rows .switch:checked').length===4"));
  await st.eval("document.querySelector('#toolbar .reset').click()");
  await until('reset', async () => (await saved()).toolbar.length === 7);
  await st.eval("[...document.querySelectorAll('#toast button')].find(e=>e.textContent==='Undo').click()");
  check('a section can be reset, and that undone', !!(await until('undone', async () => (await saved()).toolbar.join() === 'home,shield,back,address', 3000).catch(() => false)), (await saved()).toolbar);
  await set({ toolbar: ['back', 'forward', 'reload', 'address', 'shield', 'extensions', 'downloads'], bookmarks_show: 'newtab' });
  await until('no bookmarks bar', () => b.ui.eval("document.querySelector('#marks').hidden"));
  await b.cmd('tab.1');
  check('the bookmarks bar can show on new tabs only', !!(await until('bookmarks bar', () => b.ui.eval("!document.querySelector('#marks').hidden"), 3000).catch(() => false)));

  // ---- the settings page itself
  await b.cmd('tab.2');
  await st.eval("(()=>{const e=document.querySelector('input[type=search]');e.value='zoom';e.dispatchEvent(new Event('input'))})()");
  const hits = await st.eval("[...document.querySelectorAll('section .opt')].filter(e=>e.getClientRects().length).map(e=>(e.firstElementChild.firstElementChild||e.firstElementChild).textContent)");
  check('settings can be searched', hits.join() === 'Zoom for all pages,Zoom in,Zoom out,Reset zoom', hits);
  await st.eval("(()=>{const e=document.querySelector('input[type=search]');e.value='';e.dispatchEvent(new Event('input'))})()");
  await set({ ui_css: '#menu { outline: 3px solid red } main { display: none }' });
  await until('css', () => b.ui.eval("getComputedStyle(document.querySelector('#menu')).outlineWidth === '3px'"));
  check('your own CSS applies, but never locks you out of Settings', await st.eval("getComputedStyle(document.querySelector('main')).display !== 'none'"));
  const r = await ask(st, 'settings.import', { settings: { ui_css: 'x', shield_custom: '||y^', density: 'roomy', download_dir: 'C:\\', tab_width: [], nonsense: 1 }, code: false });
  const got = await saved();
  check('an imported file changes only what it should', r.applied === 1 && got.density === 'roomy' && got.ui_css.startsWith('#menu') && !got.shield_custom && got.download_dir !== 'C:\\' && got.tab_width === 220, [r, got.density, got.ui_css, got.tab_width]);
  await set({ density: 'normal', ui_css: '' });

  // ---- the new tab page
  await b.cmd('tab.1');
  await until('page', async () => (await active()).url === 'oxide://newtab/');
  await nt.eval("document.querySelector('.site.add').click()");
  await nt.eval("(()=>{const [n,a]=document.querySelectorAll('dialog input');n.value='Example';a.value='example.com/start';document.querySelector('dialog form').requestSubmit()})()");
  const tiles = () => nt.eval("[...document.querySelectorAll('.sites > .site:not(.gone) a')].map(e=>e.textContent+' '+e.href)");
  check('a shortcut can be added', !!(await until('tile', async () => (await tiles()).join() === 'Example https://example.com/start', 3000).catch(() => false)), await tiles());
  await nt.eval("document.querySelector('.site-tools [title=Remove]').click()");
  await until('gone', async () => !(await tiles()).length);
  await nt.eval("[...document.querySelectorAll('#toast button')][0].click()");
  check('and removed, and brought back', !!(await until('back', async () => (await tiles()).length === 1, 3000).catch(() => false)), await tiles());
  const made = await st.eval(`(async()=>{const c=new OffscreenCanvas(64,40);const x=c.getContext('2d');x.fillStyle='#ffffff';x.fillRect(0,0,64,40);const f=new File([await c.convertToBlob()],'p.png',{type:'image/png'});
    const i=document.querySelector('#newtab input[type=file]');const d=new DataTransfer;d.items.add(f);i.files=d.files;i.dispatchEvent(new Event('change'));return true})()`);
  const bg = await until('picture', () => nt.eval("(()=>{const b=getComputedStyle(document.querySelector('.new')).backgroundImage;return b.includes('/background')&&b})()"), 5000).catch(() => nt.eval("getComputedStyle(document.querySelector('.new')).background"));
  const dim = await until('dim', async () => { const d = (await saved()).ntp_dim; return d > 30 && d; }, 3000).catch(async () => (await saved()).ntp_dim);
  check('your own picture becomes the background, dark enough to read on', made && bg.includes('/background') && dim >= 40, [bg, dim]);
  await ask(st, 'ntp.picture', { data: '' });
  check('and can be removed', !!(await until('plain', async () => !(await nt.eval("getComputedStyle(document.querySelector('.new')).backgroundImage")).includes('/background'), 3000).catch(() => false)));
  check('only real pictures are accepted', (await ask(st, 'ntp.picture', { data: 'PHNjcmlwdD4=' })) === false);
  await set({ ntp_head: 'both', ntp_name: '<b>Sam</b>' });
  const head = await until('greeting', async () => { const t = await nt.eval("document.querySelector('.head').innerText"); return t.includes('Sam') && t; }, 3000).catch(() => nt.eval("document.querySelector('.head').innerText"));
  check('it greets by name', /\d:\d\d/.test(head) && head.includes('<b>Sam</b>'), head);

  // ---- a private window looks private from its first frame
  await b.cmd('win.private');
  const priv = await until('private page', async () => { for (const t of (await b.targets()).filter((t) => t.url === 'oxide://newtab/')) { const p = await b.pageOf(t); if (p !== nt && (await p.eval("document.readyState==='complete'"))) return p; } }, 8000);
  await priv.send('Page.enable');
  const { frameTree } = await priv.send('Page.getResourceTree');
  const { content } = await priv.send('Page.getResourceContent', { frameId: frameTree.frame.id, url: frameTree.frame.url });
  const first = /<html[^>]*class="private"/.test(content);
  check('private windows start in their own colors', first && (await color(priv, '--strip')) !== (await color(b.ui, '--strip')) && /does not save history/.test(await priv.eval('document.body.innerText')), first);
  check('and show no shortcuts', (await priv.eval("document.querySelector('.sites').hidden")) === true);
  const bars = (await b.targets()).filter((t) => t.url === 'oxide://chrome/' && t.id !== b.ui.target.id);
  await (await b.pageOf(bars[0])).eval("chrome.webview.postMessage({cmd:'cmd',args:{name:'win.close'}})");
  await until('private window closed', async () => (await b.targets()).filter((t) => t.url === 'oxide://chrome/').length === 1);
  const all = [...b.pages.values()].flatMap((p) => p.errors());
  check('no script errors in pages', !all.length, all);
});

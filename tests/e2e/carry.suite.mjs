// Carrying a tab out of its strip: into a window of its own, on another screen too, or into the strip of another window.
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { deck } from './deck.mjs';
import { sleep, until } from './browser.mjs';
import { suite } from './kit.mjs';

suite('carry', 9486, async (b, s, check) => {
  const side = !!process.env.OXIDE_TEST_SIDE; // tabs below each other
  const { look, is, tab, id, root, center } = await deck(b, s, check, { tabs_place: side ? 'side' : 'top' });
  const bars = async () => (await b.targets()).filter((t) => t.url.startsWith('oxide://chrome/'));
  const first = (await bars())[0].id;
  const count = async () => (await bars()).length;
  const other = async (known = [first]) => {
    const t = await until('another window', async () => (await bars()).find((x) => !known.includes(x.id)));
    const ui = await b.pageOf(t);
    await until('its tab', () => ui.eval("document.querySelectorAll('.tab').length > 0"));
    return Object.assign(ui, { bar: t.id });
  };
  const row = (ui) => ui.eval("[...document.querySelectorAll('.tab')].filter(t=>!t.inert).map(t=>(t.data.pinned?'.':'')+t.data.title[0]+(t.classList.contains('on')?'!':'')+(t.data.group?'*':'')).join(' ')");
  const say = (ui, cmd, args = {}) => ui.eval(`chrome.webview.postMessage(${JSON.stringify({ cmd, args })})`);
  /** The windows of this Oxide in screen pixels: left, top, width, height. */
  const windows = () => execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(import.meta.dirname, 'windows.ps1'), String(b.proc.pid)]).toString().split(/\r?\n/).filter(Boolean).map((l) => { const [x, y, w, h, screens, hwnd, front] = l.split(' ').map(Number); return { x, y, w, h, screens, hwnd, front }; });
  const press = (vk, window) => execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(import.meta.dirname, 'press.ps1'), String(b.proc.pid), String(vk), String(window)]);
  /** Where a place on the screen is for this toolbar, in its own pixels. */
  const seen = (ui, x, y) => ui.eval(`[(${x}-screenX*devicePixelRatio)/devicePixelRatio,(${y}-screenY*devicePixelRatio)/devicePixelRatio]`);
  const mouse = (ui, type, [x, y]) => ui.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
  const pull = async (ui, letter, to, end = 'drop') => {
    const c = await ui.eval(`(()=>{const r=(${tab(letter)}).getBoundingClientRect();return[r.x+r.width/2,r.y+r.height/2]})()`);
    await mouse(ui, 'mousePressed', c);
    for (let i = 1; i <= 10; i++) { await mouse(ui, 'mouseMoved', [c[0] + ((to[0] - c[0]) * i) / 10, c[1] + ((to[1] - c[1]) * i) / 10]); await sleep(25); }
    if (end === 'look') return;
    if (end === 'cancel') await ui.eval("dispatchEvent(new PointerEvent('pointercancel'))");
    await mouse(ui, 'mouseReleased', to);
  };
  const page = (l) => b.page(`${root}/deck?${l}`);

  // ---- to a place outside, on the other screen if there is one
  const pageB = await page('B');
  const wasB = pageB.target.id;
  await pageB.eval("window.stays=Math.random();document.body.innerHTML='<input id=i>';document.querySelector('#i').value='half a sen'");
  const mark = await pageB.eval('window.stays');
  const home = windows()[0];
  const away = home.screens > 1 ? [1920 + 700, 200] : [home.x + 300, home.y + 400];
  const to = await seen(b.ui, ...away);
  await pull(b.ui, 'B', to, 'look');
  await look('carried');
  check('the tab looks taken out', await b.ui.eval(`(${tab('B')}).classList.contains('out')`));
  check('and does not lie on another one', await b.ui.eval("(()=>{const l=[...document.querySelectorAll('.tab')].map(t=>t.getBoundingClientRect());return l.every((a,i)=>l.every((b,j)=>i===j||a.right<=b.left+2||b.right<=a.left+2||a.bottom<=b.top+2||b.bottom<=a.top+2))})()"));
  await b.ui.eval("chrome.webview.dispatchEvent(Object.assign(new Event('message'),{data:{type:'calloff'}}))"); // what Esc does
  check('Esc puts it back', !(await b.ui.eval(`(${tab('B')}).className`)).match(/out|drag/));
  await mouse(b.ui, 'mouseReleased', to);
  await sleep(300);
  check('a drag that is called off changes nothing', (await count()) === 1 && (await row(b.ui)).replace('!', '').split(' ').sort().join('') === 'ABCDE', [await count(), await row(b.ui)]);
  // The release of the button can get lost, for example to a dialog of Windows. Then the pointer comes back without it.
  await pull(b.ui, 'B', to, 'look');
  await b.ui.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 400, y: 100, button: 'none', buttons: 0 });
  check('a pointer that comes back without its button carries nothing', !(await b.ui.eval(`(${tab('B')}).className`)).match(/out|drag/));
  await mouse(b.ui, 'mouseReleased', [400, 100]);
  await sleep(300);
  check('and opens nothing', (await count()) === 1, await count());
  check('a tab can be taken by its icon', await b.ui.eval("import('/common.js').then((m)=>m.favicon('x','http://x.test/').querySelector('img').draggable===false)"));
  const c = await center(tab('B'));
  await pull(b.ui, 'B', side ? [c[0] + 500, c[1]] : [c[0], c[1] + 150], 'look');
  check('pulling it straight out of the strip works as well', await b.ui.eval(`(${tab('B')}).classList.contains('out')`));
  await pull(b.ui, 'B', c, 'cancel');
  await pull(b.ui, 'B', to);
  const w2 = await other();
  check('letting a tab go outside opens a window with it', (await row(w2)) === 'B!', await row(w2));
  await is('and the others stay', () => row(b.ui).then((r) => r.replace('!', '')), 'A C D E');
  check('the page goes on as it was, with what was typed', (await pageB.eval("window.stays+document.querySelector('#i').value")) === `${mark}half a sen` && (await b.targets()).some((t) => t.id === wasB), await pageB.eval('window.stays'));
  await is('and is on screen', () => pageB.eval("document.visibilityState+(innerWidth>300)"), 'visibletrue');
  const at = windows().find((w) => w.hwnd !== home.hwnd);
  check(`the window is where the tab was let go${home.screens > 1 ? ', on the other screen' : ''}`, !!at && at.x <= away[0] && at.x + at.w > away[0] && at.y <= away[1] && at.y + 80 > away[1] && (home.screens < 2 || at.x >= 1920), [at, away]);
  check('and as large as the first', at?.w === home.w && at?.h === home.h, [at, home]);
  await look('two');
  press(0x7a, at.hwnd); // F11
  await is('keys pressed in the page reach its new window', () => w2.eval('document.visibilityState'), 'hidden');
  check('and not the old one', (await b.ui.eval('document.visibilityState')) === 'visible');
  press(0x7a, at.hwnd);
  await is('F11 again brings the toolbar back', () => w2.eval('document.visibilityState'), 'visible');
  await say(w2, 'go', { text: `${root}/deck?F`, newTab: true });
  await is('it opens tabs of its own', () => row(w2), 'B F!');

  // ---- into the strip of another window
  const spot = async (ui, letter, part) => {
    return ui.eval(`(()=>{const r=(${tab(letter)}).getBoundingClientRect(),d=devicePixelRatio;return[(r.x+r.width*${side ? 0.5 : part}+screenX)*d,(r.y+r.height*${side ? part : 0.5}+screenY)*d]})()`);
  };
  await say(b.ui, 'tab.activate', { id: await id('E') });
  await say(b.ui, 'split.join', { id: await id('D') });
  await b.ui.eval('window.focus()');
  await pull(b.ui, 'D', await seen(b.ui, ...(await spot(w2, 'F', 0.2))));
  await is('a tab dropped on the strip of another window goes there, to that place', () => row(w2), 'B D! F');
  await is('half of a split view leaves the other half', () => row(b.ui), 'A C E!');
  await until('E alone', async () => (await (await page('E')).eval('innerWidth')) > (home.w / (await b.ui.eval('devicePixelRatio'))) * 0.8).then(() => check('which gets the whole window', true), () => check('which gets the whole window', false));

  // ---- groups, pins and the menu
  await say(b.ui, 'tab.group', { id: await id('A'), to: 0 });
  await is('a group of one', () => row(b.ui), 'A* C E!');
  await say(b.ui, 'tab.pin', { id: await id('C'), on: true });
  await is('a pinned tab', () => row(b.ui), '.C A* E!');
  await pull(b.ui, 'A', await seen(b.ui, ...(await spot(w2, 'F', 0.9))));
  await is('a tab leaves its group behind', () => row(w2), 'B D F A!');
  await pull(b.ui, 'C', await seen(b.ui, ...(await spot(w2, 'F', 0.9))));
  await is('a pinned one stays pinned', () => row(w2), '.C! B D F A');
  await say(b.ui, 'tab.window', { id: await id('E') });
  await sleep(300);
  check('the only tab of a window has nowhere else to go from the menu', (await count()) === 2, await count());

  // ---- the only tab takes its window along
  const lone = windows().find((w) => w.hwnd === home.hwnd);
  const [cx, cy] = await center("document.querySelector('.tab')");
  const by = side ? 250 : 140;
  await pull(b.ui, 'E', [cx + by, cy + 150]);
  await sleep(400);
  const moved = windows().find((w) => w.hwnd === home.hwnd);
  check('the only tab takes its window along', (await count()) === 2 && moved.w === lone.w && Math.abs(moved.x - lone.x - by * (await b.ui.eval('devicePixelRatio'))) < 40 && moved.y > lone.y + 100, [lone, moved]);

  // ---- private tabs stay among themselves
  await b.cmd('win.private');
  const priv = await other([first, w2.bar]);
  await say(priv, 'go', { text: `${root}/deck?P` });
  await is('a private window', () => row(priv), 'P!');
  await say(priv, 'go', { text: `${root}/deck?Q`, newTab: true });
  await is('with two tabs', () => row(priv), 'P Q!');
  await pull(priv, 'Q', await seen(priv, ...(await spot(w2, 'F', 0.5))));
  const priv2 = await other([first, w2.bar, priv.bar]);
  check('a private tab never joins a normal window, only a private one of its own', (await row(priv2)) === 'Q!' && (await priv2.eval("document.documentElement.classList.contains('private')")) && (await row(w2)) === '.C! B D F A', [await row(priv2), await row(w2)]);
  await pull(priv2, 'Q', await seen(priv2, ...(await spot(priv, 'P', 0.9))));
  await is('it joins another private window', () => row(priv), 'P Q!');
  await is('and a window without tabs goes', count, 3);
  await say(priv, 'cmd', { name: 'win.close' });
  await is('the private window closes', count, 2);

  // ---- back home, and what the session keeps
  await pull(b.ui, 'E', await seen(b.ui, ...(await spot(w2, 'F', 0.9)))).catch(() => {}); // its window goes with the last tab
  await is('dragging the last tab over closes the window it came from', count, 1);
  await is('all tabs are together', () => row(w2), '.C B D F E! A');
  check('the page that moved twice still has what was typed', (await pageB.eval("document.querySelector('#i').value")) === 'half a sen');

  // ---- spaces
  await say(w2, 'space.new');
  const space = () => w2.eval("document.querySelector('#space span')?.textContent");
  await until('a second space', async () => (await row(w2)).length < 3);
  await say(w2, 'overlay.hide');
  const second = await space();
  await say(w2, 'go', { text: `${root}/deck?S` });
  await is('a page in another space', () => row(w2), 'S!');
  await pull(w2, 'S', await seen(w2, away[0] - 1500, 500));
  const w4 = await other([w2.bar]);
  await is('its only tab goes to a window in the same space', async () => `${await row(w4)} ${await w4.eval("document.querySelector('#space span')?.textContent")}`, `S! ${second}`);
  await is('and the old window shows the space it has tabs in', () => row(w2), '.C B D F E! A');
  await pull(w4, 'S', await seen(w4, ...(await spot(w2, 'F', 0.5))));
  await is('dropped on a window that shows another space, it brings its own along', async () => `${await row(w2)} ${await space()}`, `S! ${second}`);
  await is('and its window goes', count, 1);

  // ---- the next tab of the old window has yet to load its page
  await say(w2, 'space.go', { id: 0 });
  await is('the first space', () => row(w2), '.C B D F E! A');
  const ids = await w2.eval("Object.fromEntries([...document.querySelectorAll('.tab')].filter(t=>!t.inert).map(t=>[t.data.title[0],t.data.id]))");
  for (const l of 'ABCDF') await say(w2, 'tab.sleep', { id: ids[l] });
  await until('four asleep', () => w2.eval("document.querySelectorAll('.tab.asleep').length>=5"));
  const old = windows().find((w) => w.h)?.hwnd;
  await say(w2, 'tab.window', { id: ids.E });
  const w5 = await other([w2.bar]);
  await sleep(1500);
  const both = windows();
  check('the window it left does not come back to the front', !both.find((w) => w.hwnd === old).front, both);
  await is('the tab is in its window', () => row(w5), 'E!');
  await say(w5, 'cmd', { name: 'win.close' });
  await is('and that one closes', count, 1);
  b.ui = w2;
  b.pages.delete(first);
});

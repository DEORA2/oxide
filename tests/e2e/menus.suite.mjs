// The menu window: its size, the keyboard, and what it shows after a change.
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';

suite('menus', 9468, async (b, s, check) => {
  await b.start({ settings: { motion: 'full' } });
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");
  for (const [path, title] of [['/two', 'Second page'], ['/', 'Home'], ['/links', 'Links'], ['/ads', 'Ads'], ['/', 'Home']]) { await b.go(s.root + path, true); await until(title, async () => (await active()).title === title); }
  const menu = (id) => b.ui.eval(`document.querySelector('#${id}').click()`);
  const m = (js) => b.menu.eval(js);
  // The card, the window around it, and whether an animation still holds the card's size.
  const fit = () => m("(() => { const c = document.querySelector('#card') || document.querySelector('.card') || document.body.firstElementChild, r = c.getBoundingClientRect(), i = c.firstElementChild?.getBoundingClientRect(); return { win: innerHeight, card: Math.round(r.height), inside: Math.round(i?.height ?? 0), sizing: c.classList.contains('sizing') }; })()");
  const fits = (f) => !f.sizing && f.inside > 20 && f.win >= f.card && f.card >= Math.min(f.inside, 40);
  const close = async () => { await b.tell('overlay.hide').catch(() => {}); await b.menu.eval("dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))"); await sleep(250); };

  await menu('alltabs');
  await until('tabs', () => m("document.querySelectorAll('.tabrow').length > 4"));
  await sleep(300);
  const type = (t) => m(`(() => { const q = document.querySelector('.input'); q.value = ${JSON.stringify(t)}; q.dispatchEvent(new Event('input')); })()`);
  const full = await fit();
  await type('links');
  await sleep(60);
  await type('');
  await sleep(600);
  const after = await fit();
  check('a menu that shrinks and grows at once ends at its full size', Math.abs(after.win - full.win) <= 2 && fits(after), [full, after]);
  await type('links');
  await sleep(50);
  await close();
  await menu('alltabs');
  await until('tabs', () => m("document.querySelectorAll('.tabrow').length > 4"));
  await sleep(500);
  const again = await fit();
  check('one closed while it changes size opens whole the next time', Math.abs(again.win - full.win) <= 2 && fits(again), [full, again]);
  await close();

  await menu('site');
  await until('site', () => m("document.querySelectorAll('select').length > 0"));
  const was = await m("document.querySelector('select').value");
  await m("(() => { const e = document.querySelector('select'); e.value = 'deny'; e.dispatchEvent(new Event('change')); })()");
  await sleep(300);
  check('a permission keeps the choice just made', was === 'ask' && (await m("document.querySelector('select').value")) === 'deny', [was, await m("document.querySelector('select').value")]);
  await close();

  // Suggestions leave the keyboard to the address bar; the menu that follows them needs it.
  await b.ui.eval("(() => { const u = document.querySelector('#url'); u.focus(); u.value = 'sec'; u.dispatchEvent(new InputEvent('input', { bubbles: true })); })()");
  await until('suggestions', () => m("document.querySelectorAll('.row').length > 0"));
  await sleep(200);
  await menu('menu');
  await until('the menu', () => m("/Settings/.test(document.body.innerText)"));
  await sleep(300);
  check('a menu opened over suggestions gets the keyboard', await m('document.hasFocus()'));
  await close();
});

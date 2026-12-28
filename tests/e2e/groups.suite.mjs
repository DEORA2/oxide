// Tab groups.
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
import { deck } from './deck.mjs';

suite('groups', 9512, async (b, s, check) => {
  const { look, state, active, groups, shown, is, center, drag, tab, id, root } = await deck(b, s, check);
  await b.tell('tab.group', { id: await id('B'), to: 0 });
  await is('a tab gets a group of its own', state, 'A B* C D E');
  await until('the group menu', () => b.menu.eval("!!document.querySelector('.dots')"));
  await b.menu.eval("(()=>{const i=document.querySelector('.find input');i.value='Work';i.dispatchEvent(new Event('input'));document.querySelector('.dot[data-color=green]').click()})()");
  await until('name and color', async () => { const [g] = await groups(); return g.name === 'Work' && g.color === 'green'; });
  check('a new group asks for its name and color', true);
  await b.tell('overlay.hide');
  const g = (await groups())[0].id;
  await b.tell('tab.group', { id: await id('D'), to: g });
  await is('a tab added to a group moves next to it', state, 'A B* D* C E');
  await b.tell('tab.activate', { id: await id('B') });
  const page = await b.page(`${root}/deck?B`);
  await page.eval("void window.open('/deck?F')");
  await is('a tab opened from a group belongs to it', state, 'A B* F* D* C E');
  await b.tell('tab.activate', { id: await id('F') });
  await look('groups');
  await b.cmd('tab.close');
  await is('closing it stays in the group', async () => `${await state()} ${(await active()).group === g}`, 'A B* D* C E true');

  const beyond = async (l, by) => { const [x, y] = await center(tab(l)); return [x + by, y]; };
  await drag(await center(tab('E')), await beyond('D', -30));
  await is('dragging a tab between two of a group puts it in', state, 'A B* E* D* C');
  const chip = await center("document.querySelector('.group')");
  await drag(await center(tab('B')), [chip[0] - 20, chip[1]]);
  await is('dragging one over the label takes it out', state, 'A B E* D* C');
  await drag(await center("document.querySelector('.group')"), [(await center(tab('A')))[0] - 60, chip[1]]);
  await is('a group is dragged as a whole', state, 'E* D* A B C');

  await b.tell('tab.activate', { id: await id('A') });
  await b.ui.click('.group');
  await is('a click on the label folds the group', shown, 'ABC');
  await b.tell('tab.activate', { id: await id('D') });
  await is('the tab in use shows even then', shown, 'DABC');
  await look('folded');
  await sleep(1600); // the session is saved after a short pause
  await b.stop();
  await b.start({ fresh: false });
  await is('groups come back after a restart', async () => `${await state()} ${(await groups()).map((x) => x.name + x.color + x.shut)} ${await shown()}`, 'E* D* A B C Workgreentrue DABC');
  await b.ui.click('.group');
  await is('and unfold again', shown, 'EDABC');
});

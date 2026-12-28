// Spaces: what happens to tabs, transfers and Settings pages of a space that is not on screen.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { suite } from './kit.mjs';
import { scratch, sleep, until } from './browser.mjs';
import { accounts, spaces } from './spaces.mjs';

suite('spacesmore', 9692, async (b, s, check) => {
  const site = await accounts();
  const { now, row, rowIs, rename, make, list, go, kv } = spaces(b);
  // Another browser to take sign-ins from.
  const others = scratch('spacesmore-browsers');
  mkdirSync(join(others, 'Google', 'Chrome', 'User Data'), { recursive: true });
  writeFileSync(join(others, 'Google', 'Chrome', 'User Data', 'Local State'), '{}');
  await b.start({ env: { OXIDE_TEST_BROWSERS: others } });
  const front = () => b.ui.eval("document.querySelector('.tab.on').data");
  const open = async (path, title) => { await b.go(`${site.root}${path}`, true); await until(title, async () => (await front()).title === title); };
  const settings = async () => { await b.cmd('open.settings'); await sleep(300); const st = await b.page('oxide://settings'); await until('settings', () => st.eval("!!document.querySelector('#blocking')")); return st; };

  // ---- Settings before there is a second space
  const st = await settings();
  const says = (id) => st.eval(`document.querySelector('#${id}').innerText`);
  check('with one space Settings does not speak of spaces', !/space/i.test(`${await says('clear')}${await says('import')}`), [await says('clear'), await says('import')]);
  await make('School');
  await go('Main');
  check('an open Settings page learns of a new space', !!(await until('the words', async () => /all your spaces/.test(await says('clear')) && /go to the space Main,/.test(await says('import')), 3000).catch(() => false)), [await says('clear'), await says('import')]);
  check('and says whose permissions it shows', /in the space Main/.test(await says('privacy')) && /None in this space/.test(await says('privacy')), await says('privacy'));
  await b.tell('space.edit', { id: 0, name: 'Home' });
  check('and of a new name', !!(await until('the name', async () => /go to the space Home,/.test(await says('import')), 3000).catch(() => false)), await says('import'));

  await b.cmd('win.private');
  const secret = await b.pageOf(await until('a private window', async () => (await b.targets()).find((t) => t.url.startsWith('oxide://chrome') && t.id !== b.ui.target.id)));
  await until('its tab', () => secret.eval("document.querySelectorAll('.tab').length===1"));
  await secret.eval("chrome.webview.postMessage({cmd:'cmd',args:{name:'open.settings'}})");
  const pst = await b.pageOf(await until('its settings', async () => (await b.targets()).find((t) => t.url.startsWith('oxide://settings') && t.id !== st.target.id)));
  await until('settings', () => pst.eval("!!document.querySelector('#blocking')"));
  await sleep(300);
  const [ppriv, pin] = [await pst.eval("document.querySelector('#privacy').innerText"), await pst.eval("document.querySelector('#import').innerText")];
  check('in a private window it does not pass off the permissions there as those of a space', !/in the space|None in this space/.test(ppriv) && /go to the space Home\./.test(pin), [ppriv, pin]);
  await secret.eval("chrome.webview.postMessage({cmd:'cmd',args:{name:'win.close'}})").catch(() => {});

  // ---- the field for the name
  await go('School');
  const school = JSON.parse(kv('spaces')).find((x) => x.name === 'School').id;
  await b.menu.eval("document.querySelector('#root').replaceChildren()");
  await b.tell('menu', { kind: 'space', id: school, rect: { left: 10, right: 60, top: 10, bottom: 34, again: true } });
  await rename('S');
  await b.menu.eval("(()=>{const i=document.querySelector('.find input');i.value='';i.dispatchEvent(new Event('input'))})()");
  check('an emptied field leaves the name as it was', !!(await until('the name', async () => (await now()) === 'School', 3000).catch(() => false)), await now());
  await b.tell('overlay.hide');

  // ---- a tab that closes itself behind the scenes
  await open('/in?bert', 'in bert');
  await open('/me?1', 'me bert');
  await open('/me?2', 'me bert');
  const first = (await row()).find((t) => t.url.endsWith('/me?1'));
  await b.tell('tab.pick', { id: first.id });
  await until('the first', async () => (await front()).id === first.id);
  const opener = await b.page(`${site.root}/me?1`);
  await opener.click('#pop');
  await until('the child', async () => (await front()).url.endsWith('/child'));
  await go('Home');
  await opener.eval('made.close()');
  await until('it to close', async () => (await list()).some((x) => x === 'School 4 tabs')).catch(() => {});
  await go('School');
  check('the tab it was opened from is in front again', (await front()).id === first.id, [await front(), await row()]);

  // ---- a transfer into a space that is not on screen, and one that is deleted
  const sst = await settings();
  await sst.eval("chrome.webview.postMessage({cmd:'signins.start',args:{index:0}})");
  await sleep(500);
  await go('Home');
  await st.eval('location.reload()');
  await until('the transfer', async () => /Waiting for/.test(await says('import')), 5000).catch(() => {});
  check('another space says where the sign-ins of a waiting transfer go', /They go to the space School\./.test(await says('import')), await says('import'));
  await b.tell('space.delete', { id: school });
  check('deleting the space ends the transfer', !!(await until('its end', async () => !/Waiting for/.test(await says('import')), 6000).catch(() => false)), await says('import'));
  await until('it to be gone', () => JSON.parse(kv('spaces')).length === 1, 8000).catch(() => {});

  // ---- closed tabs from before there were spaces
  await b.go(`${site.root}/in?anna`, true);
  await until('Anna', async () => (await front()).title === 'in anna');
  await make('Games');
  await b.go(`${site.root}/in?carl`);
  await until('Carl', async () => (await front()).title === 'in carl');
  await open('/me?3', 'me carl');
  await b.stop();
  kv('closed', JSON.stringify([{ url: `${site.root}/me?4`, title: 'old', index: 1 }, { url: `${site.root}/me?5`, title: 'gone', index: 1, space: school }]));
  await b.start({ fresh: false });
  await until('Games', async () => (await now()) === 'Games');
  for (const path of ['/me?5', '/me?4']) {
    await b.cmd('tab.reopen');
    await until('its page', () => site.at(path), 5000).catch(() => {});
    check(`${path === '/me?5' ? 'a closed tab of a deleted space' : 'one from before there were spaces'} opens in the first space`, site.at(path)?.who === 'anna' && (await now()) === 'Home', [site.at(path), await now()]);
    await go('Games');
  }

  // ---- after several crashes
  await go('Home');
  await b.stop();
  kv('careful_start', '1');
  site.hits.length = 0;
  await b.start({ fresh: false });
  await until('Home', async () => (await now()) === 'Home');
  await sleep(500);
  const views = (await b.targets()).filter((t) => t.type === 'page' && t.url === 'oxide://newtab/').length;
  check('after several crashes a space that is not on screen does not even open', views === 1, views);
  await go('Games');
  await sleep(1200);
  check('after several crashes no space loads a page by itself', !site.hits.length && (await front()).url === 'oxide://newtab/' && (await row()).length === 3, [site.hits, await row()]);
  const asleep = (await row()).find((t) => t.url.endsWith('/me?3'));
  await b.tell('tab.pick', { id: asleep.id });
  check('until it is chosen', !!(await until('its page', () => site.at('/me?3')?.who === 'carl', 5000).catch(() => false)), site.hits);
});

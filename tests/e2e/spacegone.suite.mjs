// Spaces: deleting one, and sessions that name a space that is gone.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
import { accounts, spaces } from './spaces.mjs';

suite('spacegone', 9632, async (b, s, check) => {
  const site = await accounts();
  await b.start();
  const { now, row, rowIs, text, make, list, go, kv, folders } = spaces(b);
  const open = async (path, title, newTab = true) => { await b.go(`${site.root}${path}`, newTab); await until(title, async () => (await row()).some((t) => t.title === title)); };
  const kv2 = () => { const db = new DatabaseSync(join(b.dir, 'browser.db'), { readOnly: true }); try { return db.prepare('SELECT * FROM downloads').all(); } finally { db.close(); } };
  await open('/in?anna', 'in anna', false);
  await make('Games');
  await open('/in?carl', 'in carl', false);
  await make('School');
  await open('/in?bert', 'in bert', false);
  await open('/me?4', 'me bert');

  // ---- the question
  await b.go(`${site.root}/slow.bin`);
  await until('the download', () => b.ui.eval("!document.querySelector('#downloads i').hidden"));
  await b.tell('menu', { kind: 'space', id: 0, rect: { left: 10, right: 60, top: 10, bottom: 34 } });
  await until('the first space', async () => (await text()).includes('always there'));
  check('the first space cannot be deleted', !(await text()).includes('Delete this space'), await text());
  const id = JSON.parse(kv('spaces')).find((x) => x.name === 'School').id;
  await b.tell('menu', { kind: 'space', id, rect: { left: 10, right: 60, top: 10, bottom: 34 } });
  await until('its editor', async () => (await text()).includes('Delete this space'));
  await b.menu.eval("[...document.querySelectorAll('.row')].find(r=>r.innerText.includes('Delete this space')).click()");
  const ask = await until('the question', async () => { const t = await text(); return t.includes('cannot be undone') && t; });
  check('the question says what goes with it', ask.includes('Delete School?') && ask.includes('Its 2 tabs are closed') && ask.includes('1 unfinished download') && ask.includes('saved passwords'), ask);
  await b.confirm('.btn.danger');
  check('it leaves, and the first space comes up', !!(await until('it to go', async () => (await now()) === 'Main' && (await list()).join().match(/^Main 1 tab,Games 1 tab$/)).catch(() => false)), [await now(), await list()]);
  const loads = () => b.ui.eval("({busy:!document.querySelector('#downloads i').hidden})");
  check('its download stops', !!(await until('no download', async () => !(await loads()).busy, 4000).catch(() => false)), kv2());
  check('its pages are gone', !(await b.targets()).some((t) => /\/me\?4/.test(t.url)));
  await go('Games');
  check('the others go on', (await rowIs('in carl')) === true && (await open('/me?5', 'me carl'), site.at('/me?5').who) === 'carl', await row());
  await sleep(1600);
  check('it is off the list', JSON.parse(kv('spaces')).map((x) => x.name).join() === 'Main,Games' && !kv('session').includes(String(id)), kv('spaces'));

  // ---- what the engine leaves of a space
  await b.stop();
  check('its folder is gone', folders().length === 2 && !folders().some((f) => f.includes(String(id))), folders());
  const games = JSON.parse(kv('spaces'))[1].id;
  const left = join(b.dir, 'engine', 'EBWebView', `WV2Profile_space${id}`);
  mkdirSync(join(left, 'Network'), { recursive: true });
  writeFileSync(join(left, 'Network', 'Cookies'), 'x');
  kv('erase', JSON.stringify([id, games])); // the second is a mistake, and must do no harm
  await b.start({ fresh: false });
  check('a folder that stayed goes at the next start, and never that of a space on the list', !existsSync(left) && folders().some((f) => f.includes(String(games))), folders());
  await go('Games');
  check('whose sign-in is still there', !!(await until('carl', () => rowIs('me carl')).catch(() => false)), await row());
  await b.stop();
  await b.start({ fresh: false });
  await b.stop();
  check('then it is forgotten', !kv('erase') && !existsSync(left), [kv('erase'), folders()]);

  // ---- a damaged session
  const tabOf = (p) => ({ url: `${site.root}${p}`, title: p, pinned: false });
  kv('session', JSON.stringify([{ space: 12345, tabs: [tabOf('/me?lost')], groups: [], pairs: [], active: 0, others: [{ tabs: [tabOf('/me?old')], active: 0 }, { space: 0, tabs: [tabOf('/me?own')], active: 0 }] }]));
  await b.start({ fresh: false });
  await until('the tabs', async () => (await row()).length === 3).catch(() => {});
  check('tabs whose space is unknown come to the first one', (await now()) === 'Main' && (await row()).map((t) => new URL(t.url).search).sort().join() === '?lost,?old,?own', [await now(), await row()]);
  const saved = { tabs: [tabOf('/me?before')], active: 0 };
  await b.stop();
  kv('session', JSON.stringify([saved]));
  await b.start({ fresh: false });
  check('a session of an older version loads', (await until('its tab', async () => (await row()).map((t) => new URL(t.url).search).join() === '?before').catch(() => false)) === true, await row());

  // ---- a window whose pages are all in a space behind
  await b.cmd('win.new');
  const other = await until('a second window', async () => (await b.targets()).find((t) => t.url.startsWith('oxide://chrome/') && t.id !== b.ui.target.id));
  const w = await b.pageOf(other);
  await until('its tab', () => w.eval("document.querySelectorAll('.tab').length===1"));
  const tellW = (cmd, args = {}) => w.eval(`chrome.webview.postMessage(${JSON.stringify({ cmd, args })})`);
  const main = JSON.parse(kv('spaces'));
  await tellW('space.go', { id: main[1].id });
  await tellW('go', { text: `${site.root}/me?behind` });
  await until('the page', () => site.at('/me?behind'));
  await sleep(300);
  await tellW('space.go', { id: 0 });
  await sleep(500);
  await tellW('cmd', { name: 'win.close' });
  await until('it to close', async () => (await b.targets()).filter((t) => t.url.startsWith('oxide://chrome/')).length === 1);
  await sleep(300);
  await b.tell('menu', { kind: 'closed', rect: { left: 900, right: 930, top: 40, bottom: 70 } });
  await until('the closed tabs', async () => (await text()).length > 10);
  check('such a window is among the closed ones', /Window with 1 tab|Window with 2 tabs/.test(await text()), await text());
});

// Spaces: what survives a restart, and deleting data in all of them.
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
import { accounts, spaces } from './spaces.mjs';

suite('spacedata', 9612, async (b, s, check) => {
  const site = await accounts();
  await b.start();
  const { now, row, rowIs, make, list, go, kv, folders } = spaces(b);
  const open = async (path, title, newTab = true) => { await b.go(`${site.root}${path}`, newTab); await until(title, async () => (await row()).some((t) => t.title === title)); };
  const pages = async () => (await b.targets()).filter((t) => t.type === 'page' && /^http/.test(t.url)).map((t) => new URL(t.url).pathname + new URL(t.url).search);
  // The new copy after a restart from inside is not our child process, so its pages have to be found again.
  const again = async () => { b.pages.clear(); await until('the new copy', async () => { b.ui = await b.page('oxide://chrome/', 3000); return b.ui.eval("document.querySelectorAll('.tab').length>0"); }, 20000); b.menu = await b.page('oxide://overlay/'); };

  await open('/in?anna', 'in anna', false);
  await make('School');
  await open('/in?bert', 'in bert', false);
  await open('/me?1', 'me bert');
  await make('Games');
  await open('/in?carl', 'in carl', false);
  await go('School');
  await sleep(1600); // the session is saved after a short pause

  // ---- how it is written down
  const saved = JSON.parse(kv('session'));
  check('the space on screen is where an older Oxide looks for tabs', saved.length === 1 && saved[0].tabs.map((t) => t.title).join() === 'in bert,me bert' && saved[0].others.length === 2, saved);
  check('each space has a folder of its own', folders().length === 3 && folders().includes('WV2Profile_default'), folders());

  // ---- a restart
  await b.stop();
  site.hits.length = 0;
  await b.start({ fresh: false });
  check('the same space is on screen after a restart', (await until('it', async () => (await now()) === 'School').catch(() => false)) === true && (await rowIs('in bert,me bert')) === true, [await now(), await row()]);
  check('all spaces are back', (await list()).join() === 'Main 1 tab,School 2 tabs,Games 1 tab', await list());
  await sleep(500);
  check('only the page in front was loaded', (await pages()).join() === '/me?1', await pages());
  check('its sign-in is still there', site.at('/me?1')?.who === 'bert', site.at('/me?1'));
  await go('Main');
  await until('Anna', async () => (await row())[0].title === 'in anna');
  await open('/me?2', 'me anna');
  check('and so is that of the first space', site.at('/me?2')?.who === 'anna');

  // ---- closed tabs
  await go('Games');
  await open('/me?3', 'me carl');
  await b.cmd('tab.close');
  await until('it to close', async () => (await row()).length === 1);
  await go('Main');
  await b.cmd('tab.reopen');
  check('a closed tab comes back in its space', (await until('Games', async () => (await now()) === 'Games').catch(() => false)) === true && (await rowIs('in carl,me carl')) === true, [await now(), await row()]);
  const twice = await until('its page', () => site.hits.filter((h) => h.path === '/me?3').length === 2).catch(() => false);
  check('with its sign-in', twice === true && site.at('/me?3')?.who === 'carl', [twice, site.at('/me?3')]);

  // ---- an engine that breaks down
  await b.killEngine();
  await b.exited;
  await again();
  check('all spaces survive the engine breaking down', (await now()) === 'Games' && (await list()).join() === 'Main 2 tabs,School 2 tabs,Games 2 tabs', [await now(), await list()]);

  // ---- deleting an address and deleting data
  await b.cmd('open.history');
  const hist = await b.page('oxide://history');
  await hist.eval(`chrome.webview.postMessage({cmd:'history.forget',args:{url:${JSON.stringify(`${site.root}/me?3`)}}})`);
  await b.cmd('open.settings');
  const st = await b.page('oxide://settings');
  await until('settings', () => st.eval("!!document.querySelector('#blocking')"));
  await st.eval("chrome.webview.postMessage({cmd:'clear',args:{what:['cookies'],since:0}})");
  const gone = async (name, path) => { await go(name); await b.go(`${site.root}${path}`, true); return (await until(path, () => site.at(path)).catch(() => null))?.who; };
  await sleep(1500);
  const left = [await gone('School', '/me?4'), await gone('Games', '/me?5'), await gone('Main', '/me?6')];
  check('deleting cookies reaches all spaces, open or not', left.join() === 'nobody,nobody,nobody', left);

  // The copy that came after the breakdown has to be closed from here.
  await b.cmd('win.close');
  check('the new copy closes', !!(await until('closed', () => b.targets().then(() => false, () => true), 8000).catch(() => false)));
  b.ui = null;
});

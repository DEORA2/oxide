// Ends the whole engine process and expects Oxide to come back by itself with the same tabs.
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
suite('recovery', 9417, async (b, s, check) => {
  await b.start();
  const pw = await b.page('oxide://newtab');
  await pw.eval("chrome.webview.postMessage({cmd:'settings.set',args:{startup:'newtab'}})"); // tabs must return even so
  await b.go(`${s.root}/two`);
  await b.go(`${s.root}/links`, true);
  const names = () => b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>t.data.title).join()");
  await until('two tabs', async () => (await names()) === 'Second page,Links');
  await b.killEngine();
  check('the old copy ends', (await Promise.race([b.exited, sleep(8000, 'still running')])) !== 'still running');
  b.pages.clear();
  const back = await until('new copy', async () => { b.ui = await b.page('oxide://chrome/', 3000); return (await names()).length > 0; }, 20000).catch((e) => e.message);
  check('Oxide starts again by itself', back === true, back);
  await until('tabs', async () => (await names()) === 'Second page,Links', 5000).catch(() => {});
  check('with the same tabs', (await names()) === 'Second page,Links', await names());
  check('and says what happened', !!(await until('note', () => b.ui.eval("!document.querySelector('#restarted').hidden"), 3000).catch(() => false)));
  // The new copy is not our child process, so close it from here and wait for its debugger to go away.
  await b.cmd('win.close');
  check('the new copy closes', !!(await until('closed', () => b.targets().then(() => false, () => true), 8000).catch(() => false)));
  b.ui = null;
});

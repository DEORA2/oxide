// Spaces: extensions are the same everywhere, but have data of their own in each.
import { spawnSync } from 'node:child_process';
import { appendFileSync, cpSync, rmSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { suite } from './kit.mjs';
import { scratch, sleep, until } from './browser.mjs';
import { spaces } from './spaces.mjs';

suite('spaceexts', 9652, async (b, s, check) => {
  const dir = scratch('space-extension');
  rmSync(dir, { recursive: true, force: true });
  cpSync(fileURLToPath(new URL('extension', import.meta.url)), dir, { recursive: true });
  appendFileSync(`${dir}/background.js`, "\nchrome.runtime.onInstalled.addListener(() => chrome.tabs.create({ url: 'options.html?welcome' }));\n");
  await b.start({ args: [`--load-extension=${dir}`] });
  const { row, now, make, go, kv } = spaces(b);
  const urls = async () => (await row()).map((t) => t.url);
  await until('the question', () => b.menu.eval("document.querySelector('#root').innerText.includes('Oxide test extension')"));
  // One space is there before the extension, and one more comes after it.
  await b.tell('overlay.hide');
  await b.stop();
  await b.start();
  await make('School');
  await go('Main');
  await b.stop();
  await b.start({ fresh: false, args: [`--load-extension=${dir}`] });
  await until('the question', () => b.menu.eval("document.querySelector('#root').innerText.includes('Oxide test extension')"));
  await b.confirm('.btn.main');
  await until('its button', () => b.ui.eval("!!document.querySelector('#exts button')"));
  check('it may greet the user where it was added', !!(await until('its page', async () => (await urls()).some((u) => u.endsWith('?welcome')), 5000).catch(() => false)), await urls());
  await b.tell('overlay.hide');

  let n = 0;
  /** Opens a page in the space on screen. Says how often the extension has been asked there, or null if it does not run. */
  const visit = async (ms = 1500) => {
    const url = `${s.root}/two?${++n}`;
    await b.go(url, true);
    const p = await b.page(url);
    return JSON.parse(await until('the extension', () => p.eval('document.documentElement.dataset.ext'), ms).catch(() => 'null'))?.visits ?? null;
  };
  /** An extension arrives in a space with its first page, so that page may be too early. */
  const comes = () => until('it to follow', async () => { const v = await visit(600); return v !== null && [v]; }, 12000).then((v) => v[0], () => 'never');
  /** One page without an answer says little: the extension may still be waking up. */
  const gone = () => until('it to go', async () => { for (let i = 0; i < 3; i++) if ((await visit()) !== null) return false; return true; }, 20000).then(() => true, () => false);
  /** What Oxide has noted about the extension in the other spaces, as [name, off]. */
  const noted = () => { const at = JSON.parse(kv('spaces')); return at.filter((x) => x.id).flatMap((x) => Object.values(JSON.parse(kv(`exts:${x.id}`) || '{}')).map((c) => `${x.name}${c.off ? ' off' : ''}`)).join(); };

  check('it counts in the first space', (await visit()) === 1);
  check('and goes on counting', (await visit()) === 2);
  await go('School');
  const first = await comes();
  check('it follows to a space that was there before', first !== 'never', first);
  check('and has data of its own there', first === 1, first);
  await sleep(2500);
  const greetings = (await b.targets()).filter((t) => t.url.endsWith('?welcome')).length;
  check('it does not greet again, there or elsewhere', greetings === 1, greetings);
  const p = await b.page(`${s.root}/two?${n}`);
  check('it blocks requests there too', (await p.eval("fetch('/blocked-by-extension.js').then(()=>'loaded',()=>'blocked')")) === 'blocked');
  await b.ui.click('#exts button');
  const pop = await b.page(/^chrome-extension:.*popup\.html/, 6000).catch(() => null);
  const seen = pop && JSON.parse(await until('its menu', async () => { const t = await pop.eval("document.querySelector('#out').textContent"); return t !== '…' && t; }).catch(() => '{}'));
  check('its menu sees the page of this space', seen?.current === `${s.root}/two?${n}`, seen);
  await b.tell('overlay.hide');
  await make('Games');
  check('it is in a new space as well', (await comes()) === 1);

  // ---- off, on, a restart
  const turn = async () => { await b.cmd('open.extensions'); const e = await b.page('oxide://extensions'); await until('the list', () => e.eval("!!document.querySelector('.ext .switch')")); return e; };
  await go('Main');
  let ep = await turn();
  await ep.click('.ext .switch');
  await until('it to be off', () => ep.eval("!!document.querySelector('.ext.off')"));
  await go('School');
  check('turned off, it is off in the others', await gone());
  await make('Later');
  await visit();
  await sleep(1000);
  check('and does not come to a new one', noted() === 'School off,Games off', noted());
  // Several changes at once, with many spaces open. They must not set each other going again and again.
  for (const name of ['Four', 'Five', 'Six']) { await make(name); await visit(300); }
  await go('Main');
  ep = await turn();
  const set = (all) => ep.eval(`(async()=>{const id=(await new Promise((ok)=>{const f=(e)=>{if(e.data.re===5512){chrome.webview.removeEventListener('message',f);ok(e.data.data)}};chrome.webview.addEventListener('message',f);chrome.webview.postMessage({cmd:'ext.list',id:5512,args:{}})}))[0].id;
    for (const on of ${all}) { chrome.webview.postMessage({cmd:'ext.enable',args:{id,on}}); await new Promise((ok)=>setTimeout(ok,5)); }})()`);
  await set('[true,true]');
  await until('it to be on everywhere', () => noted() === 'School,Games,Later,Four,Five,Six', 8000).catch(() => {});
  await set('[true,true]');
  await sleep(2500);
  const spent = () => +spawnSync('powershell', ['-NoProfile', '-Command', `(Get-Process -Id ${b.proc.pid}).TotalProcessorTime.TotalMilliseconds.ToString('0')`], { encoding: 'utf8' }).stdout;
  const [t0, c0] = [Date.now(), spent()];
  await sleep(1500);
  const share = Math.round((spent() - c0) / (Date.now() - t0) * 100);
  check('changes in quick succession come to an end', share < 3 && noted() === 'School,Games,Later,Four,Five,Six', [`${share}% of a processor`, noted()]);
  await set('[false,true,false]');
  const off = 'School off,Games off,Later off,Four off,Five off,Six off';
  await until('it to be off everywhere', () => noted() === off, 8000).catch(() => {});
  check('and the last one counts', noted() === off, noted());
  await go('School');
  await b.stop();
  await b.start({ fresh: false });
  check('also after a restart', (await now()) === 'School' && await gone());
  await go('Main');
  ep = await turn();
  await until('the list', () => ep.eval("!!document.querySelector('.ext.off')"));
  await ep.click('.ext .switch');
  await until('it to be on', () => ep.eval("!!document.querySelector('.ext:not(.off)')"));
  await go('School');
  const back = await comes();
  check('turned on, it goes on there with what it had', back > first, [first, back]);

  // ---- gone, also from a space that is not open at the time
  await go('Main');
  await b.stop();
  await b.start({ fresh: false });
  ep = await turn();
  await until('the list', () => ep.eval("!!document.querySelector('.ext .danger')"));
  await ep.click('.ext .danger'); await sleep(100); await ep.click('.ext .danger');
  await until('it to go', () => ep.eval("!document.querySelector('.ext')"), 5000);
  await until('the others', () => noted() === '', 8000).catch(() => {});
  check('removed, it goes from the others at once, open or not', noted() === '', noted());
  await go('Games');
  check('it does not run there', await gone());
  await b.stop();
  await b.start({ fresh: false });
  await go('School');
  check('and stays away', await gone());
  await sleep(300);
  check('none of its pages are left', !(await b.targets()).some((t) => t.url.startsWith('chrome-extension:')), (await b.targets()).map((t) => t.url));
});

// Several starts at the same moment, and addresses that come while Oxide restarts: one Oxide, and nothing is lost.
import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';

suite('starts', 9672, async (b, s, check) => {
  const flags = `--remote-debugging-port=${b.port}`;
  const launch = (url, env = {}) => {
    const p = spawn(b.exe, [`--data-dir=${b.dir}`, '--open', url], { env: { ...process.env, ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: flags }, stdio: 'ignore' });
    p.ended = new Promise((ok) => p.on('exit', ok));
    return p;
  };
  const tabs = () => b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>t.data.url)");
  const meet = async () => { b.pages.clear(); await until('the toolbar', async () => { b.ui = await b.page('oxide://chrome/', 3000); return (await tabs()).length > 0; }, 20000); };
  const has = async (all) => until('all pages', async () => { const t = await tabs(); return all.every((u) => t.filter((x) => x === u).length === 1); }, 8000).then(() => true, () => false);
  const leave = async () => { await b.cmd('win.close').catch(() => {}); await until('the end', () => b.targets().then(() => false, () => true), 8000); };

  for (const times of [[0, 0, 0, 0], [0, 50, 150, 300, 600, 1000]]) {
    rmSync(b.dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    mkdirSync(b.dir, { recursive: true });
    writeFileSync(join(b.dir, 'settings.json'), JSON.stringify({ motion: 'off' }));
    const urls = times.map((_, i) => `${s.root}/two?${times.length}-${i}`);
    const all = await Promise.all(times.map(async (ms, i) => { await sleep(ms); return launch(urls[i]); }));
    await meet();
    check(`${times.length} starts within ${times.at(-1)} ms open all their pages, each once`, await has(urls), await tabs());
    await Promise.race([Promise.all(all.map((p) => p.ended)), sleep(1500)]);
    const left = all.filter((p) => p.exitCode === null);
    const codes = all.map((p) => p.exitCode);
    check('and leave one Oxide', left.length === 1 && codes.filter((c) => c === 0).length === times.length - 1, codes);
    await leave();
    await left[0]?.ended;
  }

  // ---- while it restarts
  for (const ms of [0, 60, 200]) {
    const first = `${s.root}/two?first${ms}`, late = `${s.root}/two?late${ms}`;
    const p = launch(first, { OXIDE_TEST_ENGINE: '1' });
    await meet();
    await has([first]);
    await b.ui.eval("document.querySelector('#renew').click()");
    await sleep(ms);
    const q = launch(late);
    await p.ended;
    await sleep(300);
    await meet();
    check(`an address that comes ${ms} ms after the click on Restart is opened`, await has([first, late]), await tabs());
    await leave();
    await q.ended;
  }
  b.ui = null;
});

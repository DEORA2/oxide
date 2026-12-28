// A small web server and one headless Edge with a throwaway profile, for trying page scripts without building Oxide.
// Every host name leads to the server here: nothing is asked of the real internet.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { Browser, sleep, until } from '../e2e/browser.mjs';

export { sleep, until };
const EDGE = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].map((d) => join(d || 'C:/', 'Microsoft/Edge/Application/msedge.exe')).find(existsSync);
export const ui = (name) => readFileSync(new URL(`../../ui/${name}`, import.meta.url), 'utf8');
/** Fills in a token the way Oxide does. A script must hold it exactly once. */
export const fill = (js, map) => Object.entries(map).reduce((s, [k, v]) => {
  if (s.split(k).length !== 2) throw new Error(`${k} must occur once`);
  return s.replace(k, () => v);
}, js);

export async function start() {
  const routes = new Map(); // host + path, or path → text, or [type, text, headers], or a function of the request
  const server = createServer((q, r) => {
    const path = q.url.split('?')[0];
    const host = q.headers.host.split(':')[0];
    let hit = routes.get(host + path) ?? routes.get(path);
    if (typeof hit === 'function') hit = hit(q);
    const [type, body, more] = Array.isArray(hit) ? hit : ['text/html; charset=utf-8', hit];
    r.writeHead(hit === undefined ? 404 : 200, { 'Content-Type': type, 'Cache-Control': 'no-store', ...more });
    r.end(body ?? '');
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const { port } = server.address();

  const base = process.env.OXIDE_TEST_DIR || process.env.TEMP;
  mkdirSync(base, { recursive: true });
  const dir = mkdtempSync(join(base, 'oxide-pages-'));
  const proc = spawn(EDGE, ['--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check', '--mute-audio', '--autoplay-policy=no-user-gesture-required',
    '--disable-background-networking', '--disable-component-update', '--disable-sync', '--disable-extensions', '--disable-default-apps', '--disable-site-isolation-trials', '--disable-features=msEdgeUpdateLaunchServicesPreferredVersion,Translate,HttpsUpgrades,HttpsFirstBalancedModeAutoEnable',
    '--renderer-process-limit=2', '--force-device-scale-factor=1', '--window-size=1280,800', '--remote-debugging-port=0', '--host-resolver-rules=MAP *.test 127.0.0.1, MAP * ~NOTFOUND, EXCLUDE 127.0.0.1', `--user-data-dir=${dir}`, 'about:blank'], { stdio: 'ignore' });
  const gone = new Promise((ok) => proc.on('exit', ok));
  const debug = +(await until('Edge', () => existsSync(join(dir, 'DevToolsActivePort')) && readFileSync(join(dir, 'DevToolsActivePort'), 'utf8').split('\n')[0], 20000));
  const edge = new Browser('', dir, debug); // only its DevTools client is used
  const all = await edge.engine();

  /** A tab of its own. `scripts` run in every frame before the page's. */
  async function tab(scripts = [], { width = 1280, height = 800 } = {}) {
    const { targetId } = await all.send('Target.createTarget', { url: 'about:blank' });
    const page = await edge.pageOf(await until('the tab', async () => (await edge.targets()).find((t) => t.id === targetId)));
    await page.send('Page.enable');
    await page.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    await page.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    let ids = [];
    page.scripts = async (list) => {
      for (const id of ids) await page.send('Page.removeScriptToEvaluateOnNewDocument', { identifier: id });
      ids = [];
      for (const source of list) ids.push((await page.send('Page.addScriptToEvaluateOnNewDocument', { source })).identifier);
    };
    await page.scripts(scripts);
    page.go = async (path, host = 'site.test') => {
      page.events.length = 0;
      await page.send('Page.navigate', { url: `http://${host}:${port}${path}` });
      await until(path, () => page.events.some((e) => e.method === 'Page.domContentEventFired'), 8000);
    };
    page.show = async (html, host = 'site.test', path = `/p${++seq}`) => { routes.set(host + path, html); await page.go(path, host); };
    page.end = () => all.send('Target.closeTarget', { targetId }).catch(() => {});
    return page;
  }
  let seq = 0;

  async function stop() {
    await all.send('Browser.close').catch(() => {});
    if (await Promise.race([gone, sleep(5000, 'slow')]) === 'slow') proc.kill();
    server.close();
    server.closeAllConnections();
    for (let i = 0; i < 20; i++) { try { rmSync(dir, { recursive: true, force: true }); break; } catch { await sleep(150); } }
  }
  return { tab, stop, routes, port };
}

/** Runs `[name, function]` cases on a few tabs at once and says what went wrong. */
export async function each(tabs, cases, run) {
  const bad = [];
  const left = cases.slice();
  await Promise.all(tabs.map(async (t) => {
    for (let c; (c = left.shift());) {
      try { await run(t, c); } catch (e) { bad.push(`${c.name || c[0]}: ${e.message}`); }
    }
  }));
  return bad;
}
export const same = (got, want, what = '') => {
  const [a, b] = [got, want].map((v) => JSON.stringify(v));
  if (a !== b) throw new Error(`${what} is ${a}, should be ${b}`);
};
export const ok = (v, what) => { if (!v) throw new Error(what); };
export const near = (got, want, what, by = 0.02) => { if (!(Math.abs(got - want) <= by)) throw new Error(`${what} is ${got}, should be about ${want}`); };

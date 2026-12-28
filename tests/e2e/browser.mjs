// Starts the real browser with a throwaway profile and drives it over the DevTools protocol.
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

export { sleep };

/** Polls until `f` returns something truthy, and says what was being waited for if it never does. */
export async function until(what, f, ms = 10000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    try { const v = await f(); if (v) return v; } catch (e) { last = e; }
    await sleep(60);
  }
  throw new Error(`timed out waiting for ${what}${last ? `: ${last.message}` : ''}`);
}

class Page {
  constructor(target) { this.target = target; this.seq = 0; this.waiting = new Map(); this.events = []; }
  async open(isPage = true) {
    this.ws = new WebSocket(this.target.webSocketDebuggerUrl);
    await new Promise((ok, no) => { this.ws.onopen = ok; this.ws.onerror = () => no(new Error('debugger connection failed')); });
    this.ws.onmessage = ({ data }) => {
      const m = JSON.parse(data);
      if (m.id) { this.waiting.get(m.id)?.(m); this.waiting.delete(m.id); } else { this.events.push(m); this.on?.(m); }
    };
    this.ws.onclose = () => { for (const f of this.waiting.values()) f({ error: { message: 'the page closed' } }); this.waiting.clear(); };
    if (isPage) await this.send('Runtime.enable');
    return this;
  }
  send(method, params = {}, ms = 8000) {
    return new Promise((ok, no) => {
      const id = ++this.seq;
      const t = setTimeout(() => no(new Error(`${method} got no answer`)), ms);
      this.waiting.set(id, (m) => { clearTimeout(t); m.error ? no(new Error(m.error.message)) : ok(m.result); });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  async eval(expression, ms, userGesture = true) {
    const r = await this.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture }, ms);
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  }
  async shot(file) {
    const { data } = await this.send('Page.captureScreenshot', { format: 'png' });
    writeFileSync(file, Buffer.from(data, 'base64'));
  }
  async click(selector) {
    const p = await until(selector, () => this.eval(`(()=>{const e=document.querySelector(${JSON.stringify(selector)});if(!e)return null;e.scrollIntoView({block:'nearest'});const r=e.getBoundingClientRect();return r.width?{x:r.x+r.width/2,y:r.y+r.height/2}:null})()`));
    // Chromium drops clicks that come before the first frame is on screen.
    await this.eval("new Promise((r)=>{setTimeout(r,400);requestAnimationFrame(()=>requestAnimationFrame(()=>r()))})");
    for (const type of ['mousePressed', 'mouseReleased']) await this.send('Input.dispatchMouseEvent', { type, ...p, button: 'left', clickCount: 1 });
  }
  errors() {
    return this.events.filter((e) => e.method === 'Runtime.exceptionThrown').map((e) => e.params.exceptionDetails.exception?.description || e.params.exceptionDetails.text);
  }
  close() { this.ws?.close(); }
}

export class Browser {
  constructor(exe, dir, port) { Object.assign(this, { exe, dir, port, pages: new Map() }); }
  async start({ fresh = true, args = [], map = [], env = {}, settings, flags: more = '' } = {}) {
    if (fresh) rmSync(this.dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    mkdirSync(this.dir, { recursive: true });
    // Without motion the suites need not wait for things to arrive. The motion suite turns it on.
    const files = join(this.dir, 'files'); // not the user's own Downloads folder
    mkdirSync(files, { recursive: true });
    if (fresh || settings) writeFileSync(join(this.dir, 'settings.json'), JSON.stringify({ motion: 'off', download_dir: files, ...settings }));
    this.log = '';
    this.began = Date.now();
    // A made-up host for the test site: EasyList itself exempts 127.0.0.1 and localhost from hiding.
    const flags = `--remote-debugging-port=${this.port} --host-resolver-rules="${[...map, 'MAP *.oxide-site.test 127.0.0.1'].join(',')}" ${more}`;
    this.proc = spawn(this.exe, [`--data-dir=${this.dir}`, ...args], { env: { ...process.env, ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: flags } });
    this.proc.stderr.on('data', (d) => { this.log += d; if (process.env.OXIDE_TEST_LOG) process.stdout.write(d); });
    this.exited = new Promise((r) => this.proc.on('exit', r));
    this.ui = await this.page('oxide://chrome/');
    await until('the toolbar', () => this.ui.eval("document.querySelectorAll('.tab').length > 0"));
    this.menu = await this.page('oxide://overlay/');
  }
  /** The engine listens at the other address if one before it, which is still ending, has the first. */
  async json(what) {
    for (const host of ['127.0.0.1', '[::1]']) try { return await (await fetch(`http://${host}:${this.port}/json/${what}`)).json(); } catch (e) { if (host[0] === '[') throw e; }
  }
  async targets() { return this.json('list'); }
  /** The page whose address starts with `url`, or matches it if it is a pattern. */
  async page(url, ms = 15000) {
    const fits = (t) => t.type !== 'service_worker' && (url instanceof RegExp ? url.test(t.url) : t.url.startsWith(url));
    const t = await until(url, async () => (await this.targets()).find(fits), ms);
    const p = await this.pageOf(t);
    // The address changes before the new document takes over, so wait for that too.
    await until(`${url} to load`, async () => fits({ url: await p.eval("document.readyState==='loading'?'':location.href", undefined, false) }), ms);
    return p;
  }
  async engine() {
    const { webSocketDebuggerUrl } = await this.json('version');
    return new Page({ webSocketDebuggerUrl }).open(false);
  }
  async killEngine() {
    process.kill((await (await this.engine()).send('SystemInfo.getProcessInfo')).processInfo.find((p) => p.type === 'browser').id);
  }
  /** Ends the process behind `page`: the one that gets busy when that page does. */
  async kill(page) {
    const all = await this.engine();
    const list = async () => (await all.send('SystemInfo.getProcessInfo')).processInfo.filter((p) => p.type === 'renderer');
    const was = new Map((await list()).map((p) => [p.id, p.cpuTime]));
    await page.eval('(()=>{const t=performance.now();while(performance.now()-t<600);})()');
    const used = (await list()).map((p) => [p.cpuTime - (was.get(p.id) ?? 0), p.id]).sort((a, b) => b[0] - a[0]);
    all.close();
    process.kill(used[0][1]);
  }
  async pageOf(target) {
    if (!this.pages.has(target.id)) this.pages.set(target.id, await new Page(target).open().catch(() => new Page(target).open())); // now and then the first line stays dead
    return this.pages.get(target.id);
  }
  /** Buttons that install or remove something ignore clicks right after they appear. */
  async confirm(selector) { await sleep(500); await this.menu.click(selector); }
  /** The engine's windows inside the browser window from top to bottom, which no page can tell. */
  async stack() {
    const out = execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(import.meta.dirname, 'stack.ps1'), String(this.proc.pid)]).toString();
    return out.split(/\r?\n/).filter(Boolean).map((l) => { const [left, top, width, height] = l.split(' ').map(Number); return { left, top, width, height }; });
  }
  tell(cmd, args = {}) { return this.ui.eval(`chrome.webview.postMessage(${JSON.stringify({ cmd, args })})`); }
  cmd(name) { return this.tell('cmd', { name }); }
  go(text, newTab = false) { return this.tell('go', { text, newTab }); }
  async stop() {
    if (this.proc.exitCode === null) {
      await this.cmd('win.close').catch(() => {});
      if (await Promise.race([this.exited, sleep(6000, 'slow')]) === 'slow') { this.proc.kill(); throw new Error('the browser did not close'); }
    }
    for (const p of this.pages.values()) p.close();
    this.pages.clear();
    return this.proc.exitCode;
  }
}
/** The engine drops presses on a page until it has drawn it for the first time, as nobody can see yet what they press. */
export const drawn = (p) => until('its first picture', () => p.eval("performance.getEntriesByType('paint').length > 0"), 3000).catch(() => {});
export const scratch = (name) => join(process.env.OXIDE_TEST_DIR || process.env.TEMP, `oxide-e2e-${name}`);

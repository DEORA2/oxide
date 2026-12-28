// What the two suites for spaces share: a website with accounts, and ways to change the space.
import { readdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { until } from './browser.mjs';

/** Says who is signed in. /in?anna signs in. */
export async function accounts() {
  const hits = [];
  const server = createServer((q, r) => {
    const u = new URL(q.url, 'http://x');
    const who = /who=(\w+)/.exec(q.headers.cookie || '')?.[1] || 'nobody';
    const hit = { path: q.url, method: q.method, who, body: '' };
    hits.push(hit);
    q.on('data', (d) => { hit.body += d; });
    if (u.pathname === '/favicon.ico') { r.writeHead(404); return r.end(); }
    if (u.pathname === '/slow.bin') {
      r.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Content-Disposition': 'attachment; filename="slow.bin"', 'Content-Length': 5e6 });
      const t = setInterval(() => r.write(Buffer.alloc(2000)), 100);
      return r.on('close', () => clearInterval(t));
    }
    const name = u.pathname === '/in' ? u.search.slice(1) : who;
    const page = `<!doctype html><title>${u.pathname.slice(1)} ${name}</title><body style="background:#143;color:#fff">${name}
      <a id="pop" onclick="window.made=window.open('/child')">pop</a><form id="f" method="post" action="/posted" target="_blank"><input name="a" value="b"></form>
      <script>window.log=[];document.addEventListener('visibilitychange',()=>log.push([document.visibilityState,Date.now()]))</script>`;
    setTimeout(() => {
      r.writeHead(200, { 'Content-Type': 'text/html', 'Cache-Control': 'no-store', ...(u.pathname === '/in' && { 'Set-Cookie': `who=${name}; Max-Age=9000` }) });
      r.end(page);
    }, +u.searchParams.get('ms') || 0);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  return { root: `http://acct.oxide-site.test:${server.address().port}`, hits, at: (path) => hits.filter((h) => h.path === path).at(-1) };
}

export function spaces(b) {
  const now = () => b.ui.eval("(()=>{const e=document.querySelector('#space');return e.hidden?null:e.querySelector('span').textContent})()");
  const row = () => b.ui.eval("[...document.querySelectorAll('#tabs .tab')].filter(t=>!t.inert).map(t=>t.data)");
  const rowIs = (want, ms = 5000) => { let got; return until(`the tabs ${want}`, async () => { got = (await row()).map((t) => t.title || t.url).join(','); return got === want; }, ms).then(() => true, () => got); };
  const text = () => b.menu.eval("document.querySelector('#root').innerText");
  const rename = async (name) => {
    await until('the field for the name', () => b.menu.eval("!!document.querySelector('.find input')&&!!document.querySelector('.dots')"));
    await b.menu.eval(`(()=>{const i=document.querySelector('.find input');i.value=${JSON.stringify(name)};i.dispatchEvent(new Event('input'))})()`);
    await until('the name', async () => (await now()) === name);
  };
  const make = async (name) => {
    await b.menu.eval("document.querySelector('#root').replaceChildren()"); // the editor of the space before
    await b.tell('space.new');
    await rename(name);
    await b.tell('overlay.hide');
  };
  /** Opens the menu of spaces and presses one of them. */
  const list = async () => {
    await b.menu.eval("document.querySelector('#root').replaceChildren()"); // what is there now is not the answer
    await b.tell('overlay.hide');
    await b.tell('menu', { kind: 'spaces', rect: { left: 10, right: 60, top: 10, bottom: 34, again: true } });
    await until('the list of spaces', () => b.menu.eval("!!document.querySelector('[role=menuitemradio]')"));
    return b.menu.eval("[...document.querySelectorAll('[role=menuitemradio]')].map(r=>r.innerText.replace(/\\s*\\n\\s*/g,' ').trim())");
  };
  const go = async (name) => {
    await list();
    await b.menu.eval(`[...document.querySelectorAll('[role=menuitemradio]')].find(r=>r.querySelector('span').textContent===${JSON.stringify(name)}).click()`);
    await until(`the space ${name}`, async () => (await now()) === name);
  };
  /** Reads one of the browser's own notes, or writes it. */
  const kv = (k, v) => {
    const db = new DatabaseSync(join(b.dir, 'browser.db'), { readOnly: v === undefined });
    try {
      if (v !== undefined) db.prepare('INSERT OR REPLACE INTO kv(k,v) VALUES(?,?)').run(k, v);
      return db.prepare('SELECT v FROM kv WHERE k=?').get(k)?.v;
    } finally { db.close(); }
  };
  const folders = () => readdirSync(join(b.dir, 'engine', 'EBWebView')).filter((f) => /^WV2Profile_/i.test(f));
  return { now, row, rowIs, text, rename, make, list, go, kv, folders };
}

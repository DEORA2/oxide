// Downloads that outlive the tab or window they started in.
import { existsSync, renameSync, statSync, writeFileSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';

suite('files', 9465, async (b, s, check) => {
  let up = true, cuts = 0;
  const server = createServer((q, r) => {
    const path = q.url.split('?')[0];
    if (path === '/page') { r.writeHead(200, { 'Content-Type': 'text/html' }); return r.end(`<!doctype html><title>Files</title><a id=go target=_blank href="/slow.bin?tab">file</a>`); }
    if (path === '/said.txt' || path === '/program.exe') {
      r.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Content-Disposition': `attachment; filename="${q.url.split('?name=')[1] || path.slice(1)}"` });
      return r.end(q.url.includes('virus') ? 'oxide-test:virus' : q.url.includes('slow') ? 'oxide-test:slow' : 'only text');
    }
    if (path === '/cut.bin') {
      const from = +(/bytes=(\d+)/.exec(q.headers.range || '')?.[1] ?? 0);
      cuts++;
      r.writeHead(from ? 206 : 200, { 'Content-Type': 'application/octet-stream', 'Content-Disposition': 'attachment; filename="cut.bin"', 'Accept-Ranges': 'bytes', ETag: '"1"', 'Content-Length': 400000 - from, ...(from && { 'Content-Range': `bytes ${from}-399999/400000` }) });
      r.write(Buffer.alloc(from ? 400000 - from : 100000));
      return from ? r.end() : setTimeout(() => q.socket.destroy(), 1200);
    }
    if (!up) { r.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Content-Disposition': 'attachment; filename="again.bin"', 'Content-Length': 90000 }); r.write(Buffer.alloc(10)); return setTimeout(() => q.socket.destroy(), 100); }
    // About a second and a half in all.
    r.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Content-Disposition': `attachment; filename="${path === '/again.bin' ? 'again' : 'slow'}.bin"`, 'Content-Length': 15 * 6000 });
    let n = 0;
    const t = setInterval(() => { r.write(Buffer.alloc(6000)); if (++n === 15) { clearInterval(t); r.end(); } }, 100);
    r.on('close', () => clearInterval(t));
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const root = `http://127.0.0.1:${server.address().port}`;
  await b.start();
  const asks = (page) => page.eval("new Promise((ok) => { const f = (e) => { if (e.data.re === 4711) { chrome.webview.removeEventListener('message', f); ok(e.data.data); } }; chrome.webview.addEventListener('message', f); chrome.webview.postMessage({ cmd: 'downloads.list', id: 4711, args: {} }); })");
  const list = () => asks(b.ui);
  const tabs = () => b.ui.eval("[...document.querySelectorAll('.tab')].map((t) => t.data)");
  const whole = (d) => d?.state === 'done' && d.scan === 'clean' && d.got === 90000 && existsSync(d.path) && statSync(d.path).size === 90000;
  const done = (n) => until('the file', async () => { const l = await list(); return l.length === n && whole(l[0]) && l; }, 7000).catch(() => null);

  await b.go(`${root}/page`);
  const p = await b.page(`${root}/page`);
  await p.click('#go');
  await until('the download', async () => (await list()).length === 1);
  await sleep(500);
  await until('one tab', async () => (await tabs()).length === 1, 1200).catch(() => {}); // the file takes longer than that
  check('a link that opens a file in a new tab leaves no empty tab', (await tabs()).length === 1, (await tabs()).map((t) => t.url));
  check('and the file arrives', !!(await done(1)), await list());

  await b.cmd('tab.new');
  await b.go(`${root}/slow.bin?closed`);
  await until('the download', async () => (await list()).length === 2);
  await b.cmd('tab.close');
  await sleep(200);
  const mid = (await list())[0];
  check('a download goes on when its tab is closed', (await tabs()).length === 1 && !!(await done(2)), [mid, await list()]);
  const speed = mid.state === 'active' && mid.got < 90000;
  check('and still shows how far it is', speed, mid);

  // Only the engines of the tabs on screen, the toolbar and the menu are left.
  const views = async () => (await b.targets()).filter((t) => t.type === 'page').map((t) => t.url);
  check('nothing stays behind afterwards', !!(await until('tidy', async () => (await views()).length === 3, 4000).catch(() => false)), await views());

  await b.cmd('win.new');
  const other = await until('the other window', async () => (await b.targets()).filter((t) => t.url.startsWith('oxide://chrome/')).find((t) => !b.pages.has(t.id)));
  const ui2 = await b.pageOf(other);
  await until('its tab', () => ui2.eval("document.querySelectorAll('.tab').length > 0"));
  await ui2.eval(`chrome.webview.postMessage(${JSON.stringify({ cmd: 'go', args: { text: `${root}/slow.bin?window` } })})`);
  await until('the download', async () => (await list()).length === 3);
  await ui2.eval("chrome.webview.postMessage({ cmd: 'cmd', args: { name: 'win.close' } })");
  check('a download goes on when its window is closed', !!(await done(3)), await list());

  up = false;
  await b.go(`${root}/again.bin`);
  const bad = await until('it to fail', async () => (await list()).find((d) => d.path.endsWith('again.bin') && d.state === 'failed'), 12000).catch(async () => (await list())[0]);
  await b.tell('downloads.act', { id: bad.id, what: 'retry' });
  await sleep(1500);
  const still = await list();
  check('trying again in vain keeps the entry and the page', still.some((d) => d.path.includes('again') && d.again) && (await tabs()).some((t) => t.url === `${root}/page`), [still.map((d) => [d.path, d.state]), (await tabs()).map((t) => t.url)]);
  up = true;
  const entry = (await list()).find((d) => d.path.includes('again') && d.again);
  if (entry) await b.tell('downloads.act', { id: entry.id, what: 'retry' });
  await until('the file', async () => (await list()).filter((d) => d.path.includes('again')).some(whole), 7000).catch(() => {});
  const got = (await list()).filter((d) => d.path.includes('again'));
  check('once the server is back it arrives, in place of the failed one', got.length === 1 && whole(got[0]), got);
  await sleep(300);
  check('and the tab it needed is gone', (await tabs()).length === 1, (await tabs()).map((t) => t.url));
  await b.stop();
  await b.start({ fresh: false });
  const later = await list();
  check('the list is the same after a restart', later.filter((d) => d.path.includes('again')).length === 1 && later.every((d) => d.state === 'done') && later.length === 4, later.map((d) => [d.path, d.state]));

  // ---- a private download whose window is gone and whose connection drops
  const windows = async () => (await b.targets()).filter((t) => t.url.startsWith('oxide://chrome/'));
  const other2 = async () => { const t = await until('a private window', async () => (await windows()).find((x) => !b.pages.has(x.id))); const ui = await b.pageOf(t); await until('its tab', () => ui.eval("document.querySelectorAll('.tab').length > 0")); return ui; };
  await b.cmd('win.private');
  const a = await other2();
  await b.cmd('win.private');
  const z = await other2();
  await a.eval(`chrome.webview.postMessage(${JSON.stringify({ cmd: 'go', args: { text: `${root}/cut.bin` } })})`);
  await until('the download', async () => (await asks(z)).some((d) => d.path.endsWith('cut.bin')));
  await a.eval("chrome.webview.postMessage({ cmd: 'cmd', args: { name: 'win.close' } })");
  await until('the engine to pick it up again', async () => cuts > 1, 12000).catch(() => {});
  await sleep(700);
  const [open, hidden] = [await list(), await asks(z)];
  check('a private download stays out of the normal list, whatever happens to it', cuts > 1 && open.length === 4 && hidden.length === 1, [cuts, open.map((d) => d.path), hidden.map((d) => [d.path, d.state])]);
  await z.eval("chrome.webview.postMessage({ cmd: 'cmd', args: { name: 'win.close' } })");
  await until('one window', async () => (await windows()).length === 1);

  // ---- the virus scan
  await b.go(`${root}/said.txt?plain&name=plain.txt`);
  const plain = await until('the scan', async () => (await list()).find((d) => d.path.endsWith('said.txt') && d.scan), 9000).catch(async () => (await list())[0]);
  const mark = await readFile(`${plain.path}:Zone.Identifier`, 'utf8').catch(() => '');
  check('a finished file has been checked for viruses and is marked as coming from the internet', plain.scan === 'clean' && /ZoneId=3/.test(mark), [plain, mark]);
  if (process.argv[2].includes('debug')) { // only test builds know the pretended virus
    await b.go(`${root}/said.txt?slow`);
    const during = await until('the scan to run', async () => (await list()).find((d) => d.state === 'scanning'), 5000).catch(() => null);
    if (during) await b.tell('downloads.act', { id: during.id, what: 'open' });
    check('until the scan is done the file cannot be opened', !!during && during.state === 'scanning', await list());
    await until('the end of it', async () => (await list()).every((d) => d.state !== 'scanning'));
    await b.go(`${root}/said.txt?slow&name=moved.txt`);
    const moving = await until('another scan', async () => (await list()).find((d) => d.state === 'scanning'), 5000).catch(() => null);
    if (moving) renameSync(moving.path, `${moving.path}.moved`);
    await until('the end of it', async () => (await list()).every((d) => d.state !== 'scanning'));
    const moved = (await list()).find((d) => d.id === moving?.id);
    check('a file that is moved during its scan is not called a virus', moved?.state === 'done' && moved.missing && moved.scan.startsWith('unknown:'), moved);
    const changed = (await list()).find((d) => d.id === plain.id);
    writeFileSync(changed.path, 'oxide-test:virus, under the name of a file that was fine');
    const says = (await list()).find((d) => d.id === plain.id);
    check('"No virus found" is not said about another file of that name', says.state === 'done' && says.scan === '', says);
    await b.tell('downloads.act', { id: changed.id, what: 'open' });
    const again = await until('a new verdict', async () => (await list()).find((d) => d.id === plain.id && d.state === 'infected'), 5000).catch(() => null);
    check('another file under the name of a clean one is checked before it opens', !!again && !existsSync(again.path), await list());
    writeFileSync(again.path, 'a new file of the user');
    check('nor "Do not open" about one that came after the virus was removed', (await list()).find((d) => d.id === plain.id).left === false, await list());
    await b.go(`${root}/said.txt?virus`);
    const bad = await until('the verdict', async () => (await list()).find((d) => d.state === 'infected' && d.id > plain.id)).catch(() => null);
    check('a file with a virus is named and removed', bad?.scan === 'virus:Trojan:Test/Pretend.A' && !bad.left && !existsSync(bad.path), bad);
    await b.cmd('open.downloads');
    const page = await b.page('oxide://downloads/');
    const text = await until('the row', () => page.eval("document.querySelector('.dl[data-state=infected]')?.innerText"));
    check('the list says so and offers no way to open it', /Virus found: Trojan:Test\/Pretend\.A\. The file was removed/.test(text) && await page.eval("!document.querySelector('.dl[data-state=infected] button.dl-name')"), text);
    await b.stop();
    await b.start({ fresh: false });
    check('and still after a restart', (await list()).some((d) => d.id === bad?.id && d.state === 'infected'), await list());
  }
  server.closeAllConnections();
  server.close();
});

// The protections around pages: what the address bar says, what pages may reach, and what happens after trouble.
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createServer as createSecure } from 'node:https';
import { basename, join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { scratch, sleep, until } from './browser.mjs';
import { BAD, GOOD } from './certs.mjs';
import { suite } from './kit.mjs';

const PAGES = {
  '/opener': '<title>Opener</title><button id="b" onclick="w=window.open(\'/child\')">open</button>',
  '/child': '<title>Child</title>',
  '/blob': `<title>Blob</title><button id="b">go</button><script>b.onclick=()=>{location=URL.createObjectURL(new Blob(['<title>Made here</title><p>made</p><script>document.onclick=()=>window.open("//ads.test/");for(let i=0;i<3;i++)window.open(${'`'}/child?${'$'}{i}${'`'},"w"+i)<\\/script>'],{type:'text/html'}))}</script>`,
  '/keeps': '<title>Keeps</title><script>setInterval(()=>window.open("//ads.test/"),400)</script>',
  '/full': '<title>Full</title><h1>film</h1>',
  '/empty': '<title>Empty</title><button id="b" onclick="w=window.open();w.document.write(\'<h1>Update your browser</h1>\')">open</button>',
};
const respond = (q, r) => {
  const path = q.url.split('?')[0];
  if (path === '/away') { r.writeHead(302, { Location: `http://www.known.test:${q.socket.localPort}/arrived` }); return r.end(); }
  if (path === '/helper.dll') { r.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Content-Disposition': 'attachment; filename="version.dll"' }); return r.end(Buffer.alloc(2000, 7)); }
  r.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
  r.end(`<!doctype html>${PAGES[path] || '<title>Plain</title><p>text</p>'}`);
};
const serve = async (server) => { await new Promise((ok) => server.listen(0, '127.0.0.1', ok)); return server.address().port; };

suite('guard', 9532, async (b, s, check) => {
  const near = [];
  const servers = [createServer(respond), createSecure({ key: GOOD.key, cert: GOOD.cert }, respond), createSecure({ key: BAD.key, cert: BAD.cert }, respond), createServer((q, r) => { near.push(q.url); r.writeHead(200, { 'Access-Control-Allow-Origin': '*' }); r.end('x'); })];
  const [plain, good, bad, home] = [await serve(servers[0]), await serve(servers[1]), await serve(servers[2]), await serve(servers[3])];
  const map = ['MAP *.known.test 127.0.0.1', 'MAP *.evil.test 127.0.0.1'];
  const flags = `--ip-address-space-overrides=${[plain, good, bad].map((p) => `127.0.0.1:${p}=public`).join(',')} --ignore-certificate-errors-spki-list=${GOOD.hash}`;
  const start = { map, flags, env: { OXIDE_TEST_SAVE: 'saved by test.mhtml' } };
  await b.start(start);
  const bar = () => b.ui.eval("({text:document.querySelector('#url').value,front:document.querySelector('#where i').textContent,name:document.querySelector('#where b').textContent,rest:document.querySelector('#where > i').textContent,told:document.querySelector('#address').classList.contains('told'),bad:document.querySelector('#site').classList.contains('bad'),lock:document.querySelector('#site path')?.getAttribute('d')||''})");
  const tabs = () => b.ui.eval("[...document.querySelectorAll('.tab')].map((t)=>t.data)");
  const active = async () => (await tabs()).find((t) => t.id === undefined) || b.ui.eval("document.querySelector('.tab.on')?.data");
  const LOCK = /^M5\.5/;

  // ---- what the address bar says
  const evil = `www.evil.test:${plain}`;
  for (const [what, user] of [['wide blanks', 'www.paypal.com%E3%80%80%E2%80%83%E3%80%80'], ['strokes that look like slashes', 'accounts.google.com%E2%81%84signin%E2%81%84v2'], ['nothing but a name', 'www.paypal.com']]) {
    await b.go(`http://${user}@${evil}/x`);
    await until('page', async () => (await bar()).text.includes('evil.test'));
    await sleep(150);
    const t = await bar();
    check(`a user name with ${what} is not shown`, t.text === `http://${evil}/x` && t.name === `evil.test:${plain}` && t.told, t);
  }
  await b.go(`http://www.paypal.com.${'a'.repeat(60)}.${'b'.repeat(60)}.${'c'.repeat(60)}.evil.test:${plain}/signin`);
  await until('long host', async () => (await bar()).front.length > 100);
  const seen = await b.ui.eval("(()=>{const n=document.querySelector('#where b').getBoundingClientRect(),u=document.querySelector('#url').getBoundingClientRect();return n.left>=u.left&&n.right<=u.right})()");
  check('the owner of a long host stays in view', seen && (await bar()).name.startsWith('evil.test'), await bar());
  await b.go(`http://${evil}/%E2%81%84a%20b%C3%A4`);
  await until('odd path', async () => (await bar()).text.includes('/%E2'));
  check('a path with look-alikes stays in its raw form', (await bar()).text.endsWith('/%E2%81%84a%20b%C3%A4'), await bar());

  // ---- leaving
  await b.go(`http://${evil}/keeps`);
  await until('its attempts', () => b.ui.eval("!document.querySelector('#held').hidden"), 4000).catch(() => {});
  await b.go(`http://${evil}/away`);
  check('a page that keeps trying to open ads cannot hold on to the tab', !!(await until('the other site', async () => (await bar()).text.endsWith('/arrived'), 4000).catch(() => false)), await bar());

  // ---- the padlock
  await b.go(`https://www.known.test:${good}/`);
  check('a site that proved who it is has a padlock', !!(await until('padlock', async () => LOCK.test((await bar()).lock), 4000).catch(() => false)), await bar());
  const pub = await b.page(`https://www.known.test:${good}/`);

  // ---- programs on this computer
  near.length = 0;
  const asked = await pub.eval(`Promise.race([fetch('http://127.0.0.1:${home}/secret',{mode:'no-cors'}).then(()=>'answered',()=>'refused'),new Promise((ok)=>setTimeout(()=>ok('asks'),1200))])`);
  check('a website cannot reach programs on this computer without a question', asked !== 'answered' && !near.length, [asked, near]);
  await b.go(`https://www.known.test:${bad}/`);
  await until('warning', async () => (await bar()).text.includes(String(bad)));
  await sleep(500);
  const t = await bar();
  check('a site with a wrong certificate has a warning instead', t.bad && !LOCK.test(t.lock), t);

  // ---- the browser's own pages
  await b.go(`http://${evil}/opener`);
  const opener = await b.page(`http://${evil}/opener`);
  await opener.click('#b');
  await b.page(`http://${evil}/child`);
  await b.go('oxide://newtab/');
  await b.page('oxide://newtab');
  const went = {};
  for (const to of ['oxide://settings/', 'oxide://crash/', 'oxide://chrome/']) {
    await opener.eval(`try{w.location=${JSON.stringify(to)}}catch(e){}`);
    await sleep(250);
    const url = await b.ui.eval("document.querySelector('.tab.on').data.url");
    if (url !== 'oxide://newtab/') went[to] = url;
  }
  check('a page cannot steer a tab of the browser', !Object.keys(went).length, went);
  const nt = await b.page('oxide://newtab');
  await nt.eval("for(const args of [{download_dir:'C:/evil'},{home:'https://evil.test/'}])chrome.webview.postMessage({cmd:'settings.set',args});chrome.webview.postMessage({cmd:'clear',args:{what:['history'],since:0}})");
  await b.cmd('open.settings');
  const set = await b.page('oxide://settings');
  await set.eval("chrome.webview.postMessage({cmd:'settings.set',args:{download_dir:'C:/evil'}})");
  await sleep(300);
  const kept = JSON.parse(readFileSync(join(b.dir, 'settings.json'), 'utf8'));
  check('each of its pages may change only its own things', !String(kept.home).includes('evil') && !kept.download_dir.includes('evil'), [kept.home, kept.download_dir]);
  check('and refuses text that would become a program', await set.eval("(()=>{try{document.createElement('div').innerHTML='<b>x</b>';return false}catch{return true}})()"));

  // ---- pages without an address of their own
  await b.go(`http://${evil}/blob`);
  await (await b.page(`http://${evil}/blob`)).click('#b');
  const before = (await tabs()).length;
  check('a page made by a page cannot open tabs either', !!(await until('held', () => b.ui.eval("!document.querySelector('#held').hidden"), 4000).catch(() => false)) && (await tabs()).length === before, (await tabs()).length - before);
  const made = await b.page('blob:');
  await until('its text', () => made.eval("!!document.querySelector('p')"));
  await made.click('p');
  check('nor use a press for an ad', !!(await until('second', () => b.ui.eval("+document.querySelector('#held b').textContent > 1"), 4000).catch(() => false)) && (await tabs()).length === before, [await b.ui.eval("document.querySelector('#held').innerText"), (await tabs()).length - before]);
  await b.go(`http://${evil}/empty`);
  await (await b.page(`http://${evil}/empty`)).click('#b');
  await until('empty tab', async () => (await bar()).text === 'about:blank');
  await b.ui.click('#site');
  const about = await until('site menu', async () => { const x = await b.menu.eval("document.querySelector('#root').innerText"); return x.includes('about:blank') && x; });
  check('a tab filled by a website does not look like an empty one', about.includes('made by www.evil.test'), about);
  await b.tell('focusPage');
  await b.cmd('tab.close');

  // ---- files
  const page = join(b.dir, 'saved.html');
  const other = `file://localhost/${b.dir[0]}$/none.png`;
  writeFileSync(page, `<title>Saved</title><iframe src="${other}"></iframe><a id="a" href="file://localhost/none/x.html">x</a>`);
  await b.go(page);
  const file = await b.page('file:///');
  await sleep(300);
  await file.click('#a');
  await sleep(400);
  const now = await b.ui.eval("document.querySelector('.tab.on').data.url");
  check('a saved page cannot lead to another computer', now.startsWith('file:///') && !(await b.targets()).some((x) => x.url.startsWith('file://localhost')), now);
  await b.go(`http://${evil}/full`);
  const full = await b.page(`http://${evil}/full`);
  await b.cmd('page.save');
  const files = join(b.dir, 'files');
  check('saving a page asks for the place and checks the file', !!(await until('note', () => b.ui.eval("document.querySelector('#note').textContent"), 6000).catch(() => '')).startsWith('Page saved') && existsSync(join(files, 'saved by test.mhtml')), await b.ui.eval("document.querySelector('#note').textContent"));
  rmSync(join(files, 'saved by test.mhtml'), { force: true });
  await full.eval("location='/helper.dll'");
  check('a file that programs load by themselves is never saved without asking', !!(await until('file', () => existsSync(join(files, 'saved by test.mhtml')), 6000).catch(() => false)) && !existsSync(join(files, 'version.dll')));

  // ---- full screen
  const boxes = () => execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(import.meta.dirname, 'boxes.ps1'), String(b.proc.pid)]).toString().split(/\r?\n/).filter((x) => x.startsWith('OxideNotice'));
  await full.eval('document.documentElement.requestFullscreen()');
  await sleep(300);
  const says = boxes();
  check('full screen says whose page it is and how to leave', says.length === 1 && says[0] === 'OxideNotice|True|www.evil.test is now full screen. Press Esc to leave.', says);
  await full.eval('document.exitFullscreen()');
  await sleep(500);
  check('and the words go with it', !boxes().length, boxes());

  // ---- a newer engine
  await b.stop();
  const copies = async (what) => { b.pages.clear(); await until(what, async () => { b.ui = await b.page('oxide://chrome/', 3000); return (await tabs()).length > 0; }, 20000); };
  await b.start({ ...start, fresh: false, env: { OXIDE_TEST_ENGINE: '1' } });
  await b.go(`http://${evil}/child?kept`);
  await b.page(`http://${evil}/child?kept`);
  await sleep(300);
  check('a waiting engine update is offered', await b.ui.eval("!document.querySelector('#renew').hidden"));
  const old = b.proc;
  await b.ui.click('#renew');
  check('the old copy ends', (await Promise.race([b.exited, sleep(12000, 'still running')])) === 0, old.exitCode);
  await copies('new copy');
  check('and a new one has the same tabs', !!(await until('tabs', async () => (await tabs()).some((x) => x.url.endsWith('?kept')), 5000).catch(() => false)) && await b.ui.eval("document.querySelector('#restarted').hidden"), await tabs());
  await b.cmd('win.close');
  await until('closed', () => b.targets().then(() => false, () => true), 8000);

  // ---- after several crashes
  const db = new DatabaseSync(join(b.dir, 'browser.db'));
  db.prepare("insert into kv(k,v) values('careful_start','1') on conflict(k) do update set v='1'").run();
  db.close();
  b.pages.clear();
  await b.start({ ...start, fresh: false });
  await until('note', () => b.ui.eval("!document.querySelector('#restarted').hidden"));
  await sleep(300);
  const list = await tabs();
  check('after several crashes the tabs come back without loading', list.some((x) => x.url.endsWith('?kept')) && (await b.ui.eval("document.querySelector('.tab.on').data.url")) === 'oxide://newtab/' && !(await b.targets()).some((x) => x.url.includes('?kept')), list);

  // ---- switches from outside, with a profile that is the usual one
  const dir = scratch('guard-usual');
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  mkdirSync(dir, { recursive: true });
  const usual = spawn(b.exe, [], { env: { ...process.env, LOCALAPPDATA: dir, WebView2_Additional_Browser_Arguments: '--remote-debugging-port=9549' } });
  await until('its profile', () => existsSync(join(dir, 'OxideBrowser', 'engine', 'EBWebView', 'Default')), 10000).catch(() => {});
  await sleep(1500);
  const open = (await Promise.all(['127.0.0.1', '[::1]'].map((h) => fetch(`http://${h}:9549/json/version`).then(() => true, () => false)))).includes(true);
  check('other programs cannot open a door into the engine', !open && usual.exitCode === null, [open, usual.exitCode]);
  // Outside of tests the folder of the profile is not on the command line, and may not get there: that turns updates off.
  const under = (pid) => JSON.parse(spawnSync('powershell', ['-NoProfile', '-Command', `ConvertTo-Json -Compress @(Get-CimInstance Win32_Process -Filter "ParentProcessId=${pid}" | Select-Object ProcessId, Name, CommandLine)`], { encoding: 'utf8' }).stdout || '[]');
  const over = new Promise((ok) => usual.on('exit', ok));
  const [mine] = under(usual.pid).filter((x) => /^msedgewebview2/i.test(x.Name));
  process.kill(mine.ProcessId);
  await Promise.race([over, sleep(10000)]);
  const again = await until('the new copy', () => under(usual.pid).find((x) => x.Name.toLowerCase() === basename(b.exe).toLowerCase()), 8000).catch(() => null);
  check('after a breakdown it starts again as it was started', !!again && /--after-crash=/.test(again.CommandLine) && !/--data-dir/.test(again.CommandLine), again);
  await sleep(1500);
  if (again) process.kill(again.ProcessId);
  usual.kill();
  for (const x of servers) { x.closeAllConnections?.(); x.close(); }
});

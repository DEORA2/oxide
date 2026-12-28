// Updates from start to end: node tests/update.mjs <oxide-browser.exe or "Oxide Setup.exe"> [part of a case's name]
// Each case has a folder, a registry key, a key pair and a server of its own. Nothing asks GitHub.
import { spawn, spawnSync } from 'node:child_process';
import { createHash, createPrivateKey, generateKeyPairSync, sign } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';
import { Browser, sleep, until } from './e2e/browser.mjs';
import { zip } from './e2e/crx.mjs';

const given = resolve(process.argv[2]), only = process.argv[3] || '';
const sha = (b) => createHash('sha256').update(b).digest('hex');
const pair = () => { const k = generateKeyPairSync('ec', { namedCurve: 'P-256', publicKeyEncoding: { type: 'spki', format: 'der' }, privateKeyEncoding: { type: 'pkcs8', format: 'der' } }); return { pub: k.publicKey, secret: createPrivateKey({ key: k.privateKey, format: 'der', type: 'pkcs8' }) }; };
const base = mkdtempSync(join(process.env.OXIDE_TEST_DIR || tmpdir(), 'oxide-update-'));
const reg = (...a) => spawnSync('reg', a, { encoding: 'utf8' });

// The program under test. A setup file is installed once, as a user would do it, and is then also what the release holds.
const real = /setup/i.test(basename(given));
let program = readFileSync(given), remover = Buffer.from('the new remover'), licenses = Buffer.from('new licenses');
if (real) {
  const root = join(base, 'setup');
  for (const d of ['Start', 'Desktop']) mkdirSync(join(root, d), { recursive: true });
  const r = spawnSync(given, ['--quiet', `--test-root=${root}`], { encoding: 'utf8', timeout: 60000 });
  if (r.status) throw new Error(`the setup failed: ${r.stderr}`);
  [program, remover, licenses] = ['Oxide.exe', 'Uninstall.exe', 'Licenses.txt'].map((n) => readFileSync(join(root, 'Programs', 'Oxide', n)));
  reg('delete', `HKCU\\Software\\OxideTest\\${basename(root)}`, '/f');
}
const pack = (exe) => zip({ 'Oxide.exe': exe, 'Uninstall.exe': remover, 'Licenses.txt': licenses });
const good = real ? readFileSync(given) : Buffer.concat([Buffer.from('a program stands before the archive'), pack(program)]);
const version = JSON.parse(spawnSync('powershell', ['-NoProfile', '-Command', `(Get-Item '${given}').VersionInfo.ProductVersion | ConvertTo-Json`], { encoding: 'utf8' }).stdout).trim();

class Case {
  constructor(name, port) {
    this.name = name;
    this.lines = [];
    this.bad = 0;
    this.root = join(base, name.replace(/\W+/g, '-').slice(0, 30));
    this.app = join(this.root, 'Programs', 'Oxide');
    this.exe = join(this.app, `Oxide-${port}.exe`); // a name of its own, to tell the cases apart
    this.profile = join(this.root, 'profile');
    this.updates = join(this.profile, 'update');
    this.key = pair();
    this.hits = [];
    this.files = {};
    this.b = new Browser(this.exe, this.profile, port);
    this.entry = `HKCU\\Software\\OxideTest\\${basename(this.root)}\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Oxide`;
  }
  check(what, ok, got) { if (!ok) this.bad++; this.lines.push(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : `\n       got ${JSON.stringify(got)}`}`); }
  async open() {
    mkdirSync(this.app, { recursive: true });
    writeFileSync(this.exe, program);
    writeFileSync(join(this.app, 'Uninstall.exe'), 'the old remover');
    // Each copy of the program has a folder of its own in the profile, named after where the copy is.
    this.dir = join(this.updates, sha(`\\\\?\\${realpathSync.native(this.app)}\\${basename(this.exe)}`.toLowerCase()).slice(0, 12));
    reg('add', this.entry, '/v', 'InstallLocation', '/d', this.app, '/f');
    reg('add', this.entry, '/v', 'DisplayVersion', '/d', '0.0.1', '/f');
    this.server = createServer((q, r) => {
      this.hits.push(q.url);
      if (q.url.startsWith('/page')) { r.writeHead(200, { 'Content-Type': 'text/html' }); return r.end(`<title>${decodeURIComponent(q.url.slice(5))}</title>`); }
      const f = this.files[q.url];
      r.writeHead(f ? 200 : 404);
      r.end(f);
    });
    await new Promise((ok) => this.server.listen(0, '127.0.0.1', ok));
    this.at = `http://127.0.0.1:${this.server.address().port}`;
    this.env = { OXIDE_TEST_UPDATE: this.at, OXIDE_TEST_UPDATE_KEY: this.key.pub.toString('base64'), OXIDE_TEST_KEY: `OxideTest\\${basename(this.root)}` };
  }
  /** Puts a release on the server. */
  release({ v = version, setup = good, exe = program, note = {}, by = [this.key], change = (b) => b, sent = setup } = {}) {
    const body = Buffer.from(JSON.stringify({ version: v, size: setup.length, sha256: sha(setup), exe: sha(exe), notes: 'What is new:\n<b>spaces</b>', ...note }));
    const line = by.map((k) => sign('sha256', body, k.secret).toString('base64')).join(' ');
    this.files = { '/latest/download/update.txt': change(Buffer.concat([Buffer.from(`${line}\n`), body])), [`/download/v${v}/Oxide-Setup.exe`]: sent };
  }
  start(o = {}) {
    const { old = true, env = {}, ...rest } = o;
    this.b.pages.clear();
    return this.b.start({ fresh: false, ...rest, env: { ...this.env, ...(old && { OXIDE_TEST_VERSION: '0.0.1' }), ...env } });
  }
  /** Starts it without waiting for its window, which may be that of a version that has to go again. */
  launch({ env = {}, args = [], old = true } = {}) {
    this.b.pages.clear();
    this.b.log = '';
    const p = this.b.proc = spawn(this.exe, [`--data-dir=${this.profile}`, ...args], { env: { ...process.env, ...this.env, ...(old && { OXIDE_TEST_VERSION: '0.0.1' }), ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${this.b.port}` } });
    p.stderr.on('data', (d) => { this.b.log += d; });
    this.b.exited = new Promise((ok) => p.on('exit', ok));
    return p;
  }
  tried() { try { return JSON.parse(readFileSync(join(this.dir, 'tried.json'), 'utf8')); } catch { return null; } }
  /** The browser that is there now, whichever process it is. */
  async meet() { this.b.pages.clear(); await until('the toolbar', async () => { this.b.ui = await this.b.page('oxide://chrome/', 3000); return this.b.ui.eval("document.querySelectorAll('.tab').length>0"); }, 25000); }
  async end() { await this.b.cmd('win.close').catch(() => {}); await until('the end', () => this.b.targets().then(() => false, () => true), 10000); await until('the program to end', () => !this.running().length, 8000); }
  running() {
    const r = spawnSync('tasklist', ['/FI', `IMAGENAME eq ${basename(this.exe)}`, '/FO', 'CSV', '/NH'], { encoding: 'utf8' });
    return [...r.stdout.matchAll(/^"[^"]+","(\d+)"/gm)].map((m) => +m[1]);
  }
  tabs() { return this.b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>t.data.url)"); }
  async has(...urls) { return until('the pages', async () => { const t = await this.tabs(); return urls.every((u) => t.filter((x) => x === u).length === 1); }, 8000).then(() => true, () => false); }
  async page(path) { await this.b.go(`${this.at}/page${path}`, true); await this.has(`${this.at}/page${path}`); }
  async settings() {
    if (!(await this.b.targets()).some((t) => t.url.startsWith('oxide://settings'))) await this.b.cmd('open.settings');
    const p = await this.b.page('oxide://settings');
    await until('settings', () => p.eval("!!document.querySelector('#update .wide')"));
    return p;
  }
  async get() {
    const p = await this.settings();
    return p.eval("new Promise((ok)=>{const f=(e)=>{if(e.data.re===5511){chrome.webview.removeEventListener('message',f);ok(e.data.data)}};chrome.webview.addEventListener('message',f);chrome.webview.postMessage({cmd:'settings.get',id:5511,args:{}})})");
  }
  async asked() {
    const p = await this.settings();
    await p.eval("chrome.webview.postMessage({cmd:'update.check',args:{}})");
    await sleep(50);
    return until('the answer', async () => { const u = (await this.get()).update; return !u.busy && u; }, 15000);
  }
  now() { return sha(readFileSync(this.exe)); }
  left() { return existsSync(this.dir) ? readdirSync(this.dir) : []; }
  listed() { return / DisplayVersion +REG_SZ +(\S+)/.exec(reg('query', this.entry).stdout)?.[1]; }
  close() {
    for (const pid of this.running()) try { process.kill(pid); } catch { /* gone */ }
    this.server?.closeAllConnections();
    this.server?.close();
    reg('delete', `HKCU\\Software\\OxideTest\\${basename(this.root)}`, '/f');
  }
}
const newHere = () => version;
/** The same program, but its file tells it from the old one. */
const longer = Buffer.concat([program, Buffer.from('the next one')]);
/** The same program, but it does not find its own toolbar and never comes up. */
const mute = Buffer.from(program.toString('latin1').replaceAll('oxide://chrome/', 'oxide://nobody/'), 'latin1');
/** For a helper: waits until the new file is in the place of the old one. */
const lengthOf = (c) => `while((Get-Item '${c.exe}' -ErrorAction SilentlyContinue).Length -ne ${longer.length}){ Start-Sleep -m 5 }`;
/** Enough for the engine to begin, too short for a window. */
const BRIEF = '350';

const CASES = {
  async 'comes with the next start'(c) {
    // Everybody may start programs in this folder, and so it has to stay.
    spawnSync('icacls', [c.app, '/grant', '*S-1-1-0:(OI)(CI)RX']);
    writeFileSync(join(c.app, 'beside.txt'), '');
    const rights = (name) => spawnSync('icacls', [join(c.app, name)], { encoding: 'utf8' }).stdout.replace(join(c.app, name), '').replace(/\s+/g, ' ');
    c.release();
    await c.start();
    await c.page('/one');
    await until('the button', () => c.b.ui.eval("!document.querySelector('#renew').hidden"), 15000);
    c.check('it is found and fetched without being asked', c.left().includes('ready') && (await c.b.ui.eval("document.querySelector('#renew').title")).includes('new version of Oxide'), c.left());
    const p = await c.settings();
    const text = await p.eval("document.querySelector('#update').innerText");
    c.check('Settings has it, with its notes as plain text', text.includes(`Oxide ${newHere()} is ready`) && text.includes('<b>spaces</b>'), text);
    c.check('nothing has changed so far', c.listed() === '0.0.1' && readFileSync(join(c.app, 'Uninstall.exe'), 'utf8') === 'the old remover', c.listed());
    await c.end();
    writeFileSync(join(c.app, 'oxide-new.tmp'), 'half a program, from when the power went');
    const odd = `${c.at}/page/"two" --data-dir=C:\\x --private`;
    await c.start({ args: ['--open', odd] });
    const code = await Promise.race([c.b.exited, sleep(8000, 'still there')]);
    c.check('the old version hands over and ends', code === 0, code);
    await c.meet();
    const d = await c.get();
    c.check('the new one is there', d.version === newHere() && !d.update.version, [d.version, d.update]);
    const t = await until('both pages', async () => { const t = await c.tabs(); return t.some((u) => u.includes('two')) && t; }, 5000).catch(() => c.tabs());
    c.check('with the tabs from before and the address it was started with', t.filter((u) => u.endsWith('/page/one')).length === 1 && t.filter((u) => u.includes('two') && u.includes('--private')).length === 1, t);
    await until('it to tidy up', () => !existsSync(c.updates), 9000).catch(() => {});
    c.check('nothing is left over', !existsSync(c.updates) && !readdirSync(c.app).some((f) => /tmp|aside/.test(f)), [c.left(), readdirSync(c.app)]);
    c.check('the remover is new as well, and the list of apps knows', readFileSync(join(c.app, 'Uninstall.exe')).equals(remover) && existsSync(join(c.app, 'Licenses.txt')) && c.listed() === newHere(), c.listed());
    c.check('the same people may use it as before', rights(basename(c.exe)) === rights('beside.txt') && rights('Uninstall.exe') === rights('beside.txt') && /S-1-1-0|Everyone|RX/.test(rights('beside.txt')), [rights(basename(c.exe)), rights('beside.txt')]);
    await until('the others to end', () => c.running().length === 1, 5000).catch(() => {});
    c.check('there is one Oxide', c.running().length === 1, c.running());
    const u = await c.asked();
    c.check('and it is content', u.state === 'current', u);
    await c.end();
  },

  async 'comes with a restart'(c) {
    // Two more copies of Oxide use this profile. One has not finished its own update, the other is gone.
    const lay = (name, exe) => { mkdirSync(join(c.updates, name), { recursive: true }); for (const [f, t] of [['copy.txt', exe], ['before.exe', 'the one before'], ['tried.json', JSON.stringify({ version: newHere(), why: '' })]]) writeFileSync(join(c.updates, name, f), t); };
    mkdirSync(join(c.root, 'elsewhere'));
    lay('aaaaaaaaaaaa', join(c.root, 'elsewhere', 'Oxide.exe'));
    lay('bbbbbbbbbbbb', join(c.root, 'nowhere', 'Oxide.exe'));
    c.release();
    await c.start();
    await c.page('/one');
    await c.asked();
    await until('the button', () => c.b.ui.eval("!document.querySelector('#renew').hidden"));
    await c.b.ui.eval("document.querySelector('#renew').click()");
    // Another program opens a link in the middle of it.
    await sleep(500);
    const first = c.b.exited;
    const p = c.launch({ args: ['--open', `${c.at}/page/late`] });
    await Promise.race([first, sleep(12000)]);
    await sleep(300);
    await c.meet();
    c.check('the tabs come back in the new version, and a link that came meanwhile is open', await c.has(`${c.at}/page/one`, `${c.at}/page/late`), await c.tabs());
    const d = await c.get();
    c.check('it is the new version', d.version === newHere() && d.update.state !== 'ready', d.update);
    await until('the other to end', () => p.exitCode !== null, 8000).catch(() => {});
    await until('the others to end', () => c.running().length === 1, 5000).catch(() => {});
    c.check('there is one Oxide', c.running().length === 1, c.running());
    await until('it to tidy up', () => !existsSync(c.dir), 9000).catch(() => {});
    c.check('nothing is left over', !existsSync(c.dir), c.left());
    await until('the other as well', () => !existsSync(join(c.updates, 'bbbbbbbbbbbb')), 3000).catch(() => {});
    c.check('what another copy needs to go back is still there, that of one that is gone is not', readdirSync(c.updates).join() === 'aaaaaaaaaaaa' && existsSync(join(c.updates, 'aaaaaaaaaaaa', 'before.exe')), readdirSync(c.updates));
    await c.end();
  },

  async 'refuses what is wrong'(c) {
    writeSettings(c, { updates: false });
    await c.start();
    const flip = (at) => (b) => { const x = Buffer.from(b); x[at < 0 ? x.length + at : at] ^= 1; return x; };
    const wrong = {
      'a note signed by someone else': [{ by: [pair()] }, /not signed/],
      'a note without a signature': [{ by: [] }, /not signed/],
      'a changed note': [{ change: flip(-3) }, /not signed/],
      'a changed setup file': [{ sent: flip(1000)(good) }, /damaged/],
      'one that was cut off': [{ sent: good.subarray(0, good.length - 9) }, /damaged/],
      'one that is longer than it should be': [{ sent: Buffer.concat([good, Buffer.from('x')]) }, /Download failed|damaged/],
      'another program in it than was announced': [{ note: { exe: sha('x') } }, /not the one that was announced/],
      'a setup file that is none': [{ setup: Buffer.from('hello') }, /cannot be read/],
      'a version that is no number': [{ v: '99.0-beta' }, /not signed/],
      'no setup file at all': [{ v: '9.9.9', note: { version: '9.9.8' } }, /No release|404/],
    };
    for (const [what, [how, why]] of Object.entries(wrong)) {
      c.release(how);
      const u = await c.asked();
      c.check(`${what} is refused, and Settings says why`, u.state === 'error' && why.test(u.text) && !c.left().includes('ready'), [u, c.left()]);
    }
    for (const v of ['0.0.1', '0.0.0']) { c.release({ v }); const u = await c.asked(); c.check(`version ${v} is not taken for a new one`, u.state === 'current' && !c.left().includes('ready'), u); }
    c.release({ by: [pair(), c.key] });
    let u = await c.asked();
    c.check('of two signatures one is enough', u.state === 'ready' && c.left().includes('ready'), u);
    const p = await c.settings();
    await p.eval("chrome.webview.postMessage({cmd:'settings.set',args:{updates:true}})");
    await sleep(200);
    await p.eval("chrome.webview.postMessage({cmd:'settings.set',args:{updates:false}})");
    await until('it to be dropped', () => !c.left().includes('ready'), 3000).catch(() => {});
    c.check('turning updates off drops the one that waits', !c.left().includes('ready') && (await c.get()).update.state === '', c.left());
    u = await c.asked();
    c.check('asking still works', u.state === 'ready', u);
    // A newer one that arrives damaged does not cost the one that waits.
    c.release({ v: '9.9.9', sent: good.subarray(0, 5000) });
    u = await c.asked();
    c.check('one that waits stays while a newer one fails to arrive', u.state === 'ready' && u.version === newHere() && c.left().includes('ready'), [u, c.left()]);
    c.release({ v: '0.0.1' });
    u = await c.asked();
    c.check('one that waits is dropped when it has been taken back', u.state === 'current' && !c.left().includes('ready'), [u, c.left()]);
    c.release();
    await c.asked();
    await c.end();
    // Changed between the download and the start.
    writeFileSync(join(c.dir, 'Oxide.exe'), flip(5000)(program));
    const was = c.now();
    c.hits.length = 0;
    await c.start();
    c.check('a program that was changed on the disk is not put in place', c.now() === was && c.b.proc.exitCode === null, c.left());
    await sleep(6500);
    u = (await c.get()).update;
    c.check('and Settings says why', u.state === 'failed' && /removed or changed/.test(u.text) && !c.left().includes('ready'), [u, c.left()]);
    c.check('with updates off nobody is asked', !c.hits.some((h) => h.includes('update.txt')), c.hits);
    await c.end();
    rmSync(c.updates, { recursive: true, force: true });
    writeFileSync(c.updates, 'a file in the way');
    c.release();
    await c.start();
    u = await c.asked();
    c.check('a file in place of the folder is no disaster', u.state === 'error' && /could not be saved/.test(u.text), u);
    await c.end();
    rmSync(c.updates);
    c.hits.length = 0;
    await c.start({ env: { OXIDE_TEST_UPDATE: 'https://example.com' } });
    await c.b.cmd('open.settings');
    const far = await c.b.page('oxide://settings');
    await until('it', () => far.eval("!!document.querySelector('#about')"));
    await far.eval("chrome.webview.postMessage({cmd:'update.check',args:{}})");
    await sleep(1500);
    // A program without a key has no such section at all. One with a key says why this copy is left out.
    const words = await far.eval("document.querySelector('#update')?.innerText ?? null");
    c.check('tests cannot be sent elsewhere, and a copy with a folder of its own says that it stays as it is', !c.left().length && (words === null || /do not update themselves/.test(words) && !/Check now|Looking/.test(words)), [c.left(), words]);
    await c.end();
  },

  'goes back from a broken file': (c) => goesBack(c, Buffer.alloc(200000), {}, /did not start it/),
  'goes back from one that ends at once': (c) => goesBack(c, readFileSync(join(process.env.SystemRoot, 'System32', 'ping.exe')), {}, /ended right after/),
  'goes back from one that takes too long': (c) => goesBack(c, program, { OXIDE_TEST_PATIENCE: '150' }, /did not come up/),
  // As a virus scanner would do it.
  'goes back when the new file disappears': (c) => goesBack(c, longer, { OXIDE_TEST_PATIENCE: BRIEF }, /did not come up|did not start it/, async () => {
    const got = await c.thief;
    if (got !== 'taken') throw new Error(`the file was not taken away: ${got}`);
  }, async () => {
    const h = helper(`'go'; ${lengthOf(c)}; Move-Item '${c.exe}' '${join(c.root, 'taken')}' -ErrorAction Stop; 'taken'`);
    c.thief = (await h.ready, h.line);
  }),
  // The engine ends a little later than its first page begins, when the version on trial would have saved its tabs.
  'goes back when its engine ends at once': (c) => goesBack(c, mute, { OXIDE_TEST_PATIENCE: '15000' }, /ended right after/, async () => {
    await until('its page', async () => (await c.b.targets()).some((t) => t.url === `${c.at}/page/two`), 10000);
    await sleep(2500);
    await c.b.killEngine();
  }),
  async 'goes back later if the file is held'(c) {
    c.release({ setup: pack(longer), exe: longer });
    await c.start();
    await c.page('/one');
    await c.asked();
    await c.end();
    const was = c.now();
    const hold = helper(`'go'; ${lengthOf(c)}; $f=[IO.File]::Open('${c.exe}','Open','Read','Read'); 'held'; [void][Console]::In.ReadLine(); $f.Close()`);
    await hold.ready;
    c.launch({ env: { OXIDE_TEST_PATIENCE: BRIEF } });
    c.check('another program holds the file', (await hold.line) === 'held');
    await c.meet();
    c.check('the old version is there anyway', c.b.proc.exitCode === null && c.now() === sha(longer) && await c.has(`${c.at}/page/one`), await c.tabs());
    let u = await c.asked();
    c.check('and leaves everything as it is', u.state === 'error' && /still finishing/.test(u.text) && c.left().includes('before.exe') && c.tried()?.why === '', [u, c.left(), c.tried()]);
    hold.proc.stdin.end('\n');
    await until('the way back', () => c.now() === was, 15000).catch(() => {});
    c.check('its file is back as soon as that is possible', c.now() === was);
    u = await until('the reason', async () => { const u = (await c.get()).update; return u.state === 'failed' && u; }, 3000).catch(() => null);
    c.check('and Settings says what happened', /did not come up/.test(u?.text), u);
    await c.end();
    await c.start();
    c.check('it is not tried again', c.b.proc.exitCode === null && c.now() === was && !c.left().includes('before.exe'), c.left());
    await c.end();
  },
  // While it is on trial, another program opens a link.
  'goes back when its toolbar stays empty': (c) => goesBack(c, mute, { OXIDE_TEST_PATIENCE: '9000' }, /did not come up/, async () => {
    await until('its page', async () => (await c.b.targets()).some((t) => t.url === `${c.at}/page/two`), 10000);
    c.also = `${c.at}/page/late`;
    const t0 = Date.now();
    const p = spawn(c.exe, [`--data-dir=${c.profile}`, '--open', c.also], { env: { ...process.env, ...c.env, OXIDE_TEST_VERSION: '0.0.1' } });
    const code = await Promise.race([new Promise((ok) => p.on('exit', ok)), sleep(9000, 'still there')]);
    c.lines.push(`     link handed over in ${Date.now() - t0} ms`);
    c.check('the version on trial takes a link from another program', code === 0 && (await until('it', async () => (await c.b.targets()).some((t) => t.url === c.also), 2000).catch(() => false)), code);
  }),
  /** Nobody waits for minutes in front of an empty window. */
  async 'goes back when its empty window is closed'(c) {
    c.release({ setup: pack(mute), exe: mute });
    await c.start();
    await c.page('/one');
    await c.asked();
    await c.end();
    const was = c.now();
    const shut = async (first) => {
      const pid = await until('its window', () => c.running().find((x) => x !== first), 10000);
      await until('it to close', () => { spawnSync('taskkill', ['/PID', String(pid)]); return !c.running().includes(pid); }, 7000);
    };
    let p = c.launch();
    await shut(p.pid);
    await until('the end', () => !c.running().length, 5000);
    c.check('closed at once, it gets a second chance', c.now() === sha(mute) && c.left().includes('before.exe') && c.tried()?.why === '', [c.left(), c.tried()]);
    p = c.launch({ old: false });
    await shut(p.pid);
    const said = await until('the reason', () => c.tried()?.why, 3000).catch(() => null);
    c.check('closed again, it has to go, and it is noted why', /stayed empty and was closed/.test(said), said);
    await c.meet();
    c.check('and the old version is back with its tabs', c.now() === was && c.running().length === 1 && await c.has(`${c.at}/page/one`), [c.running(), await c.tabs()]);
    await c.end();
  },

  async 'finishes when the old one is ended'(c) {
    c.release();
    await c.start();
    await c.page('/one');
    await c.asked();
    await c.end();
    const p = c.launch();
    await until('the new one to begin', () => c.running().length === 2, 10000);
    p.kill();
    await c.meet();
    c.check('the new version goes on by itself', await c.has(`${c.at}/page/one`) && (await c.get()).version === newHere(), await c.tabs());
    await until('it to tidy up', () => !existsSync(c.dir), 9000).catch(() => {});
    c.check('and tidies up', !existsSync(c.dir) && c.listed() === newHere(), [c.left(), c.listed()]);
    await c.end();

    // The computer was switched off right after the swap.
    // A file may have something behind the program. That tells the two apart.
    const other = Buffer.concat([program, Buffer.from('the one before')]);
    const lay = () => { mkdirSync(c.dir, { recursive: true }); writeFileSync(join(c.dir, 'before.exe'), other); writeFileSync(join(c.dir, 'tried.json'), JSON.stringify({ version: newHere(), why: '' })); };
    lay();
    await c.start({ old: false });
    c.check('after a power cut the new version is watched as well', (await Promise.race([c.b.exited, sleep(8000, 'no')])) === 0 && c.running().length === 1, c.running());
    await c.meet();
    await until('it to tidy up', () => !existsSync(c.dir), 9000).catch(() => {});
    c.check('and that is the end of it', !existsSync(c.dir), c.left());
    await c.end();
    lay();
    await c.start({ old: false, env: { OXIDE_TEST_PATIENCE: '1' } });
    await Promise.race([c.b.exited, sleep(8000)]);
    await c.meet();
    c.check('if it does not come up then, the one before it is started', c.now() === sha(other) && await c.has(`${c.at}/page/one`) && c.running().length === 1, [c.now() === sha(other), await c.tabs(), c.running()]);
    await c.end();
  },

  async 'does not go round in circles'(c) {
    c.release({ v: '9.9.9' });
    await c.start();
    let u = await c.asked();
    c.check('a note that promises more than the program is', u.state === 'ready' && u.version === '9.9.9', u);
    await c.end();
    await c.start();
    await Promise.race([c.b.exited, sleep(8000)]);
    await c.meet();
    c.check('is followed once', (await c.get()).version === newHere());
    await sleep(1500);
    await c.end();
    await c.start({ old: false });
    await sleep(6500);
    c.check('and not again', c.b.proc.exitCode === null && !c.left().includes('ready') && !c.left().includes('before.exe'), c.left());
    u = (await c.get()).update;
    c.check('the version is marked', u.state === 'failed' && u.version === '9.9.9', u);
    await c.end();
  },
};

function writeSettings(c, more) {
  mkdirSync(c.profile, { recursive: true });
  writeFileSync(join(c.profile, 'settings.json'), JSON.stringify({ motion: 'off', ...more }));
}

/** Runs a small PowerShell script beside the browser. `ready` is its first line, "go", and `line` the next one. */
function helper(script) {
  const proc = spawn('powershell', ['-NoProfile', '-Command', script]);
  const lines = [], waits = [];
  let rest = '';
  const give = (l) => (waits.length ? waits.shift()(l) : lines.push(l));
  proc.stdout.on('data', (d) => { const all = (rest + d).split(/\r?\n/); rest = all.pop(); all.forEach(give); });
  proc.stderr.on('data', (d) => { rest += d; });
  proc.on('exit', () => { for (let i = 0; i < 2; i++) give(`it ended ${rest}`); });
  const next = () => (lines.length ? Promise.resolve(lines.shift()) : new Promise((ok) => waits.push(ok)));
  const ready = next();
  return { proc, ready, line: next() };
}

/** A new version that does not work: the old one has to come back with everything. */
async function goesBack(c, exe, env, why, meanwhile = async () => {}, before = async () => {}) {
  c.release({ setup: pack(exe), exe });
  await c.start();
  await c.page('/one');
  let u = await c.asked();
  c.check('it is fetched', u.state === 'ready', u);
  await c.end();
  const was = c.now();
  await before();
  c.launch({ env, args: ['--open', `${c.at}/page/two`] });
  await meanwhile();
  await until('it to give up', () => c.tried()?.why && !existsSync(join(c.dir, 'before.exe')), 20000);
  await sleep(300);
  await c.meet();
  c.check('the old version comes up instead, with its tabs and the address', await c.has(`${c.at}/page/one`, `${c.at}/page/two`, ...(c.also ? [c.also] : [])), await c.tabs());
  c.check('it is the same process', c.b.proc.exitCode === null && c.running().length === 1, [c.b.proc.exitCode, c.running()]);
  c.check('its file is back in its place', c.now() === was, statSync(c.exe).size);
  u = await until('the reason', async () => { const u = (await c.get()).update; return u.state === 'failed' && u; }, 6000).catch(async () => (await c.get()).update);
  c.check('Settings says what happened', u.state === 'failed' && why.test(u.text), u);
  await sleep(4500); // the first look of its own
  c.check('it is not fetched again', !c.left().includes('ready') && !c.left().includes('before.exe'), c.left());
  await c.end();
  await c.start();
  await sleep(300);
  c.check('nor tried again at the next start', c.b.proc.exitCode === null && c.now() === was);
  c.release();
  u = await c.asked();
  c.check('"Try again" gives it another chance', u.state === 'ready', u);
  await c.end();
  await c.start();
  await Promise.race([c.b.exited, sleep(8000)]);
  await c.meet();
  c.check('and then it works', (await c.get()).version === newHere() && await c.has(`${c.at}/page/one`), await c.tabs());
  await c.end();
}

const wanted = Object.entries(CASES).filter(([n]) => n.includes(only));
let bad = 0, port = +(process.env.OXIDE_TEST_PORT || 9700); // another one for each of several runs at once
const one = async ([name, body]) => {
  const c = new Case(name, port += 10);
  const t = Date.now();
  try { await c.open(); writeSettings(c, {}); await body(c); } catch (e) { c.bad++; c.lines.push(`FAIL stopped early: ${e.stack}`); }
  if (c.b.log?.trim()) c.lines.push(`     log: ${c.b.log.trim()}`);
  c.close();
  bad += c.bad;
  console.log(`\n== ${name} (${((Date.now() - t) / 1000).toFixed(1)} s)\n${c.lines.join('\n')}`);
};
await Promise.all([1, 2, 3, 4, 5].map(async () => { while (wanted.length) await one(wanted.shift()); }));
await sleep(500);
rmSync(base, { recursive: true, force: true, maxRetries: 20, retryDelay: 200 });
console.log(bad ? `\n${bad} failed` : `\nall passed, version ${version}`);
process.exit(bad ? 1 : 0);

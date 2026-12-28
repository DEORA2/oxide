// The installer from start to end, in a folder and a registry key of its own: node tests/setup.mjs "<Oxide Setup.exe>"
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmdirSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';

const setup = resolve(process.argv[2]);
const root = mkdtempSync(join(process.env.OXIDE_TEST_DIR || tmpdir(), 'oxide-setup-'));
const key = `HKCU\\Software\\OxideTest\\${basename(root)}`;
const entry = `${key}\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Oxide`;
const [app, profile] = [join(root, 'Programs', 'Oxide'), join(root, 'OxideBrowser')];
const [exe, remover] = [join(app, 'Oxide.exe'), join(app, 'Uninstall.exe')];
const links = [join(root, 'Start', 'Oxide.lnk'), join(root, 'Desktop', 'Oxide.lnk')];
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const run = (file, ...args) => { const r = spawnSync(file, ['--quiet', `--test-root=${root}`, '--test-engine=http://127.0.0.1:9/x', ...args], { encoding: 'utf8', timeout: 30000 }); return { code: r.status, said: `${r.stderr}`.trim() }; };
// Without the engine. The engine's own switch for another folder is pointed at one that does not exist.
const engine = join(root, 'engine');
const bare = (address, ...args) => new Promise((ok) => {
  const p = spawn(setup, ['--quiet', `--test-root=${root}`, `--test-engine=${address}`, ...args], { env: { ...process.env, WEBVIEW2_BROWSER_EXECUTABLE_FOLDER: engine } });
  let said = '';
  p.stderr.on('data', (d) => { said += d; });
  const late = setTimeout(() => p.kill(), 40000);
  p.on('exit', (code) => { clearTimeout(late); ok({ code, said: said.trim() }); });
});
/** The last file that fits: `*` stands for one folder of any name. */
const newest = (...parts) => parts.reduce((at, p) => at.flatMap((a) => (p !== '*' ? [join(a, p)] : readdirSync(a).sort((x, y) => x.localeCompare(y, 'en', { numeric: true })).map((n) => join(a, n)))).filter(existsSync), ['C:\\Program Files (x86)']).pop();
const leftovers = () => readdirSync(tmpdir()).filter((n) => n.startsWith('oxide-engine-')).length;
const listed = () => { const r = spawnSync('reg', ['query', entry], { encoding: 'utf8' }); return r.status ? null : Object.fromEntries([...r.stdout.matchAll(/^ {4}(\S+) +REG_\w+ +(.*?)\r?$/gm)].map((m) => [m[1], m[2]])); };
let bad = 0;
const check = (what, ok, got) => { if (!ok) bad++; console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : `\n       got ${JSON.stringify(got)}`}`); };

try {
  const runtime = newest('Microsoft', 'EdgeWebView', 'Application', '*', 'msedgewebview2.exe');
  const signed = newest('Windows Kits', '10', 'bin', '*', 'x64', 'uuidgen.exe'); // Microsoft's, and does nothing here
  if (!runtime || !signed) throw new Error('This test needs WebView2 and the Windows SDK, both in Program Files (x86)');
  for (const d of ['Start', 'Desktop']) mkdirSync(join(root, d));
  const all = readFileSync(setup);

  // ---- files that did not arrive whole
  const cut = join(root, 'cut.exe');
  writeFileSync(cut, all.subarray(0, all.length * 0.7));
  const short = run(cut);
  check('a setup file that was cut off says so and does nothing', short.code === 1 && /not complete/.test(short.said) && !existsSync(app), short);
  const hurt = join(root, 'hurt.exe');
  const copy = Buffer.from(all);
  for (let i = 0; i < 64; i++) copy[Math.floor(all.length * 0.6) + i] ^= 0x55;
  writeFileSync(hurt, copy);
  const broken = run(hurt);
  check('a damaged one as well, and leaves nothing behind', broken.code === 1 && /damaged|not complete/.test(broken.said) && !(existsSync(app) && readdirSync(app).length) && !listed(), [broken, existsSync(app) && readdirSync(app)]);

  // ---- installing
  const first = run(setup);
  check('it installs without a question', first.code === 0 && existsSync(exe) && existsSync(remover) && links.every(existsSync), [first, existsSync(app) && readdirSync(app)]);
  check('nothing unfinished stays', readdirSync(app).sort().join() === 'Licenses.txt,Oxide.exe,Uninstall.exe', readdirSync(app));
  check('the licenses are there', /EasyList/.test(readFileSync(join(app, 'Licenses.txt'), 'utf8')) && statSync(join(app, 'Licenses.txt')).size > 50000);
  const list = listed();
  check("it is in Windows' list of apps", list?.DisplayName === 'Oxide' && /^\d+\.\d+\.\d+$/.test(list.DisplayVersion) && list.UninstallString === `"${remover}"` && list.InstallLocation === app, list);
  const to = execFileSync('powershell', ['-NoProfile', '-Command', `(New-Object -ComObject WScript.Shell).CreateShortcut('${links[0]}').TargetPath`], { encoding: 'utf8' }).trim();
  check('the shortcut leads to it', to.toLowerCase() === exe.toLowerCase(), to);
  const twice = run(hurt);
  check('a damaged file does not harm what is installed', twice.code === 1 && statSync(exe).size > 1e6 && readdirSync(app).length === 3 && listed()?.DisplayName === 'Oxide', [twice, readdirSync(app)]);

  // ---- a PC without Microsoft's engine
  const [hits, before] = [[], leftovers()];
  const server = createServer((q, r) => {
    hits.push(q.url);
    if (q.url === '/gone') { r.writeHead(404); return r.end('no'); }
    const file = readFileSync(signed);
    if (q.url === '/changed') file[Math.floor(file.length / 2)] ^= 1;
    if (q.url === '/works' && !existsSync(engine)) symlinkSync(join(runtime, '..'), engine, 'junction'); // as if the installer had put it there
    r.end(q.url === '/other' ? all : file);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const at = `http://127.0.0.1:${server.address().port}`;
  const offline = await bare('http://127.0.0.1:9/x');
  check('without the engine and the internet it is installed and says what is missing', offline.code === 1 && /Oxide is installed, but .*could not reach Microsoft/.test(offline.said) && existsSync(exe) && !!listed(), offline);
  const gone = await bare(`${at}/gone`);
  check('a server that does not have the file is reported', gone.code === 1 && /answered with error 404/.test(gone.said), gone);
  const [other, changed] = [await bare(`${at}/other`), await bare(`${at}/changed`)];
  check("a file that is not Microsoft's, or was changed, is never opened", [other, changed].every((r) => r.code === 1 && /not Microsoft's installer/.test(r.said)), [other, changed]);
  const idle = await bare(`${at}/idle`);
  check("if Microsoft's installer does nothing, it says so", idle.code === 1 && /ended without installing it \(code 0x1\)/.test(idle.said), idle);
  const works = await bare(`${at}/works`);
  check('if it brings the engine, all is well', works.code === 0 && !works.said && existsSync(engine), works);
  hits.length = 0;
  const has = await bare(`${at}/works`);
  check('where the engine is, nothing is fetched', has.code === 0 && !hits.length, [has, hits]);
  check('nothing of it stays behind', leftovers() === before, [leftovers(), before]);
  if (existsSync(engine)) rmdirSync(engine); // the link, not what it leads to
  server.close();

  // ---- while it runs
  const p = spawn(exe, [`--data-dir=${profile}`], { stdio: 'ignore' });
  for (let i = 0; i < 60 && !existsSync(join(profile, 'browser.db')); i++) await sleep(100);
  await sleep(2500);
  check('the installed program starts', p.exitCode === null && existsSync(join(profile, 'browser.db')), p.exitCode);
  const during = [run(setup), run(remover)];
  check('it is neither replaced nor removed while it is open', during.every((r) => r.code === 1 && /is open/.test(r.said)) && existsSync(exe) && !!listed(), during);
  const ended = new Promise((ok) => p.on('exit', ok));
  spawnSync('taskkill', ['/PID', String(p.pid)]); // asks it to close, as its X would
  const code = await Promise.race([ended, sleep(8000).then(() => 'still there')]);
  check('it closes when asked', code === 0, code);
  if (code === 'still there') p.kill();
  await sleep(1500);

  // ---- shortcuts that Windows or the user will not have
  const own = (to) => execFileSync('powershell', ['-NoProfile', '-Command', `$l = (New-Object -ComObject WScript.Shell).CreateShortcut('${links[1]}'); $l.TargetPath = '${to}'; $l.Save()`]);
  const leads = () => execFileSync('powershell', ['-NoProfile', '-Command', `(New-Object -ComObject WScript.Shell).CreateShortcut('${links[1]}').TargetPath`], { encoding: 'utf8' }).trim();
  own('C:\\Windows\\notepad.exe');
  const kept = run(setup);
  check('a shortcut of the same name that leads elsewhere is left alone', kept.code === 0 && /another one named Oxide/.test(kept.said) && /notepad/i.test(leads()), [kept, leads()]);
  rmSync(links[1]);
  rmSync(join(root, 'Desktop'), { recursive: true });
  writeFileSync(join(root, 'Desktop'), 'no folder'); // nothing can be put there
  spawnSync('reg', ['delete', entry, '/f']); // this test's own key
  const without = run(setup);
  check('without a desktop shortcut it is installed all the same, and listed', without.code === 0 && /desktop got no shortcut/.test(without.said) && listed()?.DisplayName === 'Oxide', [without, listed()]);
  rmSync(join(root, 'Desktop'));
  mkdirSync(join(root, 'Desktop'));

  // ---- a newer version over it, then away
  const again = run(setup, '--no-desktop');
  check('installing over it keeps the profile and brings no unwanted shortcut', again.code === 0 && existsSync(join(profile, 'browser.db')) && !existsSync(links[1]) && existsSync(links[0]), again);
  writeFileSync(join(app, 'mine.txt'), 'my own');
  const away = run(remover);
  check('removing takes the program, its shortcuts and its entry', away.code === 0 && !existsSync(exe) && !existsSync(remover) && !links.some(existsSync) && !listed(), [away, readdirSync(app)]);
  check('but not the profile, nor a file of your own', existsSync(join(profile, 'browser.db')) && existsSync(join(app, 'mine.txt')));
  rmSync(join(app, 'mine.txt'));
  run(setup);
  const wiped = run(remover, '--delete-data');
  check('the profile goes too if that is wanted', wiped.code === 0 && !existsSync(profile) && !existsSync(app), [wiped, existsSync(profile), existsSync(app)]);
} finally {
  spawnSync('reg', ['delete', key, '/f']); // this test's own key
  try { rmdirSync(engine); } catch { /* the link is not there */ }
  await sleep(300);
  rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
console.log(bad ? `${bad} failed` : 'all passed');
process.exit(bad ? 1 : 0);

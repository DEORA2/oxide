// node tests/e2e/run.mjs <oxide-browser.exe> [suite …]   Suites run side by side, each with its own browser and profile.
import { spawn } from 'node:child_process';
import { readdirSync } from 'node:fs';
const here = new URL('.', import.meta.url);
const [exe, ...only] = process.argv.slice(2);
const all = readdirSync(here).filter((f) => f.endsWith('.suite.mjs')).map((f) => f.replace('.suite.mjs', ''));
const ALONE = ['carry', 'data', 'extensions', 'look', 'menus', 'motion', 'opening', 'signins', 'spacedata', 'spaceexts', 'spacegone', 'spaces', 'spacesmore', 'store', 'tools', 'video']; // menus and pop-ups close when another window takes the focus, tabs are dropped on the window that is on top, and two of them measure timing
const run = (name) => new Promise((done) => {
  const t = Date.now();
  let out = '';
  const p = spawn(process.execPath, [`${here.pathname.slice(1)}${name}.suite.mjs`, exe]);
  p.stdout.on('data', (d) => { out += d; });
  p.stderr.on('data', (d) => { out += d; });
  p.on('exit', (code) => { console.log(`\n== ${name} (${((Date.now() - t) / 1000).toFixed(1)} s)\n${out.trim()}`); done(code); });
});
const names = only.length ? only : all;
const codes = [];
const beside = names.filter((n) => !ALONE.includes(n));
await Promise.all([1, 2].map(async () => { while (beside.length) codes.push(await run(beside.shift())); })); // more at once, and dragging gets too slow
for (const n of names.filter((n) => ALONE.includes(n))) codes.push(await run(n));
const bad = codes.filter(Boolean).length;
console.log(bad ? `\n${bad} suite(s) failed` : '\nall suites passed');
process.exit(bad ? 1 : 0);

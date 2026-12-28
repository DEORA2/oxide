// What the suites for tab groups, the strip at the side and split view share.
import { execFileSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { sleep, until } from './browser.mjs';

export async function deck(b, s, check, settings) {
  // The real window, for looking at while working on it: OXIDE_SHOTS=<script that draws a process' windows>.
  const { OXIDE_SHOTS } = process.env;
  const look = async (name) => {
    if (!OXIDE_SHOTS) return;
    await sleep(500);
    mkdirSync(`${process.env.OXIDE_TEST_DIR}/shots`, { recursive: true });
    execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', OXIDE_SHOTS, String(b.proc.pid), `${process.env.OXIDE_TEST_DIR}/shots/deck-${name}`]);
  };
  await b.start({ settings });
  const all = () => b.ui.eval("[...document.querySelectorAll('.tab')].map(t=>t.data)");
  const state = () => all().then((l) => l.map((t) => `${t.title[0]}${t.group ? '*' : ''}`).join(' '));
  const active = () => b.ui.eval("document.querySelector('.tab.on')?.data");
  const groups = () => b.ui.eval("[...document.querySelectorAll('.group')].filter(g=>!g.inert).map(g=>({...g.data,text:g.innerText}))");
  const shown = () => b.ui.eval("[...document.querySelectorAll('.tab:not(.away)')].map(t=>t.data.title[0]).join('')");
  const is = (what, f, want, ms = 3000) => until(what, async () => (await f()) === want, ms).then(() => check(what, true), async () => check(what, false, [await f(), want]));
  const center = (sel) => b.ui.eval(`(()=>{const r=(${sel}).getBoundingClientRect();return[r.x+r.width/2,r.y+r.height/2,r.width,r.height]})()`);
  const mouse = (type, x, y) => b.ui.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
  const drag = async (from, to) => {
    await mouse('mousePressed', ...from.slice(0, 2));
    for (let i = 1; i <= 14; i++) { await mouse('mouseMoved', from[0] + ((to[0] - from[0]) * i) / 14, from[1] + ((to[1] - from[1]) * i) / 14); await sleep(30); }
    await mouse('mouseReleased', to[0], to[1]);
    await sleep(300);
  };
  const tab = (l) => `[...document.querySelectorAll('.tab')].find(t=>t.data.title[0]==='${l}')`;
  const id = async (l) => (await all()).find((t) => t.title[0] === l).id;

  // Five pages, A to E.
  const root = s.root.replace('127.0.0.1', 'deck.oxide-site.test');
  await b.go(`${root}/deck?A`);
  for (const l of 'BCDE') await b.go(`${root}/deck?${l}`, true);
  await is('five tabs', () => all().then((t) => t.map((x) => x.title[0]).join('')), 'ABCDE');

  return { look, all, state, active, groups, shown, is, center, mouse, drag, tab, id, root };
}

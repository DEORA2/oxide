// node tests/pages/run.mjs [volume|notices|extract|reader …]   Tries the page scripts of ui/ in one headless Edge, on pages of our own.
import { start } from './edge.mjs';

const ALL = ['volume', 'notices', 'extract', 'reader'];
const names = process.argv.slice(2).filter((n) => ALL.includes(n));
const began = Date.now();
const edge = await start();
let failed = 0;
try {
  const tabs = await Promise.all([1, 2, 3, 4].map(() => edge.tab()));
  for (const name of names.length ? names : ALL) {
    const t = Date.now();
    const [count, bad, note = ''] = await (await import(`./${name}.cases.mjs`)).run(edge, tabs);
    failed += bad.length;
    console.log(`${name}: ${count - bad.length} of ${count} passed (${((Date.now() - t) / 1000).toFixed(1)} s)${note && `, ${note}`}${bad.map((b) => `\n  FAILED ${b}`).join('')}`);
  }
} finally { await edge.stop(); }
console.log(`${failed ? `${failed} failed` : 'all passed'} in ${((Date.now() - began) / 1000).toFixed(1)} s`);
process.exit(failed ? 1 : 0);

// What is typed can be read on websites that Oxide darkens.
import { createServer } from 'node:http';
import { suite } from './kit.mjs';
import { drawn, sleep, until } from './browser.mjs';

const INK = '\u2588\u2588\u2588\u2588'; // full blocks, so a picture shows the color of the letters
const WHITE = `url(&quot;data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='300' height='60'><rect width='300' height='60' fill='%23fff'/></svg>&quot;)`;
const BOXES = {
  plain: '<input V>',
  white: '<input V style="background:#fff;color:#111">',
  'light grey': '<input V style="background:#ccc;color:#000">',
  'light blue': '<input V style="background:#a8c7fa;color:#000">',
  'a text field in grey': '<textarea style="background:#bbb;color:#000">T</textarea>',
  'an editable part in grey': '<div contenteditable class=ed style="background:#ccc;color:#000">T</div>',
  'with a picture of its own': `<input V style="background:${WHITE};color:#111">`,
  'clear, on a picture': `<div style="background:${WHITE}"><input V style="background:none;color:#111"></div>`,
  'clear, above an image': '<div style="position:relative"><img src="/white.svg" style="position:absolute;left:0;top:0;width:300px;height:38px"><input V style="position:relative;background:none;color:#111"></div>',
  'blended with the page': '<input V style="mix-blend-mode:multiply;background:#fff;color:#111">',
  'that changes slowly': '<input V style="transition:all 3s;background:#ccc;color:#000">',
  'beside a small sign': '<div class=sign><input V style="background:none;color:#111"></div>',
  'above a decoration': '<div class="sign all"><input V style="background:none;color:#111"></div>',
  'with an underline drawn as a gradient': '<input V style="background:linear-gradient(#ccc,#ccc) bottom/100% 1px no-repeat;border-color:#0000;color:#111">',
  'on a slanted gradient': '<div style="background:linear-gradient(135deg,#f5f7fa,#e3e9f2)"><input V style="background:none;color:#111"></div>',
  'with a faint sheen': '<input V style="background:#fff linear-gradient(180deg,rgba(255,255,255,.15),rgba(255,255,255,0));color:#111">',
  'on a grey gradient': '<div style="background:linear-gradient(90deg,#bbb,#ccc)"><input V style="background:none;color:#111"></div>',
  'dark by itself': '<input V style="background:#222;color:#eee">',
  'light by its own wish': '<input V style="color-scheme:only light;background:#fff;color:#111">',
};
const box = (html) => html.replace('V', `value="${INK}"`).replace('>T<', `>${INK}<`);
const css = 'body{margin:8px;background:#fff;color:#111}section{height:42px;width:300px}main{columns:3}input,textarea,.ed{box-sizing:border-box;width:300px;height:38px;font:24px Arial;border:1px solid #888;padding:2px 6px;resize:none;overflow:hidden;outline:0;caret-color:transparent}.sign{position:relative;background:#f7f7f7}.sign input{position:relative}.sign:before{content:"";position:absolute;right:4px;top:9px;width:20px;height:20px;background:url(/white.svg)}.sign.all:before{right:0;top:0;width:300px;height:38px}';

suite('boxes', 9502, async (b, s, check) => {
  const server = createServer((q, r) => {
    const svg = q.url.endsWith('.svg');
    r.writeHead(200, { 'Content-Type': svg ? 'image/svg+xml' : 'text/html; charset=utf-8' });
    if (q.url === '/open') {
      return r.end(`<!doctype html><title>/open</title><style>${css.replace('background:#fff;', '')}:root{color-scheme:only light}</style><main><section data-k="note"><div contenteditable class=ed style="background:none">${INK}</div></section></main>`);
    }
    if (q.url === '/own') {
      return r.end(`<!doctype html><title>/own</title><style>${css}:root{--card:url(/white.svg)}</style><main><section data-k="card"><input value="${INK}" style="background:var(--card);transition-duration:2s;color:#111"></section>
        <section data-k="parts"><div style="background:url(/white.svg)"><div contenteditable class=ed style="background:none"><b style="color:#e66">${INK}</b></div></div></section></main>`);
    }
    r.end(svg ? "<svg xmlns='http://www.w3.org/2000/svg' width='300' height='60'><rect width='300' height='60' fill='#fff'/></svg>"
      : `<!doctype html><title>${q.url}</title><style>${css}</style><main>${Object.entries(BOXES).map(([k, v]) => `<section data-k="${k}">${box(v)}</section>`).join('')}</main>`);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const at = (path) => `http://boxes.oxide-site.test:${server.address().port}${path}`;
  await b.start({ settings: { theme: 'dark', dark_pages: true } });

  /** Contrast between the letters and their box as they are on screen. */
  const read = async (p) => {
    const { data } = await p.send('Page.captureScreenshot', { format: 'png' });
    const places = await p.eval("[...document.querySelectorAll('section')].map((e)=>{const r=e.querySelector('input,textarea,.ed').getBoundingClientRect();return[e.dataset.k,r.x,r.y,r.width,devicePixelRatio]})");
    return Object.fromEntries(await b.ui.eval(`(async()=>{const i=new Image;i.src='data:image/png;base64,${data}';await i.decode();const x=new OffscreenCanvas(i.width,i.height).getContext('2d');x.drawImage(i,0,0);
      const lum=(a,b)=>{const f=(v)=>{v/=255;return v<=.03928?v/12.92:((v+.055)/1.055)**2.4};const c=x.getImageData(Math.round(a),Math.round(b),1,1).data;return .2126*f(c[0])+.7152*f(c[1])+.0722*f(c[2])};
      return ${JSON.stringify(places)}.map(([k,l,t,w,d])=>{const[a,b]=[lum((l+22)*d,(t+17)*d),lum((l+w-40)*d,(t+17)*d)].sort((p,q)=>q-p);return[k,+((a+.05)/(b+.05)).toFixed(1)]})})()`));
  };
  const poor = (all) => Object.entries(all).filter(([, c]) => c < 4);
  const settles = async (p, f) => { let all; await until('it', async () => f(all = await read(p)), 4000).catch(() => {}); return all; };

  await b.go(at('/one'));
  const p = await b.page(at('/one'));
  await drawn(p);
  let now = await settles(p, (all) => !poor(all).length);
  check('the page is darkened', (await p.eval("(()=>{const e=document.createElement('i');e.style.cssText='color-scheme:light;background:canvas';document.body.append(e);const c=getComputedStyle(e).backgroundColor;e.remove();return c})()")) !== 'rgb(255, 255, 255)');
  for (const k of Object.keys(BOXES)) check(`letters stand out in a box ${k}`, now[k] >= 4, now[k]);
  check('boxes that were fine are left alone', (await p.eval("['plain','white','beside a small sign','with an underline drawn as a gradient','on a slanted gradient','with a faint sheen','dark by itself','light by its own wish'].every(k=>!/color-scheme: only light !important|31, 31, 31/.test(document.querySelector(`[data-k=\"${k}\"] input`).style.cssText))")));

  await p.eval("window.moved=0;new MutationObserver((l)=>{moved+=l.length}).observe(document.documentElement,{childList:true,attributes:true,subtree:true})");
  await p.click('[data-k=plain] input');
  for (let n = 0; n < 12; n++) { await p.send('Input.insertText', { text: 'x' }); await sleep(100); }
  const moved = await p.eval('window.moved');
  check('typing into a box that is fine leaves the page in peace', moved <= 2, moved);

  // Boxes that come later are looked at when they are chosen, and again while typing.
  await p.eval(`document.querySelector('main').innerHTML=${JSON.stringify(`<section data-k="late">${BOXES['light grey']}</section><section data-k="turns">${BOXES.white}</section>`).replaceAll('V', '')}`);
  await sleep(300);
  await p.click('[data-k=late] input');
  await p.send('Input.insertText', { text: INK });
  now = await settles(p, (all) => all.late >= 4);
  check('a box that comes later is mended when it is chosen', now.late >= 4, now);
  await p.click('[data-k=turns] input');
  await sleep(1200);
  await p.eval("document.querySelector('[data-k=turns] input').style.background='#ccc'");
  await p.send('Input.insertText', { text: INK });
  now = await settles(p, (all) => all.turns >= 4);
  check('and one that changes its color while typing', now.turns >= 4, now);
  await p.eval("document.querySelector('[data-k=turns] input').style.background='#fff'");
  await sleep(600);
  await p.send('Input.insertText', { text: INK });
  const kept = () => p.eval("document.querySelector('[data-k=turns] input').style.getPropertyPriority('color-scheme')");
  check('what is not needed any more is taken back', !!(await until('its own look', async () => (await kept()) === '', 3000).catch(() => false)), await kept());
  check('nor is anything done about a color that only passes by', await p.eval(`(async()=>{const e=document.querySelector('[data-k=turns] input');e.blur();e.style.background='#ccc';e.focus();await new Promise((r)=>setTimeout(r,60));e.style.background='#fff';let n=0;for(const t=Date.now();Date.now()-t<1300;await new Promise((r)=>setTimeout(r,20)))n+=e.style.getPropertyPriority('color-scheme')?1:0;return n===0})()`));
  check('what was typed is still there', (await p.eval("[...document.querySelectorAll('input')].map(i=>i.value).join()")) === `${INK},${INK}${INK}`);

  // A site that is left out keeps its look, and so does every site while Oxide is light.
  const touched = (q) => q.eval("[...document.querySelectorAll('input,textarea,.ed')].filter(e=>e.style.getPropertyPriority('color-scheme')||e.style.getPropertyPriority('background')||e.style.getPropertyPriority('background-color')).length");
  await b.tell('dark.site', { host: 'boxes.oxide-site.test', on: false });
  await b.go(at('/two'), true);
  const two = await b.page(at('/two'));
  await drawn(two);
  await two.click('[data-k="light grey"] input');
  await sleep(700);
  check('a site that is left out is not touched', (await touched(two)) === 0, await touched(two));
  await b.tell('dark.site', { host: 'boxes.oxide-site.test', on: true });

  await b.go(at('/open'), true);
  const open = await b.page(at('/open'));
  await drawn(open);
  await open.click('.ed');
  await sleep(700);
  check('nor a page that wants to stay light and has no color of its own', (await touched(open)) === 0 && (await read(open)).note > 4, [await touched(open), await read(open)]);

  // The own style of a box comes back exactly, and at once when darkening is turned off for the site.
  await b.go(at('/own'), true);
  const own = await b.page(at('/own'));
  await drawn(own);
  const style = () => own.eval("document.querySelector('[data-k=card] input').style.cssText");
  const plain = await own.eval("(()=>{const i=document.createElement('input');i.style.cssText='background:var(--card);transition-duration:2s;color:#111';return i.style.cssText})()");
  now = await settles(own, (all) => all.card >= 4);
  check('a box with a background from a variable is mended', now.card >= 4 && (await style()) !== plain, [now, await style()]);
  check('parts of a text keep their colors', (await own.eval("getComputedStyle(document.querySelector('[data-k=parts] b')).webkitTextFillColor")) === 'rgb(238, 102, 102)' && (await touched(own)) === 2, await touched(own));
  await b.tell('dark.site', { host: 'boxes.oxide-site.test', on: false });
  check('its own style comes back when darkening is turned off', !!(await until('its own style', async () => (await style()) === plain && (await touched(own)) === 0, 3000).catch(() => false)), [await style(), plain]);
  await b.tell('dark.site', { host: 'boxes.oxide-site.test', on: true });
  now = await settles(own, (all) => all.card >= 4 && all.card < 20);
  check('and it is mended again when that is turned on', (await style()) !== plain && now.card >= 4, [now, await style()]);

  // Turning the setting on reaches pages that are open.
  await b.tell('settings.set', { dark_pages: false });
  await b.go(at('/three'), true);
  const three = await b.page(at('/three'));
  await drawn(three);
  check('nothing is touched without the setting', (await touched(three)) === 0);
  await b.tell('settings.set', { dark_pages: true });
  now = await settles(three, (all) => !poor(all).length);
  check('turning the setting on reaches pages that are open', !poor(now).length, now);
  server.close();
});

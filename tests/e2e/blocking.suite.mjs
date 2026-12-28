import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
suite('blocking', 9411, async (b, s, check) => {
  const root = s.root.replace('127.0.0.1', 'shop.oxide-site.test');
  await b.start();
  await b.cmd('open.settings');
  const nt = await b.page('oxide://settings');
  // Rules aimed at the test site, so the server can prove a request never arrived.
  await nt.eval(`chrome.webview.postMessage({cmd:'settings.set',args:{shield_custom:'/adserver/banner.js$script\\n/adframe/*$subdocument\\nshop.oxide-site.test##.my-promo'}})`);
  await b.go(`${root}/ads`);
  const p = await b.page(`${root}/ads`);
  const shown = (id) => p.eval(`getComputedStyle(document.getElementById('${id}')).display!=='none'`);
  // The rules apply to pages opened after the engine has taken them in, which takes longer on a busy computer.
  await until('my own rules to be in use', async () => {
    if (!(await shown('mine').catch(() => true))) return true;
    await p.send('Page.reload');
    await sleep(400);
  }, 20000);
  s.hits.length = 0;
  await p.eval('window.ran=null');
  await p.send('Page.reload', { ignoreCache: true });
  await until('scripts', () => p.eval('window.ran?.length'));
  await until('late ad hidden', async () => !(await shown('late')), 5000).catch(() => {});
  check('ad script never reaches the server', s.count('/adserver/') === 0, s.count('/adserver/'));
  check('ad frame never reaches the server', s.count('/adframe/') === 0, s.count('/adframe/'));
  check('ordinary script still runs', (await p.eval('window.ran')).join() === '/app.js');
  check('EasyList class is hidden', !(await shown('generic')));
  check('custom hiding rule works', !(await shown('mine')));
  check('ad added later is hidden', !(await shown('late')));
  check('normal text stays', await shown('keep'));
  check('blocked frame leaves no box', !(await shown('frame')));
  const net = async (u) => p.eval(`fetch(${JSON.stringify(u)},{cache:'no-store'}).then(r=>r.status+' '+r.statusText,e=>'error '+e.message)`);
  check('same-site request is allowed', (await net('/two')).startsWith('200'));
  await p.send('Network.enable');
  await p.eval(`new Promise(d=>{const e=new Image;e.onerror=e.onload=d;e.src='https://ad.doubleclick.net/x.gif'})`);
  await p.eval(`new Promise(d=>{const e=document.createElement('script');e.onerror=e.onload=d;e.src='https://www.google-analytics.com/analytics.js';document.head.append(e)})`);
  const seen = p.events.filter((e) => e.method === 'Network.responseReceived').map((e) => e.params.response).filter((r) => /doubleclick|google-analytics/.test(r.url));
  check('real ad and tracker hosts are answered locally', seen.length === 2 && seen.every((r) => r.statusText === 'Blocked by Oxide'), seen.map((r) => [r.url, r.status, r.statusText]));
  const badge = +(await until('count', () => b.ui.eval("document.querySelector('#shield b')?.textContent")));
  check('the shield counts them', badge >= 4, badge);

  await b.tell('shield.site', { host: 'shop.oxide-site.test', on: false });
  await until('reload without blocking', () => s.count('/adserver/') > 0, 6000).catch(() => {});
  check('turning blocking off for a site lets requests through', s.count('/adserver/') === 1 && s.count('/adframe/') === 1, [s.count('/adserver/'), s.count('/adframe/')]);
  await b.tell('shield.site', { host: 'shop.oxide-site.test', on: true });
  await sleep(700);

  // Waits for a page, then returns every request the server saw for it.
  const visit = async (go, arrive) => {
    s.hits.length = 0;
    await go();
    await b.page(`${root}${arrive}`);
    await sleep(300);
    return s.hits.filter((h) => !['/favicon.ico', '/links'].includes(h.url));
  };
  const urls = (hits) => hits.map((h) => `${h.method} ${h.url}`).join();
  let got = await visit(() => b.go(`${root}/two?utm_source=mail&id=7&fbclid=abc`), '/two?id=7');
  check('tracking codes in a typed address never leave the computer', urls(got) === 'GET /two?id=7', urls(got));
  got = await visit(() => b.go(`${root}/bounce`), '/two?id=9');
  check('codes added by a redirect are removed', urls(got) === 'GET /bounce,GET /two?id=9', urls(got));
  got = await visit(() => b.go(`${root}/insist`), '/insist?utm_source=always');
  check('a site that insists on its codes still opens', urls(got) === 'GET /insist,GET /insist,GET /insist?utm_source=always', urls(got));
  await b.go(`${root}/links`);
  const links = await b.page(`${root}/links`);
  got = await visit(() => links.click('#l'), '/two?id=2');
  check('codes in a link are removed and the referrer is kept', urls(got) === 'GET /two?id=2' && got[0].headers.referer === `${root}/links`, got);
  await b.go(`${root}/links`);
  await b.page(`${root}/links`);
  got = await visit(() => links.click('#f'), '/two?utm_source=form&id=3');
  check('a submitted form arrives untouched', urls(got) === 'POST /two?utm_source=form&id=3' && got[0].body === 'a=b', got);

  // Nothing that Oxide does in a page may look like a click there.
  for (const at of [root, s.root]) { await b.go(`${at}/patient`); await b.page(`${at}/patient`); await sleep(1000); }
  check('a page that waits for a click without getting one opens nothing', s.count('/two?waited') === 0, s.count('/two?waited'));

  await b.go(`${s.root}/popup`);
  const pop = await b.page(`${s.root}/popup`);
  await sleep(500);
  check('unasked pop-up is blocked', s.count('/two?auto') === 0);
  const before = await b.ui.eval("document.querySelectorAll('.tab').length");
  await pop.click('#b');
  await until('new tab', async () => (await b.ui.eval("document.querySelectorAll('.tab').length")) === before + 1);
  check('window opened by a click becomes a tab', true);
});

// Spaces: tabs and sign-ins that are kept apart.
import { suite } from './kit.mjs';
import { sleep, until } from './browser.mjs';
import { deck } from './deck.mjs';
import { accounts, spaces } from './spaces.mjs';

suite('spaces', 9582, async (b, s, check) => {
  const site = await accounts();
  const { all, active, is } = await deck(b, s, check);
  const { now, row, rowIs, text, rename, list, go } = spaces(b);
  const hit = (x, y) => b.ui.eval(`(()=>{const e=document.elementFromPoint(${x},${y});return e?.closest('#space')?'space':e?.closest('.tab')?.data.title[0]||e?.closest('.tool')?.id||e?.id||e?.tagName})()`);

  // ---- with one space nothing is different
  check('no button while there is one space', (await now()) === null);
  check('and the corner still belongs to the first tab', (await hit(0, 0)) === 'A', await hit(0, 0));
  await b.tell('menu', { kind: 'menu', rect: { left: 900, right: 930, top: 40, bottom: 70 } });
  check('the main menu leads to spaces', !!(await until('the row', async () => (await text()).includes('Spaces')).catch(() => false)), await text());
  check('which begin with the one that is there', (await list()).join() === 'Main 5 tabs', await list());

  // ---- a second one
  const a = (await all())[0].id;
  await b.tell('tab.pin', { id: a, on: true });
  await b.tell('tab.group', { id: (await all())[1].id, to: 0 });
  await b.tell('tab.activate', { id: (await all())[3].id });
  await until('D in front', async () => (await active()).title[0] === 'D');
  await b.tell('split.join', { id: (await all())[4].id });
  await until('two side by side', async () => (await all()).filter((t) => t.beside).length === 2);
  const before = JSON.stringify((await all()).map((t) => [t.id, t.title, t.pinned, !!t.group, t.beside]));
  await b.tell('overlay.hide');
  await b.menu.eval("chrome.webview.postMessage({cmd:'space.new',args:{}})");
  await until('its editor', async () => (await text()).includes('It has its own sign-ins'));
  check('a new space comes up, and says what is kept apart', (await now()) === 'Space 2' && (await text()).includes('extension data'), [await now(), await text()]);
  check('it begins with an empty tab', (await rowIs('New tab')) === true, await row());
  await rename('School');
  await b.menu.eval("document.querySelector('.dot[data-color=green]').click()");
  await is('it takes a name and a color', () => b.ui.eval("document.querySelector('#space').dataset.color"), 'green');
  await b.tell('overlay.hide');
  check('the corner belongs to its button', (await hit(0, 0)) === 'space', await hit(0, 0));
  const gaps = await b.ui.eval("(()=>{const end=document.querySelector('#add').getBoundingClientRect().right,out=[];for(let x=0;x<end;x++){const e=document.elementFromPoint(x,0);if(!e?.closest('#space,.tab,#add'))out.push(x)}return out})()");
  check('and nothing between it and the tabs is missed', gaps.length === 0, gaps);

  // ---- two accounts on one site
  await b.go(`${site.root}/in?anna`);
  await until('Anna', async () => (await active()).title === 'in anna');
  await go('Main');
  check('the first space comes back as it was', !!(await until('it', async () => JSON.stringify((await all()).map((t) => [t.id, t.title, t.pinned, !!t.group, t.beside])) === before).catch(() => false)), [before, await all()]);
  check('with the same tab in front', (await active()).title[0] === 'D', await active());
  await b.go(`${site.root}/me`, true);
  await until('nobody', async () => (await active()).title === 'me nobody').catch(() => {});
  check('it does not know who is signed in in the other one', (await active()).title === 'me nobody', await active());
  await b.go(`${site.root}/in?bert`);
  await until('Bert', async () => (await active()).title === 'in bert');
  await go('School');
  await b.go(`${site.root}/me`, true);
  await until('Anna', async () => (await active()).title === 'me anna').catch(() => {});
  check('two people are signed in to one site at once', (await active()).title === 'me anna', await active());

  // ---- pages in a space that is not on screen
  const me = await b.page(`${site.root}/me`);
  await go('Main');
  check('a page behind counts as hidden', (await until('it to hide', () => me.eval("document.visibilityState==='hidden'"), 3000).catch(() => false)) === true);
  const here = (await all()).map((t) => t.id).join();
  await me.click('#pop').catch(() => me.eval("document.querySelector('#pop').click()"));
  await until('its window', async () => (await list())[1].includes('3 tabs')).catch(() => {});
  check('a page there opens its tab there', (await list())[1] === 'School 3 tabs' && (await all()).map((t) => t.id).join() === here, [await list(), here]);
  check('with the sign-in of that space', site.at('/child')?.who === 'anna', site.at('/child'));
  const child = await b.page(`${site.root}/child`);
  check('and knows who opened it', (await child.eval('window.opener?.location.pathname')) === '/me');
  await me.eval('made.close()');
  check('it can close it as well', !!(await until('it to close', async () => (await list())[1] === 'School 2 tabs').catch(() => false)), await list());
  await me.eval("document.querySelector('#f').submit()");
  await until('the form', () => site.at('/posted')).catch(() => {});
  check('a form sent to a new tab arrives with what was filled in', site.at('/posted')?.body === 'a=b' && site.at('/posted').who === 'anna', site.at('/posted'));
  await me.eval("(()=>{const a=new AudioContext(),o=a.createOscillator(),g=a.createGain();g.gain.value=.02;o.connect(g).connect(a.destination);o.start();window.sound=a})()");
  check('sound from another space is pointed out', !!(await until('the mark', () => b.ui.eval("document.querySelector('#space').classList.contains('loud')"), 6000).catch(() => false)));
  await me.eval('sound.close()');

  // ---- finding and moving tabs
  await b.tell('overlay.hide');
  await b.cmd('tabs.search');
  await until('the list of tabs', async () => (await text()).includes('me anna'));
  check('all tabs are in the list, with their space', /me anna[\s\S]*School/.test(await text()), await text());
  await b.menu.eval("[...document.querySelectorAll('.tabrow .row')].find(r=>r.innerText.includes('me anna')).click()");
  await until('School', async () => (await now()) === 'School').catch(() => {});
  check('choosing one brings its space along', (await now()) === 'School' && (await active()).title === 'me anna', [await now(), await active()]);
  const mine = (await active()).id;
  await b.tell('tab.pin', { id: mine, on: true });
  await until('it to be pinned', async () => (await active()).pinned);
  await b.tell('menu', { kind: 'tab', id: mine, rect: { left: 60, right: 60, top: 20, bottom: 20 } });
  await until('the menu of the tab', async () => (await text()).includes('Move to a space'));
  await b.menu.eval("[...document.querySelectorAll('.row')].find(r=>r.innerText.includes('Move to a space')).click()");
  await until('the spaces to choose from', async () => (await text()).includes('with the sign-ins of that space'));
  check('a tab can go to any other space', (await text()).includes('Main') && !(await text()).includes('School'), await text());
  await b.menu.eval("[...document.querySelectorAll('.row')].find(r=>r.innerText.includes('Main')).click()");
  await until('it to leave', async () => !(await row()).some((t) => t.title === 'me anna'));
  check('the space it left stays on screen', (await now()) === 'School');
  await go('Main');
  await until('its page', async () => (await active()).title === 'me bert').catch(() => {});
  const moved = await active();
  check('it is in front there, still pinned, and signed in as that space is', moved.title === 'me bert' && moved.pinned && (await all())[1].id === moved.id, [moved, await all()]);

  // ---- the end of a space's tabs
  await go('School');
  for (const t of await row()) await b.tell('tab.close', { id: t.id });
  check('closing its last tab leaves an empty one', (await rowIs('New tab')) === true && (await now()) === 'School', [await row(), await now()]);
  await b.cmd('tab.close');
  check('closing that one as well leads to the space before', !!(await until('Main', async () => (await now()) === 'Main').catch(() => false)), await now());
  check('and the window stays', (await list()).join() === 'Main 7 tabs,School', await list());
  await b.cmd('space.next');
  check('the next space can be reached without the menu', !!(await until('School', async () => (await now()) === 'School').catch(() => false)));
  await b.cmd('space.next');
  check('and after the last comes the first', !!(await until('Main', async () => (await now()) === 'Main').catch(() => false)));

  // ---- the same look everywhere, and private windows stay out of it
  await go('School');
  await b.go(`${site.root}/me?look`);
  const look = await b.page(`${site.root}/me?look`);
  await go('Main');
  const dark = () => look.eval("matchMedia('(prefers-color-scheme: dark)').matches");
  const was = await dark();
  await b.cmd('open.settings');
  const st = await b.page('oxide://settings');
  await until('settings', () => st.eval("!!document.querySelector('#blocking')"));
  await st.eval(`chrome.webview.postMessage({cmd:'settings.set',args:{theme:${JSON.stringify(was ? 'light' : 'dark')}}})`);
  check('a change between light and dark reaches pages in all spaces', !!(await until('the other look', async () => (await dark()) !== was, 4000).catch(() => false)));
  await b.cmd('win.private');
  const p = await b.pageOf(await until('a private window', async () => (await b.targets()).find((t) => t.url.startsWith('oxide://chrome') && t.id !== b.ui.target.id)));
  await until('its tab', () => p.eval("document.querySelectorAll('.tab').length===1"));
  check('private windows have no spaces', (await p.eval("document.querySelector('#space').hidden")) === true);
  await p.eval("chrome.webview.postMessage({cmd:'space.new',args:{}});chrome.webview.postMessage({cmd:'cmd',args:{name:'space.next'}})");
  await sleep(500);
  check('and cannot make any', (await p.eval("document.querySelector('#space').hidden")) === true && (await list()).length === 2, await list());
  await p.eval("chrome.webview.postMessage({cmd:'cmd',args:{name:'win.close'}})").catch(() => {});

  // ---- tabs at the side
  await st.eval("chrome.webview.postMessage({cmd:'settings.set',args:{tabs_place:'side'}})");
  const placed = await until('the side', () => b.ui.eval("document.documentElement.classList.contains('side')&&(()=>{const r=document.querySelector('#space').getBoundingClientRect(),t=document.querySelector('.tab').getBoundingClientRect();return r.width>60&&r.bottom<=t.top+1&&Math.abs(r.left-t.left)<2})()"), 4000).catch(() => false);
  check('with tabs at the side the button is above them', placed);
  await st.eval("chrome.webview.postMessage({cmd:'settings.set',args:{tabs_place:'top'}})");
  await until('the top', () => b.ui.eval("!document.documentElement.classList.contains('side')"));
  check('and back at the top it is before them', (await b.ui.eval("document.querySelector('#strip').firstElementChild.id")) === 'space');
});

// Article layouts as they occur, with the usual clutter around them, and pages that hold no article.
import { each, fill, ok, same, ui } from './edge.mjs';

const js = (what) => fill(ui('extract.js'), { __WHAT__: what });
const P = [
  'The harbour was built in 1874, when the town still lived from herring, and for sixty years nothing about it changed except the names of the boats that lay along the wall.',
  'Then the railway came. Merchants who had never seen the sea bought sheds on the quay, painted them green, and filled them with coal, timber, and machines for farms far inland.',
  'What is left today is a wall of granite blocks, each numbered by hand, and a crane that has not moved since the winter of 1962, when the ice reached the second bollard.',
  'People still come to look at it. They park by the old weighbridge, walk to the end, and turn round, because there is nowhere else to go, and because the wind usually makes the decision for them.',
  'The council would like to restore the crane, but no two members agree on what it looked like. Photographs show it black, red, and, for one summer during the war, striped.',
  'In the end a painter settled the matter by scraping a patch the size of a coin and counting eleven layers, the oldest of which was a grey that nobody had proposed.',
];
const p = (from = 0, to = 6) => P.slice(from, to).map((s) => `<p>${s}</p>`).join('');
const SIDE = '<nav><a href=/a>Home</a> <a href=/b>News</a> <a href=/c>Sport</a></nav>';
const RELATED = `<div class="related-posts"><h3>Related</h3>${[1, 2, 3, 4].map((n) => `<div class=card><a href=/r${n}><img src=/pic.svg?r${n} width=300 height=200><h4>Another story number ${n} that has a long headline</h4></a></div>`).join('')}</div>`;
const COMMENTS = `<section id="comments"><h2>12 comments</h2>${[1, 2, 3].map((n) => `<div class="comment"><p>Comment ${n}: I grew up there, and I can tell you that the crane was always green, whatever the painter says about his eleven layers of paint.</p></div>`).join('')}</section>`;

// [layout, page, what `read` must give, what must not be in it]
const ARTICLES = [
  ['a news site', `<!doctype html><html lang="en-GB"><head><title>The crane that nobody could agree on | Harbour Times</title><meta property="og:site_name" content="Harbour Times"><meta property="og:image" content="/lead.jpg">
    <script type="application/ld+json">{"@context":"https://schema.org","@graph":[{"@type":"WebPage"},{"@type":["NewsArticle"],"headline":"The crane that nobody could agree on","datePublished":"2026-03-14T08:30:00+01:00","author":[{"@type":"Person","name":"Ada Quill"},{"@type":"Person","name":"Jon O&#39;Dell"}],"publisher":{"name":"Harbour Times Ltd"}}]}</script></head>
    <body><header class="site-header">${SIDE}</header><main><article><h1>The crane that nobody could agree on</h1><div class="article-meta">By <a rel=author href=/ada>Ada Quill</a> and Jon O'Dell <time datetime="2026-03-14T08:30:00+01:00">14 March 2026</time></div><div class="share-bar"><a href=#>Facebook</a><a href=#>X</a></div>
    <figure><img src="/pic.svg?small" srcset="/pic.svg?w=400 400w, /pic.svg?w=1800 1800w, /pic.svg?w=4000 4000w" width=800 height=450 alt="A crane"><figcaption>The crane in 1962. <span class="credit">Photo: Town archive</span></figcaption></figure>
    <div class="article-body">${p(0, 2)}<div class="ad-slot"><p>Advertisement for something that has nothing to do with it, long enough to look like text of its own.</p></div><h2>A wall of <em>granite</em></h2>${p(2, 4)}<aside><p>Sign up for our newsletter and get the best of the harbour in your mailbox every single week of the year.</p></aside>
    <blockquote><p>It was grey. It was always grey.</p></blockquote>${p(4, 6)}<p><strong>Read more: </strong><a href=/more>Ten harbours to see before the ice comes</a></p></div>${RELATED}</article>${COMMENTS}</main><footer><p>Copyright Harbour Times Ltd, all rights reserved, no part may be used without asking us first in writing.</p></footer>`,
  { title: 'The crane that nobody could agree on', byline: "Ada Quill, Jon O'Dell", site: 'Harbour Times', date: '2026-03-14T07:30:00.000Z', lang: 'en-GB', kinds: 'img p p h2 p p quote p p', check: (a, host) => {
    same(a.blocks[0], { t: 'img', src: `${host}/pic.svg?w=1800`, alt: 'A crane', w: 1800, h: 1012, caption: [{ s: 'The crane in 1962. Photo: Town archive' }] }, 'the picture');
    same(a.blocks[3].text, [{ s: 'A wall of ' }, { s: 'granite', i: true }], 'the heading');
    same(a.image, `${host}/lead.jpg`, 'the lead picture');
    ok(a.words > 180 && a.words < 230, `${a.words} words`);
  } }, ['Another story', 'Comment', 'Advertisement', 'newsletter', 'Copyright', 'Facebook', 'Ten harbours']],
  ['a blog without any semantics', `<title>On harbours - Mia's notes</title><body><div id=wrap class="has-sidebar"><div id=sidebar><ul>${'<li><a href=/x>An older note about something else</a>'.repeat(20)}</ul></div><div id=c><div class=t><b>On harbours</b></div><div class="post tag-harbour category-notes">${p(0, 3)}<div><ul><li>Bring a <b>coat</b></li><li>Bring <a href="https://example.test/tea?x=1#cup">tea</a><ol><li>hot</li><li>in a flask</li></ol></li></ul></div>${p(3, 6)}</div></div></div>`,
    { title: 'On harbours', kinds: 'p p p ul p p p', check: (a) => same(a.blocks[3].items, [[{ s: 'Bring a ' }, { s: 'coat', b: true }], [{ s: 'Bring ' }, { s: 'tea', a: 'https://example.test/tea?x=1#cup' }, { t: 'ol', items: [[{ s: 'hot' }], [{ s: 'in a flask' }]] }]], 'the list') }, ['An older note']],
  ['an essay laid out with tables and line breaks', `<title>Cranes</title><body><table><tr><td><a href=/><img src=/pic.svg width=60 height=20></a></td><td width=435><font size=2 face=verdana><b>Cranes</b><br><br>March 2009<br><br>${P.join('<br><br>')}<br><br><b>Notes</b><br><br>[1] Ask the <i>painter</i>.</font></td></tr></table>`,
    { title: 'Cranes', kinds: 'p p p p p p p p', check: (a) => same(a.blocks.at(-1).text, [{ s: '[1] Ask the ' }, { s: 'painter', i: true }, { s: '.' }], 'the last note') }, ['March 2009']],
  ['an encyclopedia', `<html lang=en><title>Harbour crane - Wikipedia</title><meta property="og:site_name" content="Wikipedia"><body><main id=content><h1 id=firstHeading><span>Harbour crane</span></h1><div id=mw-content-text><div class="mw-parser-output"><div class="hatnote">For the bird, see Crane.</div><table class="infobox"><tr><th>Height<td>12 m</table>
    <p>A <b>harbour crane</b> is a crane<sup class="reference"><a href="#cite_note-1">[1]</a></sup> in a <a href="/wiki/Harbour" title="Harbour">harbour</a>. ${P[0]}</p><div id="toc" class="toc"><h2>Contents</h2><ul><li><a href="#H">History</a></ul></div><div class="mw-heading"><h2 id=H>History</h2><span class="mw-editsection">[<a href="/edit">edit</a>]</span></div>${p(1, 5)}
    <p>Its load is <span class="mwe-math-element"><math alttext="{\\displaystyle m=F/g}"><mi>m</mi></math></span>, and H<sub>2</sub>O is heavy.</p>
    <table class="wikitable"><caption>Cranes by height</caption><tr><th>Name<th>Height<tr><td>Old crane<td>12 m<tr><td colspan=2>None other</table><h2>See also</h2><ul><li><a href=/wiki/A>A</a></ul></div></div></main>`,
  { title: 'Harbour crane', site: 'Wikipedia', kinds: 'p h2 p p p p p caption table', check: (a, host) => {
    same(a.blocks[0].text.slice(0, 5), [{ s: 'A ' }, { s: 'harbour crane', b: true }, { s: ' is a crane in a ' }, { s: 'harbour', a: `${host}/wiki/Harbour` }, { s: `. ${P[0]}` }], 'the first runs');
    same(a.blocks[6].text, [{ s: 'Its load is ' }, { s: 'm=F/g', c: true }, { s: ', and H' }, { s: '2', sub: true }, { s: 'O is heavy.' }], 'the formula');
    same(a.blocks[8], { t: 'table', rows: [[[{ s: 'Name' }], [{ s: 'Height' }]], [[{ s: 'Old crane' }], [{ s: '12 m' }]], [[{ s: 'None other' }], []]], head: true }, 'the table');
  } }, ['edit', 'For the bird', 'Contents']],
  ['technical documentation', `<title>Lifting loads · Crane API</title><body><div class=layout><aside class=sidebar>${'<a href=/d>Chapter</a>'.repeat(30)}</aside><main class="markdown-body"><h1>Lifting loads<a class="headerlink" href="#lifting">¶</a></h1>${p(0, 2)}<h3>Example<a href="#example">#</a></h3><div class="highlight"><button>Copy</button><pre><code><span class="line"><span class=k>let</span> crane = <span class=n>open</span>();</span>
<span class="line">  crane.lift(<span>12</span>);</span>
</code></pre></div><p>Call <code>lift()</code> twice.</p>${p(2, 5)}<details><summary>Why twice?</summary><p>Because the first call only takes up the slack in the rope.</p></details><hr></main></div>`,
    { title: 'Lifting loads', kinds: 'p p h3 pre p p p p h4 p', check: (a) => { same(a.blocks[3].text, [{ s: 'let crane = open();\n  crane.lift(12);' }], 'the code'); same(a.blocks[4].text[1], { s: 'lift()', c: true }, 'code in a line'); same(a.blocks[2].text, [{ s: 'Example' }], 'the heading'); } }, ['Copy', 'Chapter', '¶']],
  ['a magazine with pictures that load late', `<title>Harbour light</title><meta name=author content="By Lina Berg"><meta property="article:published_time" content="2025-11-02"><body><div class="story"><section><h1>Harbour light</h1><p class=dek>A walk to the end and back.</p></section><section>${p(0, 2)}<img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" data-src="/pic.svg?lazy=1" width=600 height=400 alt="Light"><p class="wp-caption-text">Light at six in the morning</p></section>
    <section>${p(2, 4)}<figure><img class=lazyload src="/blank.gif" width=640 height=360><noscript><img src="/pic.svg?a=1&amp;b=2" alt="Wall"></noscript><figcaption>The wall</figcaption></figure></section><section>${p(4, 6)}<picture><source srcset="/pic.svg?dark" media="(max-width: 10px)"><source srcset="/pic.svg?x=1 1x, /pic.svg?x=2 2x"><img src="/pic.svg?x=0" width=500 height=300 alt=""></picture><img class="author-avatar" src="/pic.svg?me" width=200 height=200><iframe src="https://www.youtube.com/embed/abc123" width=560 height=315></iframe><img src="/pixel.gif" width=1 height=1></section></div>`,
  { title: 'Harbour light', byline: 'Lina Berg', date: '2025-11-02', kinds: 'p p p img p p img p p img p', check: (a, host) => {
    same(a.blocks.filter((b) => b.t === 'img').map((b) => [b.src.replace(host, ''), b.caption?.[0].s]), [['/pic.svg?lazy=1', 'Light at six in the morning'], ['/pic.svg?a=1&b=2', 'The wall'], ['/pic.svg?x=2', undefined]], 'the pictures');
    same(a.blocks.at(-1).text, [{ s: 'Watch the video on YouTube', a: 'https://www.youtube.com/watch?v=abc123' }], 'the video');
  } }, []],
  ['a story in Arabic', `<html lang=ar dir=rtl><title>الميناء القديم</title><body><article><h1>الميناء القديم</h1>${`<p>${'بُني الميناء قبل مئة وخمسين عاما، حين كانت المدينة تعيش من صيد السمك، ولم يتغير فيه شيء سوى أسماء القوارب. '.repeat(2)}</p>`.repeat(6)}</article>`,
    { title: 'الميناء القديم', lang: 'ar', dir: 'rtl', kinds: 'p p p p p p' }, []],
  ['a story in Japanese', `<html lang=ja><title>古い港の話｜みなと新聞</title><body><div class=nav><a href=/>ホーム</a></div><div class=main><h1>古い港の話</h1>${`<p>${'港は明治時代に作られ、町がまだ漁業で暮らしていた頃から、船の名前のほかは何も変わらなかった。'.repeat(3)}</p>`.repeat(6)}</div>`,
    { title: '古い港の話', lang: 'ja', kinds: 'p p p p p p', check: (a) => ok(a.words > 350 && a.words < 480, `${a.words} words`) }, ['ホーム']],
  ['a page builder that wraps every paragraph', `<title>The quay</title><body class="nav-open"><div class="site"><div class="elementor">${P.map((s) => `<div class="elementor-widget elementor-widget-text"><div class="elementor-widget-container"><p>${s}</p></div></div>`).join('')}<div class="elementor-widget"><div class="social-icons"><p>Follow us on every network there is, we would be ever so happy about it, really.</p></div></div></div></div>`,
    { title: 'The quay', kinds: 'p p p p p p' }, ['Follow us']],
  ['a list of tips with pictures', `<title>Five tips</title><body><article><h1>Five tips</h1><p>${P[3]}</p><ol>${[0, 1, 2, 4, 5].map((n) => `<li><h2>Tip ${n}</h2><img src=/pic.svg?tip${n} width=640 height=400 alt=""><p>${P[n]}</p></li>`).join('')}</ol></article>`,
    { title: 'Five tips', kinds: `p${' h2 img p'.repeat(5)}` }, []],
  ['a hostile page', `<title>Traps</title><body><script>window.hit=0;const G=()=>{hit++;throw new Error('no')};document.body.toJSON=G;Object.defineProperty(document,'title',{get:()=>'Traps'});</script><article><h1>Traps</h1><form id=f><input name=childNodes><input name=firstChild><input name=parentElement><input name=getAttribute><input name=className>${p(0, 6)}</form><p><a href="javascript:hit++">run me</a> <a href="data:text/html,x">or me</a> &lt;img src=x onerror=hit++&gt; ${P[1]}</p><div style="display:none"><p>${P[0]} HIDDEN</p></div><div style="position:fixed;inset:0"><p>OVERLAY ${P[1]}</p></div></article>`,
    { title: 'Traps', kinds: 'p p p p p p p', check: (a) => same(a.blocks.at(-1).text, [{ s: `run me or me <img src=x onerror=hit++> ${P[1]}` }], 'the runs') }, ['HIDDEN', 'OVERLAY']],
];
const card = (n) => `<div class=card><a href=/s${n}><img src=/pic.svg width=300 height=200><h3>Headline number ${n} about a crane</h3></a><p>${P[n % 6].slice(0, 130)}</p></div>`;
const NOTHING = [
  ['a front page of teasers', `<title>News</title><body><main>${Array.from({ length: 24 }, (_, n) => card(n)).join('')}</main>`],
  ['a blog index', `<title>Blog</title><body><main>${[0, 1, 2, 3, 4, 5].map((n) => `<article><h2><a href=/b${n}>Post ${n}</a></h2><p>${P[n]}</p><p>${P[(n + 1) % 6]}</p><a href=/b${n}>Read on</a></article>`).join('')}</main>`],
  ['a login page', '<title>Sign in</title><body><form><h1>Sign in</h1><input type=email><input type=password><button>Go</button><p>By signing in you agree to our terms and our privacy policy, which you can read at any time.</p></form>'],
  ['a shop', `<title>Shop</title><body><ul class=products>${Array.from({ length: 40 }, (_, n) => `<li><a href=/p${n}><img src=/pic.svg width=200 height=200><span>Butter cookies, ${n} pieces, in a tin with a crane on it</span></a><b>€ ${n}</b></li>`).join('')}</ul>`],
  ['search results', `<title>crane - Search</title><body><div id=results>${[0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => `<div class=result><h3><a href=https://r${n}.test/>Result ${n}</a></h3><p>${P[n % 6]}</p></div>`).join('')}</div>`],
  ['an app', '<title>Map</title><body><canvas width=800 height=600></canvas><button>Zoom in</button><button>Zoom out</button>'],
  ['a video page', `<title>Video</title><body><video width=800 height=450></video><h1>Crane falls over</h1><p>${P[0]}</p>${COMMENTS}`],
];

export async function run(edge, tabs) {
  edge.routes.set('/pic.svg', ['image/svg+xml', '<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="900"><rect width="1600" height="900" fill="#8aa"/></svg>']);
  let slowest = 0;
  const bad = await each(tabs, [...ARTICLES, ...NOTHING], async (t, [, html, want, never]) => {
    await t.scripts([]);
    await t.show(html);
    const before = await t.eval('document.documentElement.outerHTML');
    const globals = await t.eval('Object.getOwnPropertyNames(window).length');
    const took = await t.eval(`(() => { const a = performance.now(); window.said = ${js('check')}; return performance.now() - a; })()`);
    slowest = Math.max(slowest, took);
    same(await t.eval('said'), !!want, 'the check');
    if (!want) return;
    const a = await t.eval(js('"read"')); // either way of filling in the word works
    ok(a, 'read gave nothing');
    const host = await t.eval('location.origin');
    for (const k of ['title', 'byline', 'site', 'date', 'lang', 'dir']) if (want[k]) same(a[k], want[k], k);
    same(a.blocks.map((b) => b.t).join(' '), want.kinds, 'the blocks');
    want.check?.(a, host);
    for (const s of never) ok(!JSON.stringify(a).includes(s), `"${s}" is in it`);
    same(await t.eval('document.documentElement.outerHTML') === before, true, 'the page unchanged');
    same(await t.eval('Object.getOwnPropertyNames(window).length'), globals + 1, 'the number of globals');
    same(a.url, await t.eval('location.href'), 'the address');
  });
  // Something very long is cut off instead of sent whole.
  const [t] = tabs;
  try {
    await t.show(`<title>Long</title><body><article id=a></article><script>for(let i=0;i<20000;i++){const p=document.createElement('p');p.textContent=i+' ${P[0]}';a.append(p)}</script>`);
    const n = await t.eval(`JSON.stringify(${js('read')}).length`, 20000);
    ok(n > 1e6 && n < 2.1e6, `a very long page gives ${n} bytes`);
  } catch (e) { bad.push(`a very long page: ${e.message}`); }
  return [ARTICLES.length + NOTHING.length + 1, bad, `slowest check ${slowest.toFixed(1)} ms`];
}

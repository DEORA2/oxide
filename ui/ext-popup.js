// Runs before an extension's popup page. Chromium sees every WebView2 as a window of its own, so "the
// current tab" would be the popup itself. This makes the tab calls popups rely on mean what they do in Chrome.
((here) => {
  const tabs = globalThis.chrome?.tabs;
  if (!tabs?.query || location.protocol !== 'chrome-extension:') return;
  const query = tabs.query.bind(tabs);
  const self = tabs.getCurrent.bind(tabs);
  const both = (work) => (...args) => {
    const done = typeof args.at(-1) === 'function' ? args.pop() : null;
    const result = work(...args);
    if (!done) return result;
    result.then(done, () => done());
  };
  tabs.query = both(async (q = {}) => {
    const { active, currentWindow, lastFocusedWindow, windowId, ...rest } = q;
    const me = await self();
    const real = (await query(active ? rest : q)).filter((t) => t.id !== me?.id && !t.url?.startsWith('oxide:'));
    if (!active) return real;
    // Addresses are hidden from extensions without the permission; then size and last use tell tabs apart.
    const score = (t) => (t.url === here.url ? 4 : 0) + (Math.abs(t.width - here.width) < 2 && Math.abs(t.height - here.height) < 2 ? 2 : 0);
    real.sort((a, b) => score(b) - score(a) || (b.lastAccessed ?? 0) - (a.lastAccessed ?? 0));
    return real.length ? [{ ...real[0], active: true, highlighted: true }] : [];
  });
  tabs.getCurrent = both(async () => undefined);
  const show = (url) => { window.open(new URL(url || 'oxide://newtab/', location.href).href); };
  tabs.create = both(async (o = {}) => { show(o.url); return { id: -1, url: o.url, active: true }; });
  chrome.runtime.openOptionsPage = both(async () => {
    const m = chrome.runtime.getManifest();
    const page = m.options_page || m.options_ui?.page;
    if (!page) throw new Error('This extension has no options page.');
    show(chrome.runtime.getURL(page));
  });
})(__HERE__);

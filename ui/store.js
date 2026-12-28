// Runs on the Chrome Web Store only. The store's page installs through chrome.webstorePrivate and asks
// chrome.management what is installed. Oxide answers both, so the store's own button works.
(() => {
  if (location.origin !== 'https://chromewebstore.google.com' || self !== top) return;
  const [store, manage, port] = [chrome.webstorePrivate, chrome.management, chrome.webview];
  if (!store?.beginInstallWithManifest3 || !manage?.getAll || !port) return;
  const send = port.postMessage.bind(port);
  const waiting = new Map();
  let seq = 0;
  let last = null; // what was installed when Rust last said so

  const ask = (cmd, args = {}) => new Promise((done) => { waiting.set(++seq, done); send({ cmd, args, id: seq }); });
  // Every call may be made with a callback or as a promise.
  const both = (work) => (...args) => {
    const done = typeof args.at(-1) === 'function' ? args.pop() : null;
    const result = work(...args);
    if (!done) return result;
    result.then(done);
  };
  const info = (x) => ({
    id: x.id, name: x.name, shortName: x.name, description: x.description, version: x.version, enabled: x.enabled, type: x.theme ? 'theme' : 'extension',
    mayDisable: true, mayEnable: true, isApp: false, offlineEnabled: false, installType: 'normal', optionsUrl: '', permissions: [], hostPermissions: [],
  });
  const all = async () => (last = await ask('store.list'));

  const heard = {};
  for (const name of ['onInstalled', 'onUninstalled', 'onEnabled', 'onDisabled']) {
    const set = (heard[name] = new Set());
    const event = manage[name];
    if (!event) continue;
    event.addListener = (f) => { set.add(f); };
    event.removeListener = (f) => { set.delete(f); };
    event.hasListener = (f) => set.has(f);
  }
  const fire = (name, x) => { for (const f of heard[name]) f(x); };
  function changed(now) {
    const was = new Map((last || []).map((x) => [x.id, x]));
    last = now;
    for (const x of now) {
      const old = was.get(x.id);
      was.delete(x.id);
      if (!old || old.version !== x.version) fire('onInstalled', info(x));
      else if (old.enabled !== x.enabled) fire(x.enabled ? 'onEnabled' : 'onDisabled', info(x));
    }
    for (const id of was.keys()) fire('onUninstalled', id);
  }
  port.addEventListener('message', ({ data: m }) => {
    if (m.re) { waiting.get(m.re)?.(m.data); waiting.delete(m.re); } else if (m.type === 'store') changed(m.list);
  });

  const native = store.getExtensionStatus.bind(store);
  const replace = (on, calls) => { for (const [k, f] of Object.entries(calls)) Object.defineProperty(on, k, { value: both(f), configurable: true, writable: true }); };
  replace(store, {
    beginInstallWithManifest3: async ({ id }) => ((await ask('store.begin', { id })) ? '' : 'user_cancelled'),
    completeInstall: async (id) => { await ask('store.finish', { id }); },
    completeInstallWithCV: async (id) => { await ask('store.finish', { id }); },
    getExtensionStatus: async (id, manifest) => {
      const x = (await all()).find((e) => e.id === id);
      return x ? (x.enabled ? 'enabled' : 'disabled') : new Promise((done) => { native(id, manifest, done); });
    },
  });
  replace(manage, {
    getAll: async () => (await all()).map(info),
    get: async (id) => { const x = (await all()).find((e) => e.id === id); return x && info(x); },
    setEnabled: async (id, on) => { await ask('store.enable', { id, on }); },
    uninstall: async (id) => { await ask('store.remove', { id }); },
  });

  // "Add to Chrome" would be the wrong name here, in any language.
  let due = false;
  const rename = () => {
    due = false;
    for (const b of document.querySelectorAll('button')) {
      if (b.textContent.length > 80 || !/Chrome(?! Enterprise)/.test(b.textContent)) continue;
      const walk = document.createTreeWalker(b, NodeFilter.SHOW_TEXT);
      while (walk.nextNode()) if (walk.currentNode.data.includes('Chrome')) walk.currentNode.data = walk.currentNode.data.replace('Chrome', 'Oxide');
    }
  };
  new MutationObserver(() => { if (!due) { due = true; requestAnimationFrame(rename); } }).observe(document, { childList: true, subtree: true, characterData: true });
  send({ cmd: 'store.ready', args: {} });
})();

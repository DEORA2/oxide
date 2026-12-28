chrome.runtime.onMessage.addListener((m, sender, reply) => {
  if (m?.open) { chrome.tabs.create({ url: m.open }); return; }
  (async () => {
    const { visits = 0 } = await chrome.storage.local.get('visits');
    await chrome.storage.local.set({ visits: visits + 1 });
    reply({ from: 'background', visits: visits + 1, tab: sender.tab?.id ?? null });
  })();
  return true;
});

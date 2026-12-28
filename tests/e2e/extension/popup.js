document.querySelector('#new').onclick = () => chrome.tabs.create({ url: 'options.html?from-popup' });
document.querySelector('#opt').onclick = () => chrome.runtime.openOptionsPage();
(async () => {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const [last] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  const all = await chrome.tabs.query({});
  document.querySelector('#out').textContent = JSON.stringify({ current: tab?.url ?? null, last: last?.url ?? null, all: all.map((t) => t.url), stored: await chrome.storage.local.get() });
})().catch((e) => { document.querySelector('#out').textContent = 'error: ' + e.message; });

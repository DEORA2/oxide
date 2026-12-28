// Opens the page with the Send button, and takes the helper away once Oxide has everything.
const show = () => chrome.tabs.create({ url: 'send.html' });
chrome.runtime.onInstalled.addListener(show);
chrome.action.onClicked.addListener(show);
// Oxide deletes this folder when the transfer ends, also when nothing was sent. Then the helper has no business here.
const check = () => fetch('to.json', { cache: 'no-store' }).then((r) => r.ok, () => false).then((there) => { if (!there) chrome.management.uninstallSelf(); });
chrome.runtime.onStartup.addListener(check);
chrome.alarms.onAlarm.addListener(check);
chrome.alarms.create('check', { periodInMinutes: 1 });
check();
chrome.tabs.onUpdated.addListener((id, change, tab) => {
  // Oxide's answer. An error page under the same address has another title.
  if (change.status === 'complete' && tab.url?.startsWith('http://127.0.0.1:') && tab.title === 'Sent to Oxide') chrome.management.uninstallSelf();
});

const $ = (id) => document.getElementById(id);

/** Where Oxide waits. It removes this file once it no longer does. */
const target = () => fetch('to.json', { cache: 'no-store' }).then((r) => r.json()).catch(() => null);
async function check() {
  const to = await target();
  if (to) {
    $('from').textContent = to.browser;
    return to;
  }
  clearInterval(eye);
  $('send').disabled = true;
  $('say').textContent = 'Oxide is no longer waiting. This helper removes itself now.';
  setTimeout(() => chrome.management.uninstallSelf(), 3000);
  return null;
}
const eye = setInterval(check, 3000);
check();
$('gone').onclick = () => chrome.management.uninstallSelf();

/** What the sites in open tabs keep in local storage. A tab that does not answer is left out. */
async function stores() {
  const found = new Map();
  const read = async (tab) => {
    const [r] = await chrome.scripting.executeScript({ target: { tabId: tab.id }, func: () => ({ origin: location.origin, items: Array.from(localStorage, (_, i) => localStorage.key(i)).map((k) => [k, localStorage.getItem(k)]) }) });
    if (r?.result?.items.length) found.set(r.result.origin, r.result);
  };
  const tabs = (await chrome.tabs.query({ url: ['http://*/*', 'https://*/*'] })).filter((t) => !t.discarded);
  await Promise.all(tabs.map((t) => Promise.race([read(t).catch(() => {}), new Promise((ok) => setTimeout(ok, 3000))])));
  return [...found.values()];
}

$('send').onclick = async () => {
  $('send').disabled = true;
  $('say').textContent = 'Collecting…';
  try {
    if (!(await check())) return;
    // An empty key asks for the cookies of embedded sites as well.
    const cookies = await chrome.cookies.getAll({ partitionKey: {} }).catch(() => chrome.cookies.getAll({}));
    const parcel = { cookies, stores: $('stores').checked ? await stores() : [] };
    // Sent by opening Oxide's page: browsers ask first when a page contacts this computer in the background.
    const to = await check();
    if (!to) return;
    const form = $('out');
    form.action = to.url;
    form.data.value = JSON.stringify(parcel);
    form.submit();
  } catch (e) {
    $('send').disabled = false;
    $('say').textContent = `That did not work: ${e.message}`;
  }
};

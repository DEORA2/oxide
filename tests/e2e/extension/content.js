chrome.runtime.sendMessage('hello').then((r) => { document.documentElement.dataset.ext = JSON.stringify(r); });

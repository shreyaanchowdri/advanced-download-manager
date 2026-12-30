const NATIVE_HOST_NAME = 'com.adm.native_host';
const api = typeof browser !== 'undefined' ? browser : chrome;
const IS_PROMISE_BASED = typeof browser !== 'undefined';

function sendToNativeHost(payload) {
  if (IS_PROMISE_BASED) {
    // Firefox: browser.runtime.sendNativeMessage returns a Promise
    return api.runtime.sendNativeMessage(NATIVE_HOST_NAME, payload).then((response) => {
      if (!response || response.ok === false) {
        throw new Error(response?.message || 'Native host rejected request');
      }
      return response;
    });
  }
  // Chrome: chrome.runtime.sendNativeMessage uses callbacks
  return new Promise((resolve, reject) => {
    api.runtime.sendNativeMessage(NATIVE_HOST_NAME, payload, (response) => {
      if (api.runtime.lastError) {
        reject(new Error(api.runtime.lastError.message));
      } else if (!response || response.ok === false) {
        reject(new Error(response?.message || 'Native host rejected request'));
      } else {
        resolve(response);
      }
    });
  });
}

// Context menu "Download with ADM"
api.runtime.onInstalled.addListener(() => {
  api.contextMenus.create({
    id: 'adm-download-link',
    title: 'Download with Advanced DM',
    contexts: ['link', 'video', 'audio'],
  });
});

api.contextMenus.onClicked.addListener((info, tab) => {
  if (info.menuItemId !== 'adm-download-link') return;
  const url = info.linkUrl || info.srcUrl;
  if (!url || !/^https?:\/\//i.test(url)) return;

  sendToNativeHost({
    action: 'create_download',
    url,
    referrer: tab?.url || null,
  }).catch((err) => console.error('ADM native bridge error:', err));
});

// Intercept browser downloads and hand off to Rust DownloadEngine
if (api.downloads && api.downloads.onDeterminingFilename) {
  // Chromium: can cancel the download before it starts
  api.downloads.onDeterminingFilename.addListener((item) => {
    if (!item.url || !/^https?:\/\//i.test(item.url)) return;
    sendToNativeHost({
      action: 'create_download',
      url: item.url,
      filename: item.filename || null,
      referrer: item.referrer || null,
    })
      .then(() => {
        // Only cancel after native host confirms success
        api.downloads.cancel(item.id).catch(() => {});
      })
      .catch((err) => {
        console.error('ADM native handoff error:', err);
        // Do NOT cancel - let the browser download proceed
      });
  });
} else if (api.downloads && api.downloads.onCreated) {
  // Firefox: cancel and erase browser download once ADM accepts it
  api.downloads.onCreated.addListener((item) => {
    if (!item.url || !/^https?:\/\//i.test(item.url)) return;
    if (item.state === 'complete') return;
    sendToNativeHost({
      action: 'create_download',
      url: item.url,
      filename: item.filename || null,
      referrer: item.referrer || null,
    })
      .then(() => {
        api.downloads.cancel(item.id).catch(() => {});
        api.downloads.erase({ id: item.id }).catch(() => {});
      })
      .catch((err) => console.error('ADM native handoff error:', err));
  });
}

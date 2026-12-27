const NATIVE_HOST_NAME = 'com.adm.native_host';
const api = typeof browser !== 'undefined' ? browser : chrome;

function sendToNativeHost(payload) {
  return new Promise((resolve, reject) => {
    try {
      api.runtime.sendNativeMessage(NATIVE_HOST_NAME, payload, (response) => {
        if (api.runtime.lastError) {
          reject(new Error(api.runtime.lastError.message));
        } else {
          resolve(response);
        }
      });
    } catch (err) {
      reject(err);
    }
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
  api.downloads.onDeterminingFilename.addListener((item) => {
    if (!item.url || !/^https?:\/\//i.test(item.url)) return;
    api.downloads.cancel(item.id);
    sendToNativeHost({
      action: 'create_download',
      url: item.url,
      filename: item.filename || null,
      referrer: item.referrer || null,
    }).catch((err) => console.error('ADM native handoff error:', err));
  });
}

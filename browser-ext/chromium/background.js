const HOST = "com.idmrs.host";

function sendNative(msg) {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendNativeMessage(HOST, msg, (resp) => {
        const err = chrome.runtime.lastError;
        if (err) resolve({ ok: false, message: err.message });
        else resolve(resp || { ok: false, message: "No response from IDM-RS" });
      });
    } catch (e) {
      resolve({ ok: false, message: String(e) });
    }
  });
}

async function collectCookies(url) {
  try {
    const list = await chrome.cookies.getAll({ url });
    return list.map((c) => `${c.name}=${c.value}`).join("; ");
  } catch (e) {
    return "";
  }
}

async function sendDownload(url, tab, filename) {
  url = (url || "").trim();
  if (!/^https?:\/\//i.test(url)) {
    return { ok: false, message: "Only http(s) links can be sent" };
  }
  const cookie = await collectCookies(url);
  return await sendNative({
    action: "add",
    url,
    referer: (tab && tab.url) || "",
    cookie,
    filename: filename || "",
    user_agent: navigator.userAgent,
    conns: 0,
  });
}

function notifyResult(result, url) {
  const title = result.ok ? "Sent to IDM-RS" : "IDM-RS error";
  const message = result.ok ? url : result.message || "Unknown error";
  try {
    chrome.notifications.create({
      type: "basic",
      iconUrl: "icon128.png",
      title,
      message,
    });
  } catch (e) {
    console.warn(title, message);
  }
}

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({
    id: "idmrs-link",
    title: "Download with IDM-RS",
    contexts: ["link", "image", "video", "audio"],
  });
  chrome.contextMenus.create({
    id: "idmrs-page",
    title: "Send this page to IDM-RS",
    contexts: ["page"],
  });
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  const url = info.linkUrl || info.srcUrl || info.pageUrl;
  sendDownload(url, tab).then((r) => notifyResult(r, url));
});

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (msg && msg.type === "send") {
    sendDownload(msg.url, msg.tab).then(sendResponse);
    return true;
  }
  if (msg && msg.type === "status") {
    chrome.storage.local.get("takeover").then((v) => sendResponse({ takeover: !!v.takeover }));
    return true;
  }
  return false;
});

chrome.downloads.onCreated.addListener(async (item) => {
  const { takeover } = await chrome.storage.local.get("takeover");
  if (!takeover) return;
  if (!item || !/^https?:\/\//i.test(item.url || "")) return;
  try {
    await chrome.downloads.cancel(item.id);
  } catch (e) {
    return;
  }
  const r = await sendDownload(item.url, null, item.filename || "");
  notifyResult(r, item.url);
});

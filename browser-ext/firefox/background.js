const HOST = "com.idmrs.host";

async function sendNative(msg) {
  try {
    const r = await browser.runtime.sendNativeMessage(HOST, msg);
    return r || { ok: false, message: "No response from IDM-RS" };
  } catch (e) {
    return { ok: false, message: String(e && e.message ? e.message : e) };
  }
}

async function collectCookies(url) {
  try {
    const list = await browser.cookies.getAll({ url });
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
    browser.notifications.create({
      type: "basic",
      iconUrl: "icon128.png",
      title,
      message,
    });
  } catch (e) {
    console.warn(title, message);
  }
}

browser.runtime.onInstalled.addListener(() => {
  browser.menus.create({
    id: "idmrs-link",
    title: "Download with IDM-RS",
    contexts: ["link", "image", "video", "audio"],
  });
  browser.menus.create({
    id: "idmrs-page",
    title: "Send this page to IDM-RS",
    contexts: ["page"],
  });
});

browser.menus.onClicked.addListener((info, tab) => {
  const url = info.linkUrl || info.srcUrl || info.pageUrl;
  sendDownload(url, tab).then((r) => notifyResult(r, url));
});

browser.runtime.onMessage.addListener((msg) => {
  if (msg && msg.type === "send") {
    return sendDownload(msg.url, msg.tab);
  }
  if (msg && msg.type === "status") {
    return browser.storage.local.get("takeover").then((v) => ({ takeover: !!v.takeover }));
  }
  return undefined;
});

browser.downloads.onCreated.addListener(async (item) => {
  const { takeover } = await browser.storage.local.get("takeover");
  if (!takeover) return;
  if (!item || !/^https?:\/\//i.test(item.url || "")) return;
  try {
    await browser.downloads.cancel(item.id);
  } catch (e) {
    return;
  }
  const r = await sendDownload(item.url, null, item.filename || "");
  notifyResult(r, item.url);
});

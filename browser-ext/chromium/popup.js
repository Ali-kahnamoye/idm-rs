let currentTab = null;

function setStatus(text, kind) {
  const el = document.getElementById("status");
  el.textContent = text || "";
  el.className = "status" + (kind ? " " + kind : "");
}

function send(msg) {
  return new Promise((resolve) => {
    chrome.runtime.sendMessage(msg, (r) => {
      if (chrome.runtime.lastError) resolve({ ok: false, message: chrome.runtime.lastError.message });
      else resolve(r || { ok: false, message: "No response" });
    });
  });
}

function pingHost() {
  return new Promise((resolve) => {
    chrome.runtime.sendNativeMessage("com.idmrs.host", { action: "ping" }, (r) => {
      if (chrome.runtime.lastError) resolve(false);
      else resolve(!!(r && r.ok));
    });
  });
}

async function doSend(url, filename) {
  setStatus("Sending…");
  const r = await send({ type: "send", url, tab: currentTab });
  if (r && r.ok) {
    setStatus("Queued in IDM-RS" + (r.message === "app started" ? " (app started)" : ""), "ok");
  } else {
    setStatus((r && r.message) || "Failed to reach IDM-RS", "err");
  }
}

document.addEventListener("DOMContentLoaded", async () => {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  currentTab = tab || null;
  const url = (currentTab && currentTab.url) || "";
  const el = document.getElementById("pageUrl");
  el.textContent = url || "No page";
  el.title = url;

  pingHost().then((ok) => {
    if (ok) document.getElementById("dot").classList.add("on");
  });

  document.getElementById("sendPage").addEventListener("click", () => {
    if (!url || !/^https?:/i.test(url)) {
      setStatus("This page has no downloadable http(s) URL", "err");
      return;
    }
    doSend(url, "");
  });

  const link = document.getElementById("link");
  link.addEventListener("keydown", (e) => {
    if (e.key === "Enter") document.getElementById("sendLink").click();
  });
  document.getElementById("sendLink").addEventListener("click", () => {
    const v = link.value.trim();
    if (!v) {
      setStatus("Paste a link first", "err");
      return;
    }
    doSend(v, "");
  });

  const t = document.getElementById("takeover");
  chrome.storage.local.get("takeover").then((v) => {
    t.checked = !!v.takeover;
  });
  t.addEventListener("change", () => {
    chrome.storage.local.set({ takeover: t.checked });
    setStatus(t.checked ? "Browser downloads will be sent to IDM-RS" : "Takeover disabled", "ok");
  });
});

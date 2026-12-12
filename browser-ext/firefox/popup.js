let currentTab = null;

function setStatus(text, kind) {
  const el = document.getElementById("status");
  el.textContent = text || "";
  el.className = "status" + (kind ? " " + kind : "");
}

async function doSend(url, filename) {
  setStatus("Sending…");
  let r;
  try {
    r = await browser.runtime.sendMessage({ type: "send", url, tab: currentTab });
  } catch (e) {
    r = { ok: false, message: String(e) };
  }
  if (r && r.ok) {
    setStatus("Queued in IDM-RS" + (r.message === "app started" ? " (app started)" : ""), "ok");
  } else {
    setStatus((r && r.message) || "Failed to reach IDM-RS", "err");
  }
}

async function pingHost() {
  try {
    const r = await browser.runtime.sendNativeMessage("com.idmrs.host", { action: "ping" });
    return !!(r && r.ok);
  } catch (e) {
    return false;
  }
}

document.addEventListener("DOMContentLoaded", async () => {
  const tabs = await browser.tabs.query({ active: true, currentWindow: true });
  currentTab = tabs[0] || null;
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
  const saved = await browser.storage.local.get("takeover");
  t.checked = !!saved.takeover;
  t.addEventListener("change", () => {
    browser.storage.local.set({ takeover: t.checked });
    setStatus(t.checked ? "Browser downloads will be sent to IDM-RS" : "Takeover disabled", "ok");
  });
});

# IDM 6.42 — structure review, and how IDM-RS maps to it

_Scope: the copy installed on this machine (`C:\Program Files (x86)\Internet Download Manager`,
`IDMan.exe` 6.42.63.2, Tonec Inc.). IDM is closed source, so this is a black-box review: the module
layout on disk, its help files, its stored artifacts and its observable behaviour. No IDM code was
copied; IDM-RS is an independent Rust implementation of the same workflow._

## 1. What IDM is made of

| Component | Role |
|---|---|
| `IDMan.exe` (~6 MB) | The whole GUI + transfer engine. One monolithic Win32 process; no separate service for ordinary downloads. |
| `idmBroker.exe` | Small broker used when IDM needs elevated rights (e.g. writing outside the user profile, registry integration). The main UI stays unelevated. |
| `idmIntegrator64.exe`, `idmbrbtn*.dll`, `IEMonitor.exe`, `IEGetAll.dll` | Browser/IE integration: adds "Download with IDM" menu entries, enumerates page links (GetAll), watches IE downloads. |
| `idmcchandler*.dll`, `IDMGCExt.crx`, `IDMEdgeExt.crx`, `idmmzcc.xpi` | Chrome/Edge/Firefox connectors. The native DLL is registered as a **native messaging host**; the extension forwards the URL + cookies to `IDMan.exe`. |
| `idmvs.dll` (Video Sniffer), `IDMVMPrs*.dll` | Detects media streams on a page and offers the floating "Download this video" panel. |
| `idmGrHlp.exe`, `grabber.chm` | Site grabber: crawls a site and mirrors selected file types. |
| `idmwfp*.sys/.inf` | A WFP network filter driver, installed optionally to catch downloads at the socket layer. |
| `IDMFType*.dat`, `idmftype.dll` | File-type database used for categories, icons and the "download all links of this type" feature. |
| `Languages\*.lng`, `*.chm` | ~50 UI translations and the help/tutorial/scheduler manuals. |
| `scheduler.chm` | Documents the scheduler: start/stop windows that drive the queue. |
| `license.txt`, `openssl-license.txt`, `libssl/libcrypto` | Licensing + OpenSSL for HTTPS. |

Two conclusions that matter for a rewrite:

1. **The value is the transfer engine + queue/UX, not the binary layout.** The browser plumbing is
   glue around a native-messaging/COM channel.
2. **State lives next to the data**, not in a database: partial files plus small metadata sidecars.
   That is why IDM survives crashes and reboots with its queue intact.

## 2. Observed feature set

Core engine
- HTTP/HTTPS and FTP downloads; segmented transfer over `Range` requests (default up to 32 parts).
- Pause/resume at byte granularity; resume after reboot; automatic retry/reconnect.
- Proxy support (HTTP/SOCKS), proxy lists, site-specific proxies; dial-up reconnect hooks.
- Global and per-download speed limiting.
- Queue with configurable simultaneous downloads; scheduler windows.
- Batch URL patterns (`file[001-100].zip`), "download all links" from a page.
- Categories by extension, per-category folders, custom file types.
- Clipboard/browser capture; shell integration; "download later" dialog.
- Integrity: file size verification; optional virus scan hook; MIME/extension checks.

UX conventions users expect
- A dense list with columns (file, status, size, speed, time left, description) and a toolbar.
- A bottom status bar with aggregate speed and a live transfer graph.
- A compact "Add URL" dialog with Save As, category, description, start-later controls.
- Options tree: General / Downloads / Connection / Proxy / Sites / File types / Scheduler.
- Tray icon + "start downloads on clipboard" toggle.

Common complaints (design targets for the rewrite)
- Dated Win32 UI, crowded dialogs, no HiDPI polish.
- Installer bundles extras; browser integration is invasive (native host + optional driver).
- No native multi-WAN/multi-interface pooling; proxy switching is manual.
- Scheduler UI is buried; speed limit is global only, hard to change quickly.

## 3. IDM-RS architecture (this project)

| IDM idea | IDM-RS implementation |
|---|---|
| Monolithic `IDMan.exe` | One Rust binary (~6 MB release), `eframe`/`egui` UI + Tokio engine in the same process. No installer, no driver, no browser host. |
| Segmented `Range` transfer | `engine::run_segment`: N workers, each owns a byte range, writes at absolute offsets with `seek_write`, retries with exponential backoff. |
| Resume metadata | `<file>.<created>.idmrs` sidecar (per-segment offsets, ETag, size) + `queue.json`; partial data in `<file>.<created>.idmrs.part`. |
| Queue + scheduler | `Manager` tick loop enforces `max_concurrent`, auto-start, and start/stop windows (crossing midnight supported). |
| Browser capture | Clipboard watcher + `--add <url>` CLI. Deliberately not a browser native-messaging host. |
| Proxy lists | "Network lanes": each lane = a reqwest client bound to a local adapter IP **or** an HTTP/SOCKS proxy. Segments are distributed round-robin across lanes, and retries rotate lanes. |
| Speed limiter | Lock-free token bucket shared by all workers; configurable in KB/s. |
| File types/categories | Extension → category map; optional per-category folders. |
| Batch patterns | `file[01-10].zip` expansion (max 1000 URLs). |
| Status bar graph | 60-second rolling sparkline of aggregate throughput. |

Deliberate non-goals (v1): FTP, site grabber, video sniffer, kernel driver, browser extensions,
Windows shell menu entries. The CLI `--add` is the integration surface instead.

## 4. File map

```
src/main.rs          CLI dispatch: GUI / --selftest / --shot / --demo
src/model.rs         Settings, Download, segments, history, persistence DTOs
src/engine/mod.rs    Manager: queue, scheduler, lanes, limiter, worker orchestration
src/engine/http.rs   Client/lane construction, probe (HEAD + Range 0-0), headers
src/util.rs          naming, categories, batch expansion, formatting, hashing
src/selftest.rs      local Range-capable HTTP server + 8 end-to-end tests
src/theme.rs         palette, fonts, vector icons, gradients, animation helpers
src/app.rs           egui UI: sidebar, header, stat cards, rows, dialogs, settings
```

## 5. Behavioural notes discovered while testing

- Servers often answer `HEAD` without `Accept-Ranges` but still honour `Range`; the probe therefore
  falls back to `GET Range: bytes=0-0` and reads `Content-Range` for the total size.
- Some servers return `200` to a range request. IDM-RS detects this and switches to a single stream
  instead of corrupting the file.
- Passing `If-Range` with the stored ETag prevents mixing bytes from two different revisions.
- Segment progress must be flushed to the sidecar on pause **and** periodically: a crash costs at
  most a few MB, never the whole file.
- Final files are only created by renaming the `.part` after all segments verify, so a visible file
  is always complete.

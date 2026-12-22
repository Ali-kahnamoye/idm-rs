# IDM-RS


A fast, lightweight, animated download manager for Windows, written in Rust.
An independent re-implementation of the classic IDM workflow — not a fork, not a wrapper, and it
contains no IDM code.

- Single portable `IDM-RS.exe` (~6 MB) — no installer, no runtime, no background service.
- Segmented downloads: 1–32 parallel `Range` connections per file.
- **Network lanes**: bind segments to different adapter IPs and/or HTTP/SOCKS proxies, so one
  download can use several internet connections at the same time.
- Pause/resume at byte granularity, including across app restarts and reboots.
- Retry with exponential backoff, lane rotation and `If-Range` validation.
- Queue with max concurrency, scheduler windows, speed limiter, categories, batch URL patterns,
  clipboard capture, SHA-256 verification.
- Browser integration: right-click **Download with IDM-RS** in Chrome/Edge, popup to send the current
  page or a pasted link, optional takeover of browser downloads.
- **YouTube tab** (v1.1.0): paste a link, pick a format up to 4K/8K and queue it — any duration, no
  length cap. IDM-RS drives `yt-dlp.exe` for the signed stream URLs and `ffmpeg` to mux DASH
  video+audio; progress, speed and ETA land in the same UI.
- **Drag and drop** (v1.2.0): drop one or many links (or a `.txt` / `.url` list) onto the window and a
  picker opens with a checkbox per link, **Select all**, and **Download selected**. A custom OLE drop
  target accepts browser link drags (text/URL formats) as well as files. Optional `--drop-file <path>`
  feeds the same picker for tests and scripts.
- Custom animated UI (eframe/egui, v1.3.0 polish): dark + light themes, ambient drifting glows,
  sliding nav, hover-reactive stat cards, focus rings on inputs/buttons, shimmering progress,
  segment map, live speed sparkline, toasts, modal transitions.

## Screenshots

![IDM-RS](docs/screenshots/ui.png)

| Add download | Settings |
|---|---|
| ![Add](docs/screenshots/ui_add.png) | ![Settings](docs/screenshots/ui_settings.png) |

## Build

Requirements: Rust stable with the MSVC toolchain, Visual Studio Build Tools + Windows SDK.

```bat
cd idm-rs
cargo build --release
copy target\release\IDM-RS.exe dist\IDM-RS.exe
```

## Run

```bat
dist\IDM-RS.exe
```

Command line:

| Flag | Meaning |
|---|---|
| `--add <url>` (or `--url`) | Queue a download and start it (repeatable; useful for browser buttons/scripts). |
| `--selftest` | Run the 10 self-tests (engine + helpers + drop-link parsing) against a local HTTP server; writes `selftest.log` and exits with a status code. |
| `--shot <file.png>` | Render the UI, save a screenshot, exit (used for visual QA). |
| `--demo` | Isolated demo profile with sample rows (temp data dir; never touches real downloads). |
| `--smoke <seconds>` | Close automatically after N seconds. |
| `--native-host` | Internal: native-messaging host mode used by the browser extension (stdio, length-prefixed JSON). |
| `--add-file <json>` | Internal: queue downloads from a JSON payload (used by the native host when the app is not running). |
| `--minimized` | Start minimized (used by the Windows Run key). |
| `--drop-file <path>` | Seed the dropped-links picker from a file (repeatable; for tests/automation). |
| `--yt-check <url>` | Probe a YouTube (or any yt-dlp supported) link and print title/duration/formats, then exit. |
| `--yt-get <url>` | Probe and download through the YouTube engine; combine with `--yt-dir <dir>`, `--yt-quality 1080`, `--yt-proxy http://127.0.0.1:10808`. |

Examples:

```bat
dist\IDM-RS.exe --add "https://example.com/big.iso"
dist\IDM-RS.exe --selftest
dist\IDM-RS.exe --demo --shot dist\ui.png --smoke 20
```

## Browser integration

`Register-Browser-Integration.ps1` (no admin required) writes the native-messaging host manifests and
registers the extension:

- **Chrome / Edge**: the extension is registered as an external extension and appears in
  `chrome://extensions` on the next browser start. Chrome's sideload policy shows it **disabled once**;
  flip its toggle on (one click) — non-Web-Store extensions cannot be auto-enabled without admin
  policy. After that: right-click a link → *Download with IDM-RS*, or use the toolbar popup.
- **Firefox**: the native host is registered, but Firefox release builds refuse unsigned XPIs.
  Run `Load-Firefox-Addon.bat` for a one-click temporary load, or sign
  `browser-ext/idmrs-firefox.xpi` at addons.mozilla.org for a permanent install.
- **Protocol**: `idmrs://add?url=...` is registered, so any shortcut or script can queue a download.

Extension sources: `browser-ext/chromium` (MV3) and `browser-ext/firefox` (MV2). The Chromium CRX is
signed with `browser-ext/key.pem`, which is **not** committed — it is a private key. Keep your own copy
if you want to publish future updates with the same extension ID.

## Where things live

- Settings/queue/history/log: `%APPDATA%\IDM-RS\`
  (`settings.json`, `queue.json`, `history.json`, `idm-rs.log`)
- Partial download: `<folder>\<name>.<created>.idmrs.part`
- Resume metadata: `<folder>\<name>.<created>.idmrs` (per-segment offsets, ETag, size)
- A visible final file is only produced by renaming the `.part` after every segment is verified.

## Network lanes (several connections at once)

Settings → *Network lanes* lists every non-loopback IPv4 adapter. Enable one or more; each becomes a
separate `reqwest` client bound to that source address (`ClientBuilder::local_address`). Proxy lanes
accept `http://host:port` and `socks5://host:port`. Segments are assigned round-robin across all
enabled lanes, and a failing segment retries on the next lane.

This works whenever Windows can route traffic through those adapters at the same time (Ethernet +
Wi-Fi, two Wi-Fi networks, VPN + LAN, mobile tethering + DSL). It cannot create bandwidth that the
routing table or the remote server does not allow.

## Testing

`--selftest` spins an in-process HTTP server (Range, latency, connection-drop and no-Range modes) and
verifies SHA-256 of every downloaded file:

1. segmented 8-connection download
2. pause + resume integrity
3. flaky connection retries
4. single-stream fallback (server without Range)
5. global speed limit timing
6. two network lanes
7. resume after a full app restart (queue restore)
8. live speed telemetry
9. helper functions (batch expansion, filename sanitising, formatting)

See `dist/selftest.log` for the last run.

## YouTube downloads

The **YouTube** page in the sidebar queues media that plain HTTP can't fetch:

1. Paste a watch link and press **Fetch info** — IDM-RS asks `yt-dlp` for the real formats
   (title, duration, every height the uploader provides, 2160p/4320p included).
2. Pick a quality, optionally *Audio only* (m4a) or burned-in subtitles, then **Download**.
3. Progress, speed, ETA and the final file path appear in the same animated UI.

Nothing is re-encoded: video and audio are downloaded as separate DASH streams and muxed by
`ffmpeg` into MP4, which is what makes 1080p+ possible. There is no duration limit — two, three,
six-hour videos work the same way, and partial files resume if the connection drops.

Two helper binaries are needed (they are intentionally *not* bundled in the repo):

| Binary | Where to get it | Where IDM-RS looks |
|---|---|---|
| `yt-dlp.exe` | github.com/yt-dlp/yt-dlp/releases/latest | next to `IDM-RS.exe`, on `PATH`, `%LOCALAPPDATA%\hermes\tools\yt-dlp\` |
| `ffmpeg.exe` | gyan.dev / BtbN builds | same folder as `yt-dlp.exe`, on `PATH` |

If YouTube is blocked on your network, put a proxy in the YouTube settings panel
(`http://127.0.0.1:10808` for v2rayN's mixed port, `socks5://...` also works) or pass `--yt-proxy`.

## Architecture

```
main.rs ──► app.rs (egui) ──► engine::Manager ──► engine::http (reqwest, lanes)
                 │                 │
                 │                 ├─ queue/scheduler/speed limiter
                 │                 └─ per-segment Tokio workers (seek_write)
                 └─ model.rs / util.rs / theme.rs
```

The UI polls lock-free atomics for progress and only takes short locks for structural changes.
Data is written with `seek_write` at absolute offsets, so no in-memory buffer per segment and no
post-download merge step.

## Limitations (v1)

- HTTP/HTTPS only (no FTP).
- No built-in stream extractor: YouTube/streaming sites need the external `yt-dlp.exe` sidecar.
- No site grabber or kernel driver.
- One file per task; no archive extraction.
- Windows-only (uses `seek_write`, `explorer.exe`, Segoe UI fonts).

`docs/IDM-ANALYSIS.md` documents the review of the installed IDM 6.42 build and the mapping to this
architecture.

## License

MIT for this implementation. "Internet Download Manager" is a product of Tonec Inc.; this project is
unaffiliated and ships no third-party code from it.

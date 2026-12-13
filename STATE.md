# IDM-RS — project state

Updated: 2026-12-13 07:00 (local)

## Status: v1.1.2 — audio + filename fixes for YouTube downloads

Two user-visible bugs fixed in both surfaces (IDM-RS tab and the گرنده web app):

1. **"Downloaded file has no sound"** — yt-dlp writes `Title [id].f298.mp4` (video only) before
   merging. Any picker that takes "newest file" or `glob()[0]` returns that fragment, so the user got
   a silent video. Both apps now skip `.fNNN.` intermediates, prefer the merged `.mp4`, and
   `ffprobe`-verify the audio track. If audio is still missing, `ensure_audio()` muxes the sibling
   audio stream (or re-fetches `-f ba`) with `ffmpeg -c copy -map 0:v:0 -map 1:a:0`.
2. **"File has no extension / some players refuse it"** — `.f298.mp4` is a double extension and a
   URL-only download has none. `clean_name()` strips the format id, and the engine now appends an
   extension derived from the response `Content-Type` (`util::ext_from_content_type`).

Also: `Yt::base_args` now passes `--js-runtimes node` (without it YouTube returns no usable formats
and the error surfaces as "Requested format is not available"), `--yt-cookies <browser>` was added to
the CLI, and the queue card shows resolution + `audio ok / no audio`.

Verified: `cargo test --bin IDM-RS` → 4/4 (intermediate detection, clean_name, content-type mapping);
Verified end-to-end on the reported video: `--yt-get qE2WAmloW0E --yt-quality 720 --yt-cookies firefox`
produced `STG vs Inks [qE2WAmloW0E].mp4` (1.227 GB) with streams `h264 1280x720` + `aac`; the
`.f298.mp4` fragment and the `.m4a.part` were merged away, leaving one clean file.

## Previous: v1.1.1 — YouTube tab added, shipped and verified

- Binary: `G:\overal\idm-rs\dist\IDM-RS.exe` (8.56 MB, icon + version info embedded)
- Source: `G:\overal\idm-rs\src\` (8 modules, ~5.6k lines; new `youtube.rs`)
- Docs: `README.md`, `README.fa.md`, `docs/IDM-ANALYSIS.md`, `docs/BROWSER-INTEGRATION.md`,
  `docs/TEST-REPORT.md`, `docs/CONTINUE-BROWSER-SETUP.md`, `docs/FIREFOX-SIGNING.md`
- Last self-test: 9/9 passed (`dist/selftest.log`) — after the v1.1.0 rebuild
- v1.1.0 headless check: `--yt-get` downloaded a 1080p file and `ffprobe` confirmed 1920x1080
- Screenshot of the new page: `docs/screenshots/ui_youtube.png` (made with `--demo --page youtube --shot`)

## What v1.1.0 adds

- `src/youtube.rs`: drives `yt-dlp.exe` as a child process (formats, DASH 4K/8K, any duration),
  parses `--progress-template` output into a `Job` list, kills on cancel, locates the finished file.
- Sidebar **YouTube** page: link box, *Fetch info* (title/duration/available heights), quality pills
  (2160p…480p, filtered by what the uploader offers), *Audio only*, *Subtitles*, queue cards with the
  same animated progress bar as the main page, plus its own settings (save folder, proxy, cookies).
- Proxy/cookies fields exist because YouTube is DNS/IP-blocked on Iranian networks; every yt-dlp call
  gets `--proxy <value>` and optionally `--cookies-from-browser`.
- New CLI verbs: `--yt-check <url>` (probe only), `--yt-get <url> [--yt-dir D] [--yt-quality 1080]
  [--yt-proxy URL]`. They exit before the GUI, so they work from scripts/QA.
- `--minimized` is parsed again (was lost when the source tail was rebuilt, see below) and applied in
  `update()` via `ViewportCommand::Minimized(true)`.

## Incident + recovery (read this before editing app.rs)

While integrating the YouTube page, `app.rs` was overwritten from a *truncated* read (~100K-char cap of
the read tool), losing the last ~850 lines. Recovery used:
`git show HEAD:src/app.rs` tail from line 1611 onward (identical region), then `--minimized` support
was re-implemented by hand. Everything compiles and the self-test passes, but any v1.0.1-only tweak
that lived inside the lost tail (page_settings tail, ui_add_dialog, ui_clipboard_bar, ui_toasts,
ui_delete_confirm, detect_adapters, make_icon, run) is only present if it also existed in v1.0.0.
**Rule: never rewrite a file from `read_file` output unless the read returned the whole file (check
`total_lines` / next_offset first). Prefer `patch` for edits.**

Re-verify these after any future change: `--minimized`, browser host registration, add-dialog, toasts.

## Rebuild

```bat
cd G:\overal\idm-rs
cargo build --release
copy target\release\IDM-RS.exe dist\IDM-RS.exe
dist\IDM-RS.exe --selftest
dist\IDM-RS.exe --demo --page youtube --shot docs\screenshots\ui_youtube.png --smoke 6
```

`build.rs` embeds `assets/idm-rs.ico` through `winresource`; if `rc.exe` is missing the build logs a
warning and continues without the icon.

Note: the release binary is a `windows_subsystem = "windows"` app, so `--yt-check/--yt-get` only print
when built **without** `--release` (`cargo build` → `target\debug\IDM-RS.exe`). A second instance
forwards to the running one over TCP 47823 and exits, so GUI QA runs need `--demo` (skips the listener).

## YouTube dependency locations

`youtube::Tools::detect` looks for `yt-dlp.exe` / `ffmpeg.exe` in: `%IDMRS_YTDLP_DIR%`, next to
`IDM-RS.exe`, `%LOCALAPPDATA%\hermes\tools\yt-dlp\`, `%LOCALAPPDATA%\hermes\tools\ffmpeg-*\bin\`,
`%USERPROFILE%\Desktop\YouTube-Downloader\`, then `PATH`. On this machine the first two hits are the
Hermes tool copies (`yt-dlp 2026.12.12`, ffmpeg 9.0.1).

## Architecture reminders

- `engine::Manager` owns the Tokio runtime, queue, scheduler, speed limiter and lanes.
- Workers write with `seek_write` at absolute offsets; progress is atomics, UI polls them.
- Resume state: `<file>.<created>.idmrs` sidecar + `<file>.<created>.idmrs.part`.
- `native.rs` is the browser host: `--native-host` (stdio framing) + TCP 47823 IPC + `idmrs://`.
- `youtube.rs` is deliberately outside `engine`: yt-dlp owns the transfer, so there is no segmented
  engine involvement (that is why YouTube jobs show a single progress bar, not a segment map).

## Browser integration state

- Chrome 158 / Edge 159: external extension registered in HKCU
  (`fnkhpkieelgmflgemmaonfippjjgadam`), native host registered. Installs on next browser start.
- Firefox 162 (default browser): native host registered; **unsigned XPI rejected** by Mozilla policy.
  `Load-Firefox-Addon.bat` loads it temporarily. Permanent install requires AMO signing.
- Protocol `idmrs://add?url=...` registered and tested.

## Open items (non-blocking)

1. Sign `browser-ext/idmrs-firefox.xpi` as an unlisted AMO add-on for permanent Firefox install.
2. Optional: code-sign `IDM-RS.exe` to avoid SmartScreen "unknown publisher".
3. Optional: bundle `yt-dlp.exe` with the release zip (currently a documented manual step).
4. Optional: site grabber, FTP, playlist/channel support in the YouTube page.

## Gotchas found while building

- egui 0.29 uses `f32` for `Margin` and `Rounding`; `ViewportCommand::Screenshot` takes no payload and
  the result arrives as `egui::Event::Screenshot { image, .. }`.
- `FontData::from_owned(...).into()` works whether the map stores `FontData` or `Arc<FontData>`.
- Release builds use `windows_subsystem = "windows"`; the self-test therefore writes `selftest.log`
  instead of relying on stdout.
- Windows `rename` fails while a file handle is open — the `.part` handle is dropped before finalizing.
- The ticker holds a `Weak<Manager>` so dropping the app Arc stops telemetry and lets `Drop` save the queue.
- `format!("bv*[height<={h}]+ba/b[height<={h}]")` fails on single-format sources (the `[height<=…]`
  filter drops formats with unknown height): always end the selector chain with a bare `/b`.
- A `--progress-template` of `download:##P|…` prints `NA` for `total_bytes_estimate` on direct HTTP
  files; treat non-numeric values as empty instead of formatting them.
- Second-instance forwarding means `--shot` silently does nothing while the app is already running;
  use `--demo` in QA scripts.

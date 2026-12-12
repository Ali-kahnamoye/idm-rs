# IDM-RS — project state

Updated: 2026-12-12 21:30 (local)

## Status: v1.0.0 shipped and verified

- Binary: `G:\overal\idm-rs\dist\IDM-RS.exe` (8.33 MB, icon + version info embedded)
- Source: `G:\overal\idm-rs\src\` (7 modules, ~4.5k lines)
- Docs: `README.md`, `README.fa.md`, `docs/IDM-ANALYSIS.md`, `docs/BROWSER-INTEGRATION.md`,
  `docs/TEST-REPORT.md`
- Last self-test: 9/9 passed (`dist/selftest.log`)
- Real downloads verified by SHA-256 against curl (numpy 18.9 MB, ripgrep 2.1 MB)

## Rebuild

```bat
cd G:\overal\idm-rs
cargo build --release
copy target\release\IDM-RS.exe dist\IDM-RS.exe
dist\IDM-RS.exe --selftest
```

`build.rs` embeds `assets/idm-rs.ico` through `winresource`; if `rc.exe` is missing the build logs a
warning and continues without the icon.

## Architecture reminders

- `engine::Manager` owns the Tokio runtime, queue, scheduler, speed limiter and lanes.
- Workers write with `seek_write` at absolute offsets; progress is atomics, UI polls them.
- Resume state: `<file>.<created>.idmrs` sidecar + `<file>.<created>.idmrs.part`.
- `native.rs` is the browser host: `--native-host` (stdio framing) + TCP 47823 IPC + `idmrs://`.

## Browser integration state

- Chrome 158 / Edge 159: external extension registered in HKCU
  (`fnkhpkieelgmflgemmaonfippjjgadam`), native host registered. Installs on next browser start.
- Firefox 162 (default browser): native host registered; **unsigned XPI rejected** by Mozilla policy.
  `Load-Firefox-Addon.bat` loads it temporarily. Permanent install requires AMO signing.
- Protocol `idmrs://add?url=...` registered and tested.

## Open items (non-blocking)

1. Sign `browser-ext/idmrs-firefox.xpi` as an unlisted AMO add-on for permanent Firefox install.
2. Optional: code-sign `IDM-RS.exe` to avoid SmartScreen "unknown publisher".
3. Optional: QoL features not in v1 — FTP, video sniffer, site grabber, browser host auto-update.

## Gotchas found while building

- egui 0.29 uses `f32` for `Margin` and `Rounding`; `ViewportCommand::Screenshot` takes no payload and
  the result arrives as `egui::Event::Screenshot { image, .. }`.
- `FontData::from_owned(...).into()` works whether the map stores `FontData` or `Arc<FontData>`.
- Release builds use `windows_subsystem = "windows"`; the self-test therefore writes `selftest.log`
  instead of relying on stdout.
- Windows `rename` fails while a file handle is open — the `.part` handle is dropped before finalizing.
- The ticker holds a `Weak<Manager>` so dropping the app Arc stops telemetry and lets `Drop` save the queue.

# Verification report — IDM-RS 1.0.0

Binary: `G:\overal\idm-rs\dist\IDM-RS.exe` (8,333,824 bytes, ProductName `IDM-RS`, embedded icon).
Build: `cargo build --release`, rustc 1.100.1 x86_64-pc-windows-msvc.

## 1. Engine self-test (release binary)

`IDM-RS.exe --selftest` → **9/9 passed** (log: `dist/selftest.log`, 2026-12-12 21:22).

| Test | Evidence |
|---|---|
| segmented 8-connection download | 6 segments, SHA-256 of 3,145,728-byte file matches |
| pause + resume integrity | paused at 786,432 B, resumed, hash matches |
| flaky connection retries | 6 retries, hash matches |
| single-stream fallback | server without Range, hash matches |
| global speed limit | 3 MiB at 1 MiB/s took 2.98 s |
| two network lanes | default + 127.0.0.1 lane, hash matches |
| resume after restart | 785,664 B restored from disk, hash matches |
| speed telemetry | task and total speed > 0, samples collected |
| helpers | batch `file[01-03].zip` → 3 URLs, sanitising, formatting |

## 2. Real HTTPS downloads (final binary)

| URL | Size | SHA-256 (IDM-RS vs curl) |
|---|---|---|
| `files.pythonhosted.org/.../numpy-2.1.0.tar.gz` | 18,868,922 B | `7dc90da0…9aaa2` = `7dc90da0…9aaa2` |
| `github.com/BurntSushi/ripgrep/releases/...zip` | 2,058,893 B | `d0f53402…b6e25a1` = `d0f53402…b6e25a1` |

History entries were written to `%APPDATA%\IDM-RS\history.json`, queue emptied, log line `completed`
present. Download took 6 s and 4 s respectively.

## 3. UI rendering

Screenshots captured by the app itself (`--shot`, frame after 1.4 s), 1525×1000:

- `dist/ui.png` — main list, stat cards, 3 rows, progress gradient, sidebar
- `dist/ui_add.png` — add dialog with URL, connections, save-to, advanced
- `dist/ui_settings.png` — engine settings, network lanes, adapter list

Layout was checked with Windows OCR (word bounding boxes): no overlapping or clipped text after fixes,
all labels present ("Show advanced", "Sort downloads into category folders"), dialog fits the window.

## 4. Browser integration

- Native host on the final binary: `ping` → `{"ok":true,"app":"idm-rs"}`, `add` → `{"ok":true,"message":"queued"}`, README.md downloaded (3,304 B).
- Chrome 158 and Edge 159 profiles: extension installed from the registry
  (`fnkhpkieelgmflgemmaonfippjjgadam`, location 3, version 1.0.0, `disable_reasons = 256`).
  Chrome's off-store sideload rule leaves it off until the user flips the toggle once; this cannot be
  automated without admin policy (Chrome 137+ also dropped `--load-extension`).
- Firefox 162 release: native host registered; unsigned XPI is rejected by Mozilla policy (verified:
  temporary-profile test with `xpinstall.signatures.required=false` still removed the add-on).
  `Load-Firefox-Addon.bat` performs the temporary load; signing at AMO enables a permanent install.

## 5. Known limits

- HTTP/HTTPS only, no FTP/video sniffer/site grabber.
- Multi-network is bounded by the OS routing table and the server's Range support.
- Firefox permanent extension install requires Mozilla signing; out of scope without account/credentials.

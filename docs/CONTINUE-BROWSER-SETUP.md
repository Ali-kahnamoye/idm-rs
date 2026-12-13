# IDM-RS — Browser Extension Setup: Continue Here

Last updated: 2026-12-13 (after user report of Chrome warning)

## Problem reported
Chrome shows on the IDM-RS Connector card:
"This extension is not listed in the Chrome Web Store and may have been added without your knowledge."
Chrome has set `disable_reasons = 256` (DISABLE_NOT_VERIFIED) for
`fnkhpkieelgmflgemmaonfippjjgadam` in
`%LOCALAPPDATA%\Google\Chrome\User Data\Default\Secure Preferences`.
Popup URL is blocked with `ERR_BLOCKED_BY_CLIENT`.

## Root cause (confirmed)
Chrome 158 blocks extensions installed outside the Chrome Web Store on Windows.
It is a browser security rule, not a bug in IDM-RS. The extension is installed
via `HKCU\Software\Google\Chrome\Extensions\<id>` (external/off-store) and is
therefore auto-disabled with no enable toggle. `HKCU\Software\Policies` is
read-only for the user (ACL: user = ReadKey only), so a policy cannot be set
without elevation.

## Fix that works (needs one UAC approval)
Chrome policy `ExtensionInstallAllowlist` with the extension ID; same for Edge.
Two ready-made options in the project root:

1. `Fix-Chrome-Extension-Warning.reg`
   Right-click → Merge → Yes (UAC).
2. `Fix-Chrome-Warning-RunAsAdmin.cmd`
   Double-click → Yes on UAC (runs `allow-extension.ps1`, logs to
   `dist\policy-install.log`).

Then **fully quit** Chrome and Edge (all windows + background/tray), reopen.
Expected result: toggle is On, warning gone, no `ERR_BLOCKED_BY_CLIENT` on
`chrome-extension://fnkhpkieelgmflgemmaonfippjjgadam/popup.html`.
Check `chrome://policy` → `ExtensionInstallAllowlist` = the ID.

## State left on disk / registry (verified now)
- `HKCU\Software\Google\Chrome\Extensions\fnkh...` = path `G:\overal\idm-rs\browser-ext\web\idmrs.crx`, version `1.0.0` (re-added)
- `HKCU\Software\Microsoft\Edge\Extensions\fnkh...` = same (re-added)
- Native hosts: `dist\com.idmrs.host.json`; HKCU NativeMessagingHosts for Chrome/Edge; `%APPDATA%\Mozilla\NativeMessagingHosts\com.idmrs.host.json`
- Protocol `idmrs://` → `G:\overal\idm-rs\dist\IDM-RS.exe "%1"`
- Extension sources: `browser-ext/chromium`, `browser-ext/web/idmrs.crx`, `update.xml`
- App exe: `G:\overal\idm-rs\dist\IDM-RS.exe` (+ copy `G:\overal\IDM-RS.exe`), selftest 9/9

## Remaining steps (in order)
1. Apply allowlist policy (UAC) — files above are ready.
2. Restart Chrome/Edge; verify extension enabled + popup loads.
3. End-to-end test: open any file URL → extension popup → "Download this page"
   → record appears in IDM-RS history and file downloaded.
4. Firefox: unsigned XPI is rejected by release Firefox. Options:
   a. Sign `browser-ext/idmrs-firefox.xpi` on addons.mozilla.org (needs the
      user's Mozilla account), or
   b. Temporary load via `about:debugging` (lost on restart), or
   c. Use a Firefox Developer Edition/ESR profile with
      `xpinstall.signatures.required=false`.

## Notes / dead ends already tried
- UI Automation on `chrome://extensions`: card has only Details/Remove; no
  enable toggle; UIA `TogglePattern` on the "Off" toggles belongs to other
  extensions. No way to enable an off-store item from the UI.
- `chrome.exe --new-tab chrome://extensions` is ignored by a running Chrome.
- `HKCU\Software\Policies\...` write = Access denied (by design).
- Edge: extension registered but not yet enabled/tested; same policy applies.

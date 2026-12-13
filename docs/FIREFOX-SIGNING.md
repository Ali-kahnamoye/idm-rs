# Firefox signing — status and steps

## Why
Release Firefox (162.0 here) only installs Mozilla-signed extensions. Tested and failed:
- `policies.json` `ExtensionSettings.force_installed` with a `file:///` unsigned XPI
- `policies.json` `Preferences` with `xpinstall.signatures.required=false`
Both are ignored by release builds; `xpinstall.signatures.required=false` only works on
Developer Edition / Nightly / ESR. The test policies were removed from
`C:\Program Files\Mozilla Firefox\distribution` afterwards (log: `dist/ff-policy-clean.log`).

## Chosen route (user): sign on addons.mozilla.org
1. User signs in at https://addons.mozilla.org/developers/addon/api/key/
2. Creates API credentials (JWT issuer + JWT secret).
3. Saves them to `G:\overal\idm-rs\amo-key.txt` (never sent through chat):
   ```
   issuer=user:XXXXX:YY
   secret=XXXXXXXX
   ```
4. Agent runs (Node 26 / npx available):
   ```
   npx --yes web-ext sign --source-dir browser-ext/firefox --artifacts-dir dist/firefox-signed \
     --api-key "$ISSUER" --api-secret "$SECRET" --channel unlisted
   ```
5. Result: `dist/firefox-signed/*.xpi` (signed). Install into Firefox:
   - easiest: open the signed XPI with Firefox and confirm "Add"
   - or force-install via `policies.json` `ExtensionSettings` with the signed file
6. Verify in `about:addons` and by opening the popup; native host manifest for Firefox is at
   `%APPDATA%\Mozilla\NativeMessagingHosts\com.idmrs.host.json` (extension id `idmrs@local`).

## App changes done alongside
- v1.0.1: new `--minimized` flag (window starts minimized; verified `IsIconic=true`).
- Startup: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\IDM-RS` =
  `"G:\overal\IDM-RS.exe" --minimized`
- exe rebuilt and tested: `--selftest` 9/9, copied to `G:\overal\IDM-RS.exe` and `dist\IDM-RS.exe`.

## If the user prefers no AMO account
- Install Firefox Developer Edition (per-user) and set `xpinstall.signatures.required=false`;
  unsigned XPI loads permanently there, but it is a separate browser/profile.

## Blocker hit on 2026-12-13
Firefox is signed into a Mozilla account but AMO has no session; clicking "Sign in" on
`accounts.mozilla.org` (email prefilled: alikmsa2@gmail.com) returns to a logged-out hub and
then to the sign-in page. Automated attempts triggered a "Client Challenge" page.
Credential entry (password / 2FA) must be done by the user; policy forbids the agent typing it.
Next: user logs in once in the open tab, then run web-ext sign + install.


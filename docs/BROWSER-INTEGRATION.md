# Browser integration

IDM-RS talks to the browser through a **native-messaging host** (the same mechanism IDM uses) and a
self-signed Chromium extension. Everything below is per-user (`HKCU`), no admin rights required.

## What was registered

| Piece | Location |
|---|---|
| Native host manifest (Chrome/Edge) | `dist\com.idmrs.host.json` + `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.idmrs.host`, `...\Microsoft\Edge\NativeMessagingHosts\com.idmrs.host` |
| Native host manifest (Firefox) | `%APPDATA%\Mozilla\NativeMessagingHosts\com.idmrs.host.json` |
| Chromium extension | `HKCU\Software\Google\Chrome\Extensions\<id>` and `...\Microsoft\Edge\Extensions\<id>` → `browser-ext\web\idmrs.crx`, version `1.0.0` |
| Protocol handler | `HKCU\Software\Classes\idmrs` → `"dist\IDM-RS.exe" "%1"` |
| Extension ID | `fnkhpkieelgmflgemmaonfippjjgadam` |

Re-run `Register-Browser-Integration.ps1` after moving the folder.

## How it works

```
extension  ──native message──►  IDM-RS.exe --native-host
                                      │  127.0.0.1:47823 (JSON line)
                                      ▼
                                 running IDM-RS window
                                      │
                                      └─ queue + segmented download
```

If the app is not running, the host writes a small JSON payload and starts `IDM-RS.exe --add-file`.
The app is single-instance: a second launch forwards its URLs to the running window on port 47823 and
exits, so the browser never opens duplicate windows.

The extension sends the URL, the tab URL as `Referer`, the cookie header collected with the `cookies`
permission, and `navigator.userAgent`. That is enough for most gated download links.

## Chrome / Edge

The extension is installed as an **external extension** from the registry. Verification on a clean
profile showed:

```
fnkhpkieelgmflgemmaonfippjjgadam  location 3 (external registry)  IDM-RS Connector 1.0.0
```

It appears in `chrome://extensions` on the next browser start. Chrome marks sideloaded (non-Web-Store)
extensions with `disable_reasons = 256` and leaves them switched off until the user enables them once;
Chrome 137+ also removed `--load-extension` for branded builds, and enterprise policy needs admin, so
this final toggle cannot be automated from a non-elevated session. `Open-Browser-Extensions.bat` opens
the right pages.

After enabling: the toolbar popup sends the current page or a pasted link, and the optional
**Take over browser downloads** switch cancels browser downloads and hands the URL to IDM-RS.

Context menu: right-click a link/image/video → **Download with IDM-RS**.

## Firefox (release channel)

Firefox 162 refuses unsigned XPIs and the enterprise-policy routes (`policies.json` in the install
directory, registry policies) need administrator rights, which this session does not have. The native
host is registered and ready, but Mozilla requires the add-on to be signed before it can be installed
permanently.

Options:

1. `Load-Firefox-Addon.bat` → *Load Temporary Add-on…* → pick `browser-ext\idmrs-firefox.xpi`
   (works until Firefox restarts).
2. Sign the XPI as an **unlisted** add-on at <https://addons.mozilla.org/developers/> (free), then
   install the signed file permanently.
3. Use the `idmrs://add?url=...` protocol from a shortcut/bookmarklet in the meantime.

## Testing the native host

```bat
IDM-RS.exe --native-host
```

The protocol is 4-byte little-endian length + UTF-8 JSON in both directions:

```json
{"action":"add","url":"https://example.com/file.zip","referer":"https://example.com/","cookie":"a=b","user_agent":"…"}
```

Verified with the final release binary: `ping` → `{"ok":true,"app":"idm-rs"}`, `add` → `queued`, and
the file completed with a matching SHA-256.

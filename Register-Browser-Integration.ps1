# Re-registers the IDM-RS browser integration (no admin required).
# Run this again if you move the IDM-RS folder or reinstall the app.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$exe = Join-Path $root "dist\IDM-RS.exe"
$crx = Join-Path $root "browser-ext\web\idmrs.crx"
$extId = "fnkhpkieelgmflgemmaonfippjjgadam"

if (-not (Test-Path $exe)) { throw "IDM-RS.exe not found at $exe" }
if (-not (Test-Path $crx)) { throw "Extension CRX not found at $crx" }

# --- native messaging host manifest (Chrome + Edge) ---
$manifest = Join-Path $root "dist\com.idmrs.host.json"
$obj = [ordered]@{
  name = "com.idmrs.host"
  description = "IDM-RS download manager native host"
  path = $exe
  type = "stdio"
  allowed_origins = @("chrome-extension://$extId/")
}
$obj | ConvertTo-Json -Depth 5 | Set-Content -Path $manifest -Encoding UTF8

function Set-Default($path, $value) {
  New-Item -Path $path -Force | Out-Null
  Set-Item -Path $path -Value $value
}

Set-Default "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.idmrs.host" $manifest
Set-Default "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.idmrs.host" $manifest

# --- external extension registration (installs on next browser start) ---
foreach ($base in @("HKCU:\Software\Google\Chrome\Extensions", "HKCU:\Software\Microsoft\Edge\Extensions")) {
  $key = Join-Path $base $extId
  New-Item -Path $key -Force | Out-Null
  Set-ItemProperty -Path $key -Name "path" -Value $crx
  Set-ItemProperty -Path $key -Name "version" -Value "1.0.0"
}

# --- idmrs:// protocol handler ---
Set-Default "HKCU:\Software\Classes\idmrs" "URL:IDM-RS Protocol"
New-Item -Path "HKCU:\Software\Classes\idmrs" -Force | Out-Null
Set-ItemProperty -Path "HKCU:\Software\Classes\idmrs" -Name "URL Protocol" -Value ""
Set-Default "HKCU:\Software\Classes\idmrs\shell\open\command" ('"' + $exe + '" "%1"')

# --- Firefox native messaging host ---
$ffDir = Join-Path $env:APPDATA "Mozilla\NativeMessagingHosts"
New-Item -ItemType Directory -Path $ffDir -Force | Out-Null
$ff = [ordered]@{
  name = "com.idmrs.host"
  description = "IDM-RS download manager native host"
  path = $exe
  type = "stdio"
  allowed_extensions = @("idmrs@local")
}
$ff | ConvertTo-Json -Depth 5 | Set-Content -Path (Join-Path $ffDir "com.idmrs.host.json") -Encoding UTF8

Write-Host ""
Write-Host "Browser integration registered:"
Write-Host "  Chrome / Edge : closes the loop on next browser start (external extension)."
Write-Host "  Firefox       : native host ready. unsigned XPI must be loaded once (Mozilla signing policy)."
Write-Host "  Protocol      : idmrs://add?url=... is registered."

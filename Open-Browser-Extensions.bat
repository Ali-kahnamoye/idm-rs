@echo off
echo.
echo  IDM-RS browser extension
echo  ------------------------
echo  Chrome / Edge : the extension is already registered. Flip its toggle ON once
echo                  (Chrome blocks non-Web-Store sideloads until you do).
echo  Firefox       : release builds require a signed XPI; this opens the temporary loader.
echo.
start "" chrome.exe "chrome://extensions"
timeout /t 1 >nul
start "" msedge.exe "edge://extensions"
timeout /t 1 >nul
start "" firefox.exe "about:debugging#/runtime/this-firefox"
echo.
echo  Firefox: click "Load Temporary Add-on..." and pick idmrs-firefox.xpi
echo  (opened in Explorer next).
start "" explorer.exe /select,"%~dp0browser-ext\idmrs-firefox.xpi"
echo.
pause

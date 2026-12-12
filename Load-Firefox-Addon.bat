@echo off
echo.
echo  Firefox blocks unsigned extensions on the release channel.
echo  This one-click loader opens the right page; pick idmrs-firefox.xpi.
echo.
start "" firefox.exe "about:debugging#/runtime/this-firefox"
start "" explorer.exe /select,"%~dp0browser-ext\idmrs-firefox.xpi"
echo  1) Click "Load Temporary Add-on..."
echo  2) Select idmrs-firefox.xpi from the window that just opened.
echo.
echo  For a permanent install, the XPI must be signed at addons.mozilla.org.
pause

@echo off
setlocal
cd /d "%~dp0.." || exit /b 1
if exist dist\DeskKitePreview.exe exit /b 2
if not exist dist mkdir dist
copy target\debug\dk-desktop.exe dist\DeskKitePreview.exe || exit /b 1
copy .tools\engine\target\debug\librustdesk.dll dist\dk_engine.dll || exit /b 1
copy LICENSE dist\LICENSE.txt || exit /b 1
cd dist
python "..\installer\windows-setup.py" || exit /b 1
echo Verifying fresh install, upgrade and rollback
.\DeskKite-2-Preview-x64-setup.exe --self-test 2>&1
if errorlevel 1 exit /b %errorlevel%
echo Verifying portable files and writing their receipt
.\DeskKite-2-Preview-x64-setup.exe --portable-receipt 2>&1
if errorlevel 1 exit /b %errorlevel%
tar.exe -a -cf DeskKite-2-Preview-x64.zip DeskKitePreview.exe dk_engine.dll LICENSE.txt .deskkite-preview-install || exit /b 1
echo Windows Preview packaging verified

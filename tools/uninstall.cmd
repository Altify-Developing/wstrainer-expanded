@echo off
rem worldsmith uninstaller: removes worldsmith.dll from every launcher's mods folder. Your settings
rem (the worldsmith folder next to it) are kept unless you delete them yourself.
setlocal
title worldsmith uninstaller
echo.
set "FOUND=0"
for %%L in (darner victory) do (
  if exist "%LOCALAPPDATA%\%%L\mods\worldsmith.dll" (
    del /f "%LOCALAPPDATA%\%%L\mods\worldsmith.dll" && echo   [OK] Removed from %%L && set "FOUND=1"
  )
)
if "%FOUND%"=="0" echo   worldsmith is not installed.
echo.
pause

@echo off
rem worldsmith installer: copies worldsmith.dll into the mods folder of every launcher it finds
rem (Darner, VIctory and its forks), creating the mods folder when it is missing. Safe to run again
rem to update. Nothing else on the PC is changed.
setlocal enabledelayedexpansion
title worldsmith installer
set "DLL=%~dp0worldsmith.dll"
echo.
echo   ==============================
echo     worldsmith installer
echo   ==============================
echo.
if not exist "%DLL%" (
  echo   worldsmith.dll was not found next to this file.
  echo   Download worldsmith.dll into the same folder as Install.cmd ^(your Downloads folder^), then run it again.
  echo.
  pause
  exit /b 1
)
set "COUNT=0"
for %%L in (darner victory) do (
  if exist "%LOCALAPPDATA%\%%L\" (
    if not exist "%LOCALAPPDATA%\%%L\mods\" mkdir "%LOCALAPPDATA%\%%L\mods"
    copy /y "%DLL%" "%LOCALAPPDATA%\%%L\mods\worldsmith.dll" >nul
    if errorlevel 1 (
      echo   [!] Could not copy into %LOCALAPPDATA%\%%L\mods
      echo       Close the game first, then run this again.
    ) else (
      echo   [OK] Installed for %%L:  %LOCALAPPDATA%\%%L\mods\worldsmith.dll
      set /a COUNT+=1
    )
  )
)
echo.
if "!COUNT!"=="0" (
  echo   No launcher folder was found in %LOCALAPPDATA%.
  echo   Start your launcher ^(Darner or VIctory^) once, close it, then run Install.cmd again.
  echo   Or copy worldsmith.dll by hand into your launcher's mods folder.
) else (
  echo   Done. Start the game and press F8 to open the menu.
)
echo.
pause

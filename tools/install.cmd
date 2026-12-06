@echo off
rem worldsmith installer: copies worldsmith.dll into the mods folder of every launcher it finds
rem (Darner in each place it keeps its home, VIctory and its forks incl. ReVictory, Larp), creating the
rem mods folder when it is missing. Safe to run again to update. Settings live in one place for every
rem launcher (%LOCALAPPDATA%\worldsmith). Nothing else on the PC is changed.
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
set "FAIL=0"

rem Darner keeps its home in DARNER_HOME, else %LOCALAPPDATA%\darner, else (when that cannot be
rem written) %USERPROFILE%\AppData\LocalLow\darner.
if defined DARNER_HOME if /i not "%DARNER_HOME%"=="%LOCALAPPDATA%\darner" call :mods "%DARNER_HOME%" "Darner (DARNER_HOME)"
call :mods "%LOCALAPPDATA%\darner" "Darner"
call :mods "%USERPROFILE%\AppData\LocalLow\darner" "Darner (LocalLow)"
rem VIctory and the forks that keep their home under another name ending in "victory" (ReVictory: revictory).
for /d %%F in ("%LOCALAPPDATA%\*victory") do call :mods "%%~fF" "%%~nxF"
if exist "%LOCALAPPDATA%\victory-side\" for /d %%F in ("%LOCALAPPDATA%\victory-side\*") do call :mods "%%~fF\victory" "VIctory fork %%~nxF"
call :mods "%LOCALAPPDATA%\larp" "Larp"

echo.
if "!COUNT!"=="0" (
  echo   No launcher folder was found.
  echo   Start your launcher ^(Darner, VIctory or Larp^) once, close it, then run Install.cmd again.
  echo   Or copy worldsmith.dll by hand into your launcher's mods folder.
) else if not "!FAIL!"=="0" (
  echo   Some copies failed: close the game and the launcher, then run Install.cmd again.
) else (
  echo   Done. Start the game and press F8 to open the menu.
)
echo.
pause
exit /b 0

rem :mods <launcher home> <name>: into <home>\mods when the launcher has been run here.
:mods
if not exist "%~1\" exit /b 0
set "H=%~1"
set "N=%~2"
if not exist "!H!\mods\" mkdir "!H!\mods" 2>nul
copy /y "%DLL%" "!H!\mods\worldsmith.dll" >nul 2>nul
if errorlevel 1 (
  echo   [^^!] Could not copy into !H!\mods ^(game still running?^)
  set /a FAIL+=1
) else (
  echo   [OK] !N!:  !H!\mods\worldsmith.dll
  set /a COUNT+=1
)
exit /b 0

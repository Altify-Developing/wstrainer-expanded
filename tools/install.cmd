@echo off
rem worldsmith installer: copies worldsmith.dll into the mods folder of every launcher it finds
rem (Darner in each place it keeps its home, VIctory and its forks incl. ReVictory, Larp), creating the
rem mods folder when it is missing. Safe to run again to update. Settings live in one place for every
rem launcher (%LOCALAPPDATA%\worldsmith). Nothing else on the PC is changed.
setlocal enabledelayedexpansion
title worldsmith installer
set "DLL=%~dp0worldsmith.dll"
set "PROXY=%~dp0winmm.dll"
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

rem CNF Larp has no mods folder: drop winmm.dll next to larp.exe, which the game loads on its own.
rem Pass its folder (or drag it onto Install.cmd), or keep this folder inside the CNF Larp folder.
call :cnf "%~1"
call :cnf "%~dp0."
call :cnf "%~dp0.."

echo.
if "!COUNT!"=="0" (
  echo   No launcher folder was found.
  echo   Start your launcher ^(Darner, VIctory or Larp^) once, close it, then run Install.cmd again.
  echo   Or copy worldsmith.dll by hand into your launcher's mods folder.
  echo   CNF Larp: drag its folder onto Install.cmd, or copy winmm.dll next to larp.exe.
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

rem :cnf <folder>: when a larp.exe sits in <folder> (or <folder>\bin), set worldsmith up beside it.
:cnf
if "%~1"=="" exit /b 0
if exist "%~1\larp.exe" call :into "%~1"
if exist "%~1\bin\larp.exe" call :into "%~1\bin"
exit /b 0

rem :into <folder holding larp.exe>: prefer an existing DLL loader's plugin folder (coexist, never
rem clobber it); else drop our own winmm proxy, but never over a winmm.dll that is not ours.
:into
set "B=%~1"
rem A LarpCity-style build loads every DLL in its own mods\ folder (beside larp.exe, or at the larp
rem root when larp.exe sits in bin\). Prefer it: native loading, no proxy, cleanest.
set "M="
if exist "%B%\mods\" set "M=%B%\mods"
if not defined M for %%I in ("%B%") do if /i "%%~nxI"=="bin" if exist "%B%\..\mods\" set "M=%B%\..\mods"
if defined M (
  copy /y "%DLL%" "!M!\worldsmith.dll" >nul 2>nul
  if errorlevel 1 ( echo   [^^!] Could not copy into !M! ^(game running?^)& set /a FAIL+=1 ) else ( echo   [OK] larp mods folder:  !M!\worldsmith.dll& set /a COUNT+=1 )
  exit /b 0
)
rem A community winmm proxy loader (e.g. VI-DLL-Loader) makes a DLL_Loader\ folder beside the exe
rem and loads every .dll in DLL_Loader\dlls\. Install worldsmith as one of its plugins.
if exist "%B%\DLL_Loader\" (
  if not exist "%B%\DLL_Loader\dlls\" mkdir "%B%\DLL_Loader\dlls" 2>nul
  copy /y "%DLL%" "%B%\DLL_Loader\dlls\worldsmith.dll" >nul 2>nul
  if errorlevel 1 ( echo   [^^!] Could not copy into %B%\DLL_Loader\dlls ^(game running?^)& set /a FAIL+=1 ) else ( echo   [OK] CNF Larp ^(via DLL loader^):  %B%\DLL_Loader\dlls\worldsmith.dll& set /a COUNT+=1 )
  exit /b 0
)
rem An existing winmm.dll that is not ours: another loader or a real winmm. Leave it untouched.
if exist "%B%\winmm.dll" (
  call :isours "%B%\winmm.dll"
  if errorlevel 1 (
    echo   [^^!] CNF Larp: %B%\winmm.dll is already there and is not worldsmith's - left as is.
    echo       It looks like another loader. Put worldsmith.dll in its own folder instead
    echo       ^(a mods\ or DLL_Loader\dlls\ folder beside larp.exe^), not over winmm.dll.
    set /a FAIL+=1
    exit /b 0
  )
)
if not exist "%PROXY%" exit /b 0
copy /y "%PROXY%" "%B%\winmm.dll" >nul 2>nul
if errorlevel 1 ( echo   [^^!] Could not copy into %B% ^(game running?^)& set /a FAIL+=1 ) else ( echo   [OK] CNF Larp:  %B%\winmm.dll& set /a COUNT+=1 )
exit /b 0

rem :isours <file>: exit 0 if it is a worldsmith DLL (carries the NOTICE marker), 1 otherwise.
:isours
findstr /m /c:"worldsmith by worldsmithh" "%~1" >nul 2>nul
exit /b %errorlevel%

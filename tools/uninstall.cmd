@echo off
rem worldsmith uninstaller: removes worldsmith.dll from every launcher's mods folder. Your settings,
rem saved positions and log (%LOCALAPPDATA%\worldsmith) are kept unless you delete that folder yourself.
setlocal enabledelayedexpansion
title worldsmith uninstaller
echo.
set "FOUND=0"
if defined DARNER_HOME call :mods "%DARNER_HOME%"
call :mods "%LOCALAPPDATA%\darner"
call :mods "%USERPROFILE%\AppData\LocalLow\darner"
for /d %%F in ("%LOCALAPPDATA%\*victory") do call :mods "%%~fF"
if exist "%LOCALAPPDATA%\victory-side\" for /d %%F in ("%LOCALAPPDATA%\victory-side\*") do call :mods "%%~fF\victory"
call :mods "%LOCALAPPDATA%\larp"
rem CNF Larp: remove the winmm proxy beside larp.exe (same spots Install.cmd checks).
call :cnf "%~1"
call :cnf "%~dp0."
call :cnf "%~dp0.."
if "!FOUND!"=="0" echo   worldsmith is not installed.
echo.
echo   Settings kept in %LOCALAPPDATA%\worldsmith ^(delete that folder to remove them too^).
echo.
pause
exit /b 0

:mods
set "H=%~1"
if not exist "!H!\mods\worldsmith.dll" exit /b 0
del /f "!H!\mods\worldsmith.dll" >nul 2>nul
if exist "!H!\mods\worldsmith.dll" (echo   [^^!] Could not remove !H!\mods\worldsmith.dll ^(game still running?^)) else (echo   [OK] Removed !H!\mods\worldsmith.dll& set /a FOUND+=1)
exit /b 0

:cnf
if "%~1"=="" exit /b 0
if exist "%~1\larp.exe" call :into "%~1"
if exist "%~1\bin\larp.exe" call :into "%~1\bin"
exit /b 0

:into
set "B=%~1"
rem worldsmith in a LarpCity-style mods\ folder (beside larp.exe or at the larp root).
set "M="
if exist "%B%\mods\worldsmith.dll" set "M=%B%\mods"
if not defined M for %%I in ("%B%") do if /i "%%~nxI"=="bin" if exist "%B%\..\mods\worldsmith.dll" set "M=%B%\..\mods"
if defined M (
  call :isours "!M!\worldsmith.dll"
  if not errorlevel 1 (
    del /f "!M!\worldsmith.dll" >nul 2>nul
    if exist "!M!\worldsmith.dll" (echo   [^^!] Could not remove !M!\worldsmith.dll ^(game running?^)) else (echo   [OK] Removed !M!\worldsmith.dll& set /a FOUND+=1)
  )
)
rem worldsmith installed as a DLL-loader plugin (only if it carries our marker, never another DLL).
if exist "%B%\DLL_Loader\dlls\worldsmith.dll" (
  call :isours "%B%\DLL_Loader\dlls\worldsmith.dll"
  if not errorlevel 1 (
    del /f "%B%\DLL_Loader\dlls\worldsmith.dll" >nul 2>nul
    if exist "%B%\DLL_Loader\dlls\worldsmith.dll" (echo   [^^!] Could not remove %B%\DLL_Loader\dlls\worldsmith.dll ^(game running?^)) else (echo   [OK] Removed %B%\DLL_Loader\dlls\worldsmith.dll& set /a FOUND+=1)
  )
)
rem Our own winmm proxy: only remove a winmm.dll that is worldsmith's, never another loader's.
if exist "%B%\winmm.dll" (
  call :isours "%B%\winmm.dll"
  if not errorlevel 1 (
    del /f "%B%\winmm.dll" >nul 2>nul
    if exist "%B%\winmm.dll" (echo   [^^!] Could not remove %B%\winmm.dll ^(game running?^)) else (echo   [OK] Removed %B%\winmm.dll& set /a FOUND+=1)
  )
)
exit /b 0

rem :isours <file>: exit 0 if it is a worldsmith DLL (carries the NOTICE marker), 1 otherwise.
:isours
findstr /m /c:"worldsmith by worldsmithh" "%~1" >nul 2>nul
exit /b %errorlevel%

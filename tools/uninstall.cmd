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

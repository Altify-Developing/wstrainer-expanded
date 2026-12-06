@echo off
rem worldsmith for a launcher with no mods folder (the CNF build of Larp): run this, then start the
rem game as usual (series-x.cmd). It waits for larp.exe and loads worldsmith.dll from this folder
rem into it. Run it again for each game start. Another launcher: cnf-larp-inject.cmd <its exe name>.
title worldsmith for CNF Larp
set "P=%~1"
if "%P%"=="" set "P=larp"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0cnf-larp-inject.ps1" -Process "%P%"
pause

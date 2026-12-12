@echo off
rem Double-click to start the HashKineticOS preview.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0run.ps1" %*
if errorlevel 1 pause

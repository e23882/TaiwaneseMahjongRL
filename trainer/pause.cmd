@echo off
if not exist "%~dp0..\runs\main" mkdir "%~dp0..\runs\main"
type nul > "%~dp0..\runs\main\PAUSE"
echo Paused. Training stops within a few seconds.
timeout /t 3 >nul

@echo off
if exist "%~dp0..\runs\main\PAUSE" del "%~dp0..\runs\main\PAUSE"
echo Resumed. If the training window is closed, run train.cmd.
timeout /t 3 >nul

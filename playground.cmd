@echo off
cd /d "%~dp0"
set "URL=http://127.0.0.1:8016/"

netstat -ano | findstr "LISTENING" | findstr ":8016 " >nul
if not errorlevel 1 (
  echo Playground is already running. Opening %URL%
  start "" "%URL%"
  ping -n 4 127.0.0.1 >nul
  exit /b 0
)

if not exist "target\release\playground.exe" (
  echo target\release\playground.exe not found.
  echo Build it first:  cargo build --release -p playground
  pause
  exit /b 1
)

echo Starting playground at %URL%
echo Close this window to stop the website. Training is not affected.
start "" /min cmd /c "ping -n 3 127.0.0.1 >nul & start "" %URL%"
"target\release\playground.exe" 8016
echo.
echo Playground stopped.
pause

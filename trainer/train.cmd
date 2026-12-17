@echo off
chcp 65001 >nul
cd /d "%~dp0"
if not exist ".venv\Scripts\python.exe" (
  echo Python environment not found. See README.md, section "Training".
  pause
  exit /b 1
)
".venv\Scripts\python.exe" -X utf8 -m mahjong_rl.supervise
pause

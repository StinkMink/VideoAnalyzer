@echo off
setlocal
cd /d "%~dp0"
where cargo >nul 2>&1
if errorlevel 1 (
  echo Cargo was not found. Install Rust or open a terminal with Cargo on PATH.
  goto :fail
)
cargo build --release
if errorlevel 1 goto :fail
if not exist "target\release\visor-regions.json" (
  copy /Y "src\visor-regions.json" "target\release\visor-regions.json" >nul
  if errorlevel 1 goto :fail
)
echo Build ready in target\release
pause
exit /b 0
:fail
echo.
echo Build failed. Please copy the error above or take a screenshot.
pause
exit /b 1

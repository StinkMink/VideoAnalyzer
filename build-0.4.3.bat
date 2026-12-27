@echo off
setlocal
cd /d "%~dp0"
cargo build --release
if errorlevel 1 exit /b 1
if not exist "target\release" exit /b 1
copy /Y "src\visor-regions.json" "target\release\visor-regions.json" >nul
if errorlevel 1 exit /b 1
echo Build 0.4.4 ready in target\release
endlocal

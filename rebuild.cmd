@echo off
cd /d "%~dp0"
cargo build --release --locked
if errorlevel 1 goto failed
copy /y "target\release\vedro-build.exe" "vedro build.exe"
if errorlevel 1 goto failed
echo Done: vedro build.exe
pause
exit /b 0
:failed
echo Build failed. Check the log above and close vedro build before rebuilding.
pause
exit /b 1

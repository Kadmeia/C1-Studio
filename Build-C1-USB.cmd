@echo off
setlocal
cd /d "%~dp0" || goto fail
call windows\env.cmd || goto fail
call windows\usb\build.cmd || goto fail
set "file=%CD%\dist\C1-Studio-USB-HR8-x64.exe"
if not exist "%file%" goto fail
echo Ready: "%file%"
if /i not "%~1"=="ci" explorer.exe /select,"%file%"
exit /b 0
:fail
echo Build failed. Check Rust MSVC, Visual Studio C++ tools, Windows SDK and Inno Setup 6.
echo See the Windows USB instructions in README.md.
if /i not "%~1"=="ci" pause
exit /b 1

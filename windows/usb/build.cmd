@echo off
setlocal
set "RUST_MIN_STACK=8388608"
if not exist target\usb mkdir target\usb
call windows\app\build.cmd usb || exit /b 1
cargo test --release --locked --manifest-path windows\app\Cargo.toml --features usb --target-dir target\app -- --test-threads=1 || exit /b 1
cargo rustc --release --locked --manifest-path windows\obs\Cargo.toml --lib -- -C target-feature=+crt-static || exit /b 1
if "%~1"=="check" exit /b 0
set "package=target\USBip-0.9.8.1-x64.exe"
if not exist "%package%" (
  curl.exe -fsSL --retry 3 https://github.com/vadimgrn/usbip-win2/releases/download/v.0.9.8.1/USBip-0.9.8.1-x64.exe -o "%package%.part" || exit /b 1
  move /y "%package%.part" "%package%" >nul || exit /b 1
)
powershell.exe -NoProfile -Command "$ErrorActionPreference='Stop'; $env:PSModulePath=$PSHOME+'\Modules'; if ((Get-FileHash '%package%').Hash -ne '38cad6d4432b52d5bb9409d9ad03b72fdffc4ada4cd3a48fbeca1a2752a8518a' -or (Get-AuthenticodeSignature '%package%').Status -ne 'Valid') {exit 1}" || exit /b 1
set "compiler=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not exist "%compiler%" set "compiler=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
"%compiler%" windows\usb\setup.iss
exit /b %errorlevel%

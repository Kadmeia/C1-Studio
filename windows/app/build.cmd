@echo off
setlocal
if not exist target\usb mkdir target\usb
pushd windows
rc /nologo /fo ..\target\usb\studio.res studio.rc || exit /b 1
popd
cargo rustc --locked --release --manifest-path windows\app\Cargo.toml --bin C1Studio --target-dir target\app --features usb -- -C target-feature=+crt-static -C "link-arg=%CD%\target\usb\studio.res" -C link-arg=/STACK:8388608 || exit /b 1
copy /y target\app\release\C1Studio.exe target\usb\ || exit /b 1
start /wait "" "target\usb\C1Studio.exe" --test
if errorlevel 1 exit /b 1
exit /b 0

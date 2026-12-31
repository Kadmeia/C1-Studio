set -eu
export PATH="$(dirname "$(rustup which rustc)"):$PATH"
export MACOSX_DEPLOYMENT_TARGET=13.0
D="$PWD/stage/Library/Audio/Plug-Ins/HAL/C1Microphone.driver"
T="$PWD/target/c1hal"
mkdir -p "$D/Contents/MacOS" "$T"
cp mac/hal/Info.plist "$D/Contents/"
for cpu in arm64 x86_64; do
  r=$cpu
  if [ "$cpu" = arm64 ]; then r=aarch64; fi
  rustc --edition 2021 --target "$r-apple-darwin" --crate-type staticlib -O -C panic=abort --remap-path-prefix "$HOME=/builder" mac/hal/driver.rs -o "$T/$cpu.a"
  rustc --edition 2021 --target "$r-apple-darwin" -O mac/hal/check.rs -o "$T/check-$cpu"
  clang -arch "$cpu" -bundle -Wl,-dead_strip,-u,_C1Factory,-exported_symbol,_C1Factory "$T/$cpu.a" -framework CoreFoundation -o "$T/$cpu"
done
lipo -create "$T/arm64" "$T/x86_64" -output "$D/Contents/MacOS/C1Microphone"
codesign -fs - "$D"
codesign --verify --deep --strict "$D"
lipo -create "$T/check-arm64" "$T/check-x86_64" -output "$T/check"
"$T/check" "$D"

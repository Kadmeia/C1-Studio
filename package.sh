set -eu
mkdir -p dist
pkg=dist/C1-Studio-1.0.pkg
D=$(mktemp -d "$PWD/verify.XXXXXX")
pkgbuild --root stage --component-plist components.plist --identifier io.github.Kadmeia.C1Studio.pkg --version 1.0 --install-location / "$D/Studio.pkg"
productbuild --distribution mac/Distribution.xml --package-path "$D" "$D/result.pkg"
pkgutil --expand-full "$D/result.pkg" "$D/unpacked"
P="$D/unpacked/Studio.pkg/Payload"
A="$P/Applications/C1 Studio.app"
H="$P/Library/Audio/Plug-Ins/HAL/C1Microphone.driver"
plutil -lint "$P/Library/LaunchAgents/io.github.Kadmeia.C1Studio.FirstRun.plist"
codesign --verify --deep --strict "$A"
codesign --verify --deep --strict "$H"
lipo "$A/Contents/MacOS/C1Studio" -verify_arch arm64 x86_64
lipo "$H/Contents/MacOS/C1Microphone" -verify_arch arm64 x86_64
"$A/Contents/MacOS/C1Studio" --test --deep
target/c1hal/check "$H"
grep -q 'onConclusion="RequireRestart"' "$D/unpacked/Distribution"
mv "$D/result.pkg" "$pkg"
ls -lh "$pkg"

# Optional public build. Run after build.sh with identities from the developer's keychain.
set -eu
: "${C1_APP_IDENTITY:?Developer ID Application identity required}"
: "${C1_PKG_IDENTITY:?Developer ID Installer identity required}"
: "${C1_NOTARY_PROFILE:?notarytool keychain profile required}"
for bundle in "stage/Applications/C1 Studio.app" stage/Library/Audio/Plug-Ins/HAL/C1Microphone.driver; do
  codesign --force --options runtime --timestamp --sign "$C1_APP_IDENTITY" "$bundle"
  codesign --verify --strict --deep "$bundle"
done
bash package.sh
D=$(mktemp -d "$PWD/verify.XXXXXX")
pkg="$D/C1-Studio-1.0.pkg"
productsign --sign "$C1_PKG_IDENTITY" --timestamp dist/C1-Studio-1.0.pkg "$pkg"
pkgutil --check-signature "$pkg"
xcrun notarytool submit "$pkg" --keychain-profile "$C1_NOTARY_PROFILE" --wait
xcrun stapler staple "$pkg"
xcrun stapler validate "$pkg"
spctl --assess --type install "$pkg"
mv "$pkg" dist/C1-Studio-1.0.pkg

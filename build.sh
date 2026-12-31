set -eu
export MACOSX_DEPLOYMENT_TARGET=13.0
export RUSTFLAGS="--remap-path-prefix=$HOME=/builder --remap-path-prefix=$PWD=/project"
export PATH="$(dirname "$(rustup which rustc)"):$PATH"
A="stage/Applications/C1 Studio.app/Contents"
mkdir -p "$A"/{MacOS,Resources}
cp nnnoiseless-main/COPYING "$A/Resources/nnnoiseless.txt"
for arch in x86_64 aarch64; do
 cargo build --manifest-path mac/Cargo.toml --locked --offline --release --target "$arch-apple-darwin"
done
lipo -create mac/target/{x86_64,aarch64}-apple-darwin/release/c1-mac -output "$A/MacOS/C1Studio"
strip -x "$A/MacOS/C1Studio"
codesign -fs - "$A/.."
codesign --verify --deep --strict "$A/.."
"$A/MacOS/C1Studio" --test

bash mac/hal/build.sh

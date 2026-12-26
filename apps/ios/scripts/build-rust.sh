#!/bin/sh
# Builds the world engine (crates/world-ffi) for the platform Xcode is
# building, into build/rust/<platform>/libtapestry_world_ffi.a.
set -eu
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
here="$(cd "$(dirname "$0")/.." && pwd)"
case "${PLATFORM_NAME:-iphoneos}" in
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  *) target=aarch64-apple-ios ;;
esac
# Xcode's SDK settings are for the phone; build scripts that run on this
# Mac must not see them.
env -u SDKROOT -u IPHONEOS_DEPLOYMENT_TARGET -u MACOSX_DEPLOYMENT_TARGET \
  cargo build --manifest-path "$here/../../crates/world-ffi/Cargo.toml" --release --target "$target"
out="$here/build/rust/${PLATFORM_NAME:-iphoneos}"
mkdir -p "$out"
cp "$here/../../target/$target/release/libtapestry_world_ffi.a" "$out/"

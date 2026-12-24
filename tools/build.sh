#!/usr/bin/env bash
# Builds the finished program, its installer and a zip of the installer.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$HOME/tools/mingw64/bin:$HOME/tools/node:$PATH"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
NAME="VantaVoice-Setup-$VERSION"
node tools/icon.mjs
(cd ui && npx tsc -p . && npx vite build)
node tools/bundle.mjs
# Error messages contain source paths. Keep this PC's user name out of them.
ME=$(cygpath -w "$HOME")
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$ME\\.cargo\\registry\\src=lib"$'\x1f'"--remap-path-prefix=$(cygpath -w "$PWD")=vanta-voice"$'\x1f'"--remap-path-prefix=$ME=home"
cargo build --release -p vanta-voice
mkdir -p dist/app
cp target/release/vanta-voice.exe "dist/app/Vanta Voice.exe"
cp "$(find "$HOME/.cargo/registry/src" -path '*webview2-com-sys*x64/WebView2Loader.dll' | head -1)" dist/app/
node tools/licences.mjs
rm -rf dist/app/voices dist/app/voices.vvn dist/app/Licences-ONNX-Runtime.txt
if strings -a "dist/app/Vanta Voice.exe" | grep -qiF "$(basename "$HOME")\\"; then echo "error: the program still contains this PC's user name"; exit 1; fi
CACHE="$(cygpath "$LOCALAPPDATA")/electron-builder/Cache"
NSIS=${NSIS:-$(find "$CACHE" -path '*nsis-3*' -name makensis.exe | grep -v Bin | head -1)}
PLUGINS=$(dirname "$(find "$CACHE" -path '*x86-unicode*' -name INetC.dll | head -1)")
"$NSIS" -V2 "-DVERSION=$VERSION" "-DPLUGINS=$(cygpath -w "$PLUGINS")" "${@}" installer/installer.nsi
# Chat apps and browsers often block bare .exe files, so there is a zip too.
rm -f "dist/$NAME.zip"
/c/Windows/System32/tar.exe -a -cf "dist/$NAME.zip" -C dist "$NAME.exe"
(cd dist && sha256sum "$NAME.exe" "$NAME.zip")

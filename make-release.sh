#!/bin/bash
# Makes the ready-made download for a GitHub release in dist/. The version comes from Cargo.toml.
set -euo pipefail
cd "$(dirname "$0")"
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1) arch=$(uname -m)
name=xettings-$v-$arch
# Without the builder's own folder names inside the program. In its own target folder, so normal builds stay quick.
RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$PWD=/xettings" CARGO_TARGET_DIR=target/dist XETTINGS_READY=1 cargo build --release --locked
rm -rf "dist/${name:?}"
mkdir -p "dist/$name/bin"
install -m755 target/dist/release/xettings "dist/$name/bin/"
cp -a data system extras install.sh uninstall.sh panel-icons.sh README.md LICENSE "dist/$name/"
tar -C dist -czf "dist/$name.tar.gz" --owner=0 --group=0 "$name"
rm -rf "dist/${name:?}"
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "Made dist/$name.tar.gz. Publish it as v$v."

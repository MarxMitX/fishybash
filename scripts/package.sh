#!/bin/sh
# Builds a release archive for this machine, as published on GitHub Releases
# and downloaded by install.sh:
#
#   dist/fishybash-<target>.tar.gz          fishybash, libfishybash.so, LICENSE, README.md
#   dist/fishybash-<target>.tar.gz.sha256   checksum (sha256sum -c format)
#
# <target> is e.g. x86_64-unknown-linux-gnu (the host triple of rustc).
set -eu
cd "$(dirname "$0")/.."

target="$(rustc -vV | sed -n 's/^host: //p')"
name="fishybash-$target"

cargo build --release --locked --workspace

rm -rf "dist/$name" "dist/$name.tar.gz" "dist/$name.tar.gz.sha256"
mkdir -p "dist/$name"
cp target/release/fishybash target/release/libfishybash.so LICENSE README.md "dist/$name/"
strip "dist/$name/fishybash" "dist/$name/libfishybash.so" 2>/dev/null || true
tar -czf "dist/$name.tar.gz" -C dist "$name"
(cd dist && sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")
rm -rf "dist/$name"
echo "dist/$name.tar.gz"

#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Build, on Alpine (musl), the `dovy` of this checkout and the servers of
# the products as fully static programs, then package them in OUT:
#
#   dovy-linux-ARCH-musl.tar.gz   the dovy command for Alpine and other
#                                 musl systems (itself static)
#   dovy-db-linux-ARCH.tar.gz     \
#   dovy-cache-linux-ARCH.tar.gz   > static servers: any Linux, and the
#   dovy-broker-linux-ARCH.tar.gz /  `scratch` images of server.Dockerfile
#   dovy-stream-linux-ARCH.tar.gz   dovy-broker again, under its name before 0.5.7
#   dovy-serve-linux-ARCH.tar.gz    the server of `.dovy` pages (`dovy serve`,
#                                 chapter 31.11): one static file to copy to
#                                 a host, beside `dovy` or in a site's cgi-bin
#
# ARCH is x64 or arm64, the machine's. release.yml runs it in rust:alpine
# on an x64 and an arm64 runner:
#
#   docker run --rm -v "$PWD":/src -w /src rust:1-alpine tools/packaging/build-musl.sh dist
set -eu
out=${1:?usage: build-musl.sh OUT}
case "$(uname -m)" in
  x86_64) arch=x64 ;;
  aarch64) arch=arm64 ;;
  *) echo "no Dovy for $(uname -m)" >&2; exit 1 ;;
esac
# rust:alpine has gcc and musl-dev; clang compiles release builds, the
# rest is for C dependencies. Set
# DOVY_NO_APK=1 where Alpine's mirrors cannot be reached.
[ -n "${DOVY_NO_APK:-}" ] || apk add --no-cache build-base clang cmake perl linux-headers git >/dev/null
# The runtime inside dovy is built for the host, musl here: programs dovy
# builds are linked statically (link.rs). WebAssembly's (`wasm32-web`,
# `wasm32-wasi`) come with it, as in every release; the build goes on
# without WASI's when that one fails.
rustup target add wasm32-unknown-unknown
rustup target add wasm32-wasip2 || true
DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown,wasm32-wasip2 cargo build --release --locked -p dovy_cli || {
  echo "the build failed with the wasm32-wasi runtime; building without it" >&2
  DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown cargo build --release --locked -p dovy_cli
}
dovy="$PWD/target/release/dovy"
"$dovy" --version
mkdir -p "$out"
stage=$(mktemp -d)

pack() { # NAME FILE...: a folder NAME with the files, as OUT/NAME.tar.gz
  # Not `name`, which the loop below goes on reading: sh has no locals.
  packed=$1; shift
  mkdir -p "$stage/$packed"
  cp "$@" LICENSE-MIT LICENSE-APACHE NOTICE "$stage/$packed/"
  tar -C "$stage" -czf "$out/$packed.tar.gz" "$packed"
}

# `dovy monitor` and `dovy profile`, beside `dovy`.
"$dovy" build --release tools/monitor -o "$stage/dovy-monitor"
strip "$stage/dovy-monitor"
pack "dovy-linux-$arch-musl" "$dovy" "$stage/dovy-monitor" README.md
for server in products/db/node:dovy-db products/cache/server:dovy-cache products/broker/server:dovy-broker hosting/serve:dovy-serve; do
  dir=${server%%:*}
  name=${server#*:}
  "$dovy" build --release "$dir" -o "$stage/$name"
  # The debug information stays out of the image; the SBOM beside it is
  # attached with the archive.
  strip "$stage/$name"
  # Static: no interpreter, so it runs in an empty image.
  if readelf -l "$stage/$name" | grep -q 'INTERP'; then
    echo "$name is not static" >&2
    exit 1
  fi
  "$stage/$name" --help >/dev/null 2>&1 || true
  pack "$name-linux-$arch" "$stage/$name" "$stage/$name.sbom.json"
  if [ "$name" = dovy-broker ]; then
    # `dovy-stream` until 0.6: what downloads or starts it goes on.
    cp "$stage/$name" "$stage/dovy-stream"
    cp "$stage/$name.sbom.json" "$stage/dovy-stream.sbom.json"
    pack "dovy-stream-linux-$arch" "$stage/dovy-stream" "$stage/dovy-stream.sbom.json"
  fi
done
ls -l "$out"

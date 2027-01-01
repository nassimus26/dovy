#!/bin/bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Dovy-UI's own tests on Linux, each suite beside the others on a display
# of its own, as CI's job "Dovy-UI on linux-x64" runs them in turn. On a
# Debian or Ubuntu machine, whose packages it installs, or on one of
# GitHub's:
#
#   gh workflow run ci.yml --ref BRANCH -f target=linux-x64 \
#       -f probe='products/ui/tools/linux-checks.sh'
set -u
root=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$root"
sudo apt-get update -qq
sudo apt-get install -y -qq clang lld llvm mingw-w64 wine64 mesa-vulkan-drivers libvulkan-dev libgl1-mesa-dri \
    libx11-dev libxi-dev libxtst-dev libwayland-dev libxkbcommon-dev libdbus-1-dev \
    xvfb sway grim xclip dbus python3-gi zip >/dev/null || exit 1
npm install -g playwright@1 >/dev/null && playwright install --with-deps chromium >/dev/null || exit 1
rustup target add x86_64-pc-windows-gnu || exit 1
DOVY_RUNTIME_TARGETS=x86_64-pc-windows-gnu cargo build --release -p dovy_cli || exit 1
PATH="$root/target/release:$PATH"
NODE_PATH=$(npm root -g)
DOVY_WEB_REQUIRED=1
export PATH NODE_PATH DOVY_WEB_REQUIRED
[ -x /usr/bin/firefox ] && export DOVY_FIREFOX=/usr/bin/firefox

work=$(mktemp -d)
for d in 91 92 93; do Xvfb :$d -screen 0 1280x1024x24 +extension GLX >/dev/null 2>&1 & done
mkdir -m 700 "$work/wayland"
printf 'output * resolution 1280x720\nfocus_follows_mouse no\nxwayland disable\n' > "$work/sway.conf"
XDG_RUNTIME_DIR="$work/wayland" WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    sway -c "$work/sway.conf" > "$work/sway.log" 2>&1 &
for _ in $(seq 50); do [ -S "$work/wayland/wayland-1" ] && break; sleep 0.2; done

# suite NAME DISPLAY DIRECTORY COMMAND...
suite() {
    local name=$1 display=$2 dir=$3
    shift 3
    (cd "$root/$dir" && DISPLAY=$display DOVY_UI_CACHE_DIR="$work/cache-$name" timeout 1200 "$@" > "$work/$name.log" 2>&1; echo $? > "$work/$name.end") &
}
# Where the distribution puts Wine: Ubuntu 24.04 in the first place, later
# ones in another.
wine64=/usr/lib/wine/wine64
if [ ! -x "$wine64" ]; then
    wine64=$(dpkg -L wine64 wine 2>/dev/null | grep -E '/wine(64)?(-stable)?$' | while read -r f; do
        [ -f "$f" ] && [ -x "$f" ] && echo "$f"
    done | head -1)
fi
if [ -z "$wine64" ]; then
    echo "linux-checks.sh: no Wine in what its packages installed:"
    dpkg -L wine64 wine | grep bin
    exit 1
fi
echo "Wine: $wine64"
wine="env -u TMPDIR WINEDEBUG=-all $wine64"
suite core :91 products/ui/core dovy test
suite vulkan :91 products/ui/vulkan dovy test
suite web :91 products/ui/shell-web dovy test
suite linux :92 products/ui/shell-linux env XDG_RUNTIME_DIR="$work/wayland" WAYLAND_DISPLAY=wayland-1 dovy test
suite wine :93 . sh -c "export DOVY_TEST_RUNNER='$wine'; (cd products/ui/d3d12 && dovy test --target windows-x64-gnu); a=\$?; (cd products/ui/shell-windows && dovy test --target windows-x64-gnu) && exit \$a"
for name in core vulkan web linux wine; do
    until [ -f "$work/$name.end" ]; do sleep 1; done
done
failed=0
for name in core vulkan web linux wine; do
    echo "::group::$name"
    cat "$work/$name.log"
    echo "::endgroup::"
    [ "$(cat "$work/$name.end")" = 0 ] || failed=1
done
echo "linux-checks.sh:"
for name in core vulkan web linux wine; do
    echo "$name: exit $(cat "$work/$name.end"), $(grep 'test result' "$work/$name.log" | tr '\n' ' ')"
done
exit $failed

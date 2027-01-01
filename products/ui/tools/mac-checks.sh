#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Every check of Dovy-UI that needs a Mac, one after the other, each in a
# time of its own: a failure does not stop the next. For a Mac of GitHub's:
#
#   gh workflow run ci.yml --ref BRANCH -f target=macos-arm64 \
#       -f probe='products/ui/tools/mac-checks.sh'
#
# Names as arguments run only those: metal, shell, window, ios.
set -u
root=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$root"
want=${*:-metal shell window ios}
sw_vers -productVersion
system_profiler SPDisplaysDataType 2>/dev/null | grep -i 'chipset\|metal\|resolution' || true

case " $want " in
    *" ios "*)
        rustup target add aarch64-apple-ios-sim || true
        DOVY_RUNTIME_TARGETS=aarch64-apple-ios-sim
        export DOVY_RUNTIME_TARGETS ;;
esac
cargo build --release -p dovy_cli || exit 1
# A virtual Mac draws a frame in 100 ms and more.
if [ "$(sysctl -n kern.hv_vmm_present 2>/dev/null)" = 1 ]; then
    DOVY_CHECK_SLOW=6
    export DOVY_CHECK_SLOW
fi
DOVY="$root/target/release/dovy"
PATH="$root/target/release:$PATH"
export DOVY PATH

results=""
failed=0
# part NAME SECONDS DIRECTORY COMMAND...
part() {
    name=$1 limit=$2 dir=$3
    shift 3
    case " $want " in *" $name "*) ;; *) return ;; esac
    echo "::group::$name"
    start=$(date +%s)
    if (cd "$root/$dir" && perl -e 'alarm shift; exec @ARGV or die' "$limit" "$@"); then
        end=ok
    else
        end="FAILED ($?)"
        failed=1
    fi
    echo "::endgroup::"
    results="$results$name: $end, $(($(date +%s) - start)) s
"
}
part metal 1200 products/ui/metal dovy test
part shell 1200 products/ui/shell-macos dovy test
part window 1800 products/ui/shell-macos ./check.sh
part ios 2400 products/ui/shell-ios ./sim-check.sh
echo "mac-checks.sh:"
printf '%s' "$results"
exit $failed

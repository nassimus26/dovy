#!/bin/bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Every check of Dovy-UI that needs Windows itself and no person, one after
# the other: a failure does not stop the next. On a machine with Rust and
# Visual Studio's C++ tools, in Git's bash, or on one of GitHub's:
#
#   gh workflow run ci.yml --ref BRANCH -f target=windows-x64 \
#       -f probe='products/ui/tools/windows-checks.sh'
#
# Names as arguments run only those: d3d12, shell, reload.
set -u
root=$(cd "$(dirname "$0")/../../../.." && pwd)
cd "$root"
want=${*:-d3d12 shell reload}
powershell -NoProfile -Command '(Get-CimInstance Win32_OperatingSystem).Caption; (Get-CimInstance Win32_VideoController).Name' || true
# The clicks of the shell's tests need a desktop that takes them.
powershell -NoProfile -ExecutionPolicy Bypass -File products/ui/tools/windows-desktop.ps1 || true
cargo build --release -p dovy_cli || exit 1
PATH="$root/target/release:$PATH"
export PATH
results=""
failed=0
# part NAME SECONDS DIRECTORY COMMAND...
part() {
    local name=$1 limit=$2 dir=$3 end start
    shift 3
    case " $want " in *" $name "*) ;; *) return ;; esac
    echo "::group::$name"
    start=$(date +%s)
    if (cd "$root/$dir" && timeout "$limit" "$@") 2>&1 | tee "$root/target/$name.log"; [ "${PIPESTATUS[0]}" = 0 ]; then
        end=ok
    else
        end=FAILED
        failed=1
    fi
    echo "::endgroup::"
    results="$results$name: $end, $(($(date +%s) - start)) s
"
}
part d3d12 1200 products/ui/d3d12 dovy test
part shell 1200 products/ui/shell-windows dovy test
part reload 1800 . cargo test --release -p dovy_cli --test hot_reload
echo "windows-checks.sh:"
printf '%s' "$results"
# What a test passes over when the machine lacks it is said here.
grep -i -h 'skipped\|no Direct3D\|no DXGI' target/d3d12.log target/shell.log target/reload.log 2>/dev/null | sort | uniq -c
exit $failed

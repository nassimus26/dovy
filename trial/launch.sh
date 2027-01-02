#!/bin/bash
# Launches of both versions in turn on one Mac; the stacks of one that hangs.
root=$PWD
rustup target add aarch64-apple-ios-sim
export DOVY_RUNTIME_TARGETS=aarch64-apple-ios-sim
cargo build --release -p dovy_cli 2>&1 | tail -1
export DOVY="$root/target/release/dovy" PATH="$root/target/release:$PATH"
sim=$(xcrun simctl list devices available | grep -m1 iPhone | sed -n 's/.*(\([0-9A-F-]\{36\}\)).*/\1/p')
xcrun simctl boot "$sim"; xcrun simctl bootstatus "$sim" -b > /dev/null 2>&1
for v in with without; do
    cp "trial/$v.txt" products/ui/metal/src/standin.dovy
    a=$(cd products/ui/shell-ios && ./bundle.sh ../examples/hello-ios ios-arm64-sim)
    mkdir -p "/tmp/$v"; cp -R "$a" "/tmp/$v/"
done
id=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' /tmp/with/helloios.app/Info.plist)
sleep 20
for round in 1 2 3 4 5; do
    for v in with without without with; do
        xcrun simctl install "$sim" "/tmp/$v/helloios.app"
        for i in 1 2 3 4; do
            log=/tmp/launch.txt; : > $log
            s=$(date +%s)
            SIMCTL_CHILD_DOVY_UI_TEST=1 SIMCTL_CHILD_MTL_DEBUG_LAYER=1 xcrun simctl launch --console-pty --terminate-running-process "$sim" "$id" > $log 2>&1 &
            p=$!
            n=0
            while ! grep -q 'renderer metal' $log && [ $n -lt 45 ]; do sleep 1; n=$((n+1)); done
            took=$(($(date +%s)-s))
            if grep -q 'renderer metal' $log; then echo "LAUNCH $round $v $i ok $took s"
            else
                echo "LAUNCH $round $v $i HANG $took s, log: $(tr -d '\r' < $log | head -3 | tr '\n' '|')"
                app=$(pgrep -f 'helloios.app/helloios' | head -1)
                echo "app pid: ${app:-none}; load $(sysctl -n vm.loadavg)"
                [ -n "$app" ] && sample "$app" 2 -mayDie 2>/dev/null | sed -n '/Call graph/,/Total number/p' | head -150
            fi
            kill $p 2>/dev/null; xcrun simctl terminate "$sim" "$id" 2>/dev/null
            wait $p 2>/dev/null
        done
    done
done
exit 0

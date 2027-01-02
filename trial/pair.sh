#!/bin/bash
# The iPhone check with and without the timer, in turn, on one Mac.
root=$PWD
rustup target add aarch64-apple-ios-sim
export DOVY_RUNTIME_TARGETS=aarch64-apple-ios-sim
cargo build --release -p dovy_cli 2>&1 | tail -1
export DOVY="$root/target/release/dovy" PATH="$root/target/release:$PATH"
sim=$(xcrun simctl list devices available | grep -m1 iPhone | sed -n 's/.*(\([0-9A-F-]\{36\}\)).*/\1/p')
xcrun simctl boot "$sim"; xcrun simctl bootstatus "$sim" -b > /dev/null 2>&1
sleep 20
for i in 1 2 3 4; do
    for v in with without without with; do
        cp "trial/$v.txt" products/ui/metal/src/standin.dovy
        (cd products/ui/shell-ios && perl -e 'alarm 400; exec @ARGV' ./sim-check.sh > /tmp/o.txt 2>&1)
        echo "PAIR $i $v exit $? | $(grep -o 'spinner .*' /tmp/o.txt | head -1) | $(grep 'sim-check.sh:' /tmp/o.txt | tail -1)"
    done
done
exit 0

#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# A Dovy-UI application signed for a real iPhone or iPad, installed and
# checked there, or signed and packed for the App Store. On a Mac with
# Xcode, with an Apple developer account:
#
#   device.sh run   -t TEAM_ID -p dev.mobileprovision  [-i IDENTITY] [project-dir]
#   device.sh store -t TEAM_ID -p store.mobileprovision -c icon.png [-i IDENTITY] [-u] [project-dir]
#
#   -t  the team, ten letters and digits (developer.apple.com > Membership)
#   -p  the provisioning profile: a development one that names the device for
#       `run`, an App Store one for `store`
#   -i  the certificate in the keychain (default: the team's "Apple
#       Development" one for `run`, its "Apple Distribution" one for `store`)
#   -c  the App Store's icon: a PNG of 1024 by 1024 pixels with no
#       transparency
#   -u  uploads the package after Apple's validation of it; without it the
#       script stops after the validation
#
# The project is products/ui/examples/hello-ios unless named; BUNDLE_ID, VERSION and
# BUILD_NUMBER are bundle.sh's, and the profile must be for that BUNDLE_ID.
# `run` starts the example with DOVY_UI_TEST=1 and ends with
# `device.sh: ok` when it passed its own check, as sim-check.sh does in the
# Simulator; any other project is installed and started. `store` validates
# with an App Store Connect API key: ASC_KEY_ID and ASC_ISSUER_ID, its
# AuthKey_<id>.p8 in ~/.appstoreconnect/private_keys.
set -eu
fail() { echo "device.sh: $*" >&2; exit 1; }
here=$(cd "$(dirname "$0")" && pwd)
what=${1:-}
case $what in
    run | store) shift ;;
    *) sed -n '5,29p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
esac
team=
profile=
identity=
icon=
upload=
while getopts t:p:i:c:u opt; do
    case $opt in
        t) team=$OPTARG ;;
        p) profile=$OPTARG ;;
        i) identity=$OPTARG ;;
        c) icon=$OPTARG ;;
        u) upload=1 ;;
        *) exit 2 ;;
    esac
done
shift $((OPTIND - 1))
[ -n "$team" ] || fail "no team: give -t TEAM_ID (developer.apple.com > Account > Membership details)"
echo "$team" | grep -Eq '^[A-Z0-9]{10}$' || fail "\"$team\" is not a team id: ten capital letters and digits"
[ -n "$profile" ] || fail "no provisioning profile: give -p FILE.mobileprovision (developer.apple.com > Profiles)"
[ -f "$profile" ] || fail "no provisioning profile at $profile"
if [ "$what" = store ]; then
    [ -n "$icon" ] || fail "the App Store needs an icon: give -c icon.png, 1024 by 1024 pixels"
    [ -f "$icon" ] || fail "no icon at $icon"
    [ -n "${ASC_KEY_ID:-}" ] && [ -n "${ASC_ISSUER_ID:-}" ] ||
        fail "set ASC_KEY_ID and ASC_ISSUER_ID to an App Store Connect API key's (App Store Connect > Users and Access > Integrations)"
fi
project=$(cd "${1:-$here/../examples/hello-ios}" && pwd)
[ "$(uname)" = Darwin ] || fail "signing for Apple's devices needs a Mac with Xcode: this is $(uname)"
xcrun --sdk iphoneos --show-sdk-version > /dev/null 2>&1 || fail "no iPhoneOS SDK: install Xcode, then xcode-select -s /Applications/Xcode.app"
plist=${PLISTBUDDY:-/usr/libexec/PlistBuddy}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# The profile says whom it is for.
security cms -D -i "$profile" > "$tmp/profile.plist" 2> /dev/null || fail "$profile is not a provisioning profile"
of() { "$plist" -c "Print $1" "$tmp/profile.plist" 2> /dev/null || true; }
[ "$(of :TeamIdentifier:0)" = "$team" ] || fail "the profile is team $(of :TeamIdentifier:0)'s, not $team's"
devices=$(of :ProvisionedDevices:0)
if [ "$what" = store ]; then
    [ -z "$devices" ] || fail "the profile names devices: it is not an App Store one"
    export RELEASE=1
else
    [ -n "$devices" ] || fail "the profile names no device: \`run\` needs a development one"
fi
name=$(sed -n 's/^name = "\(.*\)"/\1/p' "$project/dovy.toml" | head -1)
id=${BUNDLE_ID:-cc.dovy.$name}
allowed=$(of :Entitlements:application-identifier)
case "$team.$id" in
    $allowed) ;;
    *) fail "the profile is for $allowed, the application is $team.$id: set BUNDLE_ID" ;;
esac

kind="Apple Development"
[ "$what" = run ] || kind="Apple Distribution"
if [ -z "$identity" ]; then
    # The team's certificate, by its hash.
    identity=$(security find-identity -v -p codesigning | grep "\"$kind" | grep "($team)" | head -1 | awk '{print $2}')
    # A development certificate shows its owner's id, not the team's.
    [ -n "$identity" ] || identity=$(security find-identity -v -p codesigning | grep "\"$kind" | head -1 | awk '{print $2}')
    [ -n "$identity" ] || fail "no \"$kind\" certificate in the keychain: make one in Xcode > Settings > Accounts, or name it with -i"
fi

app=$(BUNDLE_ID=$id "$here/bundle.sh" "$project" ios-arm64)
cp "$profile" "$app/embedded.mobileprovision"
"$plist" -x -c 'Print :Entitlements' "$tmp/profile.plist" > "$tmp/entitlements.plist"
# A profile for any name of the team: this one's.
"$plist" -c "Set :application-identifier $team.$id" "$tmp/entitlements.plist"
if [ "$what" = store ]; then
    # What App Store Connect asks of a package, and Xcode writes.
    version=$(xcrun --sdk iphoneos --show-sdk-version)
    build=$(xcrun --sdk iphoneos --show-sdk-build-version)
    xcode=$(xcodebuild -version | sed -n 's/^Xcode \([0-9]*\)\.\([0-9]*\).*/\1\20/p')
    xcodebuild=$(xcodebuild -version | sed -n 's/^Build version //p')
    set -- "DTPlatformName string iphoneos" "DTPlatformVersion string $version" "DTPlatformBuild string $build" \
        "DTSDKName string iphoneos$version" "DTSDKBuild string $build" "DTXcode string $xcode" "DTXcodeBuild string $xcodebuild" \
        "DTCompiler string com.apple.compilers.llvm.clang.1_0" "BuildMachineOSBuild string $(sw_vers -buildVersion)" \
        "UIRequiredDeviceCapabilities array" "UIRequiredDeviceCapabilities:0 string arm64"
    for entry in "$@"; do
        "$plist" -c "Add :$entry" "$app/Info.plist"
    done
    mkdir -p "$tmp/Assets.xcassets/AppIcon.appiconset"
    cp "$icon" "$tmp/Assets.xcassets/AppIcon.appiconset/icon.png"
    cat > "$tmp/Assets.xcassets/AppIcon.appiconset/Contents.json" <<'JSON'
{"images": [{"filename": "icon.png", "idiom": "universal", "platform": "ios", "size": "1024x1024"}], "info": {"author": "dovy", "version": 1}}
JSON
    xcrun actool "$tmp/Assets.xcassets" --compile "$app" --platform iphoneos --minimum-deployment-target 16.0 \
        --app-icon AppIcon --output-partial-info-plist "$tmp/icon.plist" > /dev/null || fail "the icon does not compile"
    "$plist" -c "Merge $tmp/icon.plist" "$app/Info.plist"
    # The system's interfaces that ask for a reason, as the runtime uses them.
    cp "$here/PrivacyInfo.xcprivacy" "$app/"
fi
codesign --force --sign "$identity" --entitlements "$tmp/entitlements.plist" "$app"
codesign --verify --strict "$app" || fail "the signature does not hold"

if [ "$what" = store ]; then
    out="$project/target/ios-arm64/$name.ipa"
    mkdir "$tmp/Payload"
    cp -R "$app" "$tmp/Payload/"
    rm -f "$out"
    (cd "$tmp" && zip -qry "$out" Payload)
    echo "device.sh: $out, signed for the App Store by team $team"
    xcrun altool --validate-app -f "$out" -t ios --apiKey "$ASC_KEY_ID" --apiIssuer "$ASC_ISSUER_ID" ||
        fail "Apple refuses the package: what it says is above"
    if [ -n "$upload" ]; then
        xcrun altool --upload-app -f "$out" -t ios --apiKey "$ASC_KEY_ID" --apiIssuer "$ASC_ISSUER_ID" || fail "the upload failed"
        echo "device.sh: uploaded: it appears in App Store Connect > TestFlight once processed"
    fi
    echo "device.sh: ok"
    exit 0
fi

device=${DEVICE:-$(xcrun devicectl list devices 2> /dev/null | grep -E 'iPhone|iPad' | grep -E 'connected|available' | grep -Eo '[0-9A-F]{8}-[0-9A-F-]{16,27}' | head -1)}
[ -n "$device" ] || fail "no iPhone or iPad: connect one, trust this Mac on it, turn on Settings > Privacy & Security > Developer Mode, or set DEVICE"
xcrun devicectl device install app --device "$device" "$app" > /dev/null || fail "it does not install on $device: is the device in the profile?"
log="$project/target/device-check.log"
if [ "$project" != "$(cd "$here/../examples/hello-ios" && pwd)" ]; then
    xcrun devicectl device process launch --terminate-existing --device "$device" "$id" > /dev/null || fail "it does not start"
    echo "device.sh: $id is installed and started on $device"
    exit 0
fi
xcrun devicectl device process launch --console --terminate-existing --device "$device" \
    --environment-variables '{"DOVY_UI_TEST": "1"}' "$id" > "$log" 2>&1 &
pid=$!
wait_for() {
    n=0
    while kill -0 $pid 2> /dev/null && ! grep -q "$1" "$log" && [ $n -lt 60 ]; do
        sleep 1
        n=$((n + 1))
    done
}
wait_for 'dovy-ui-test: waiting for the background'
# Settings in front sends the application to the background.
xcrun devicectl device process launch --device "$device" com.apple.Preferences > /dev/null || true
sleep 3
xcrun devicectl device process launch --device "$device" "$id" > /dev/null || true
wait_for 'dovy-ui-test: \(passed\|failed\)'
kill $pid 2> /dev/null || true
wait $pid 2> /dev/null || true
# A device's console ends its lines with a carriage return as well.
tr -d '\r' < "$log" > "$tmp/device.log"
cp "$tmp/device.log" "$log"
grep 'dovy-ui' "$log" || true
grep -q 'dovy-ui-test: renderer metal' "$log" || fail "the frame was not drawn by Metal (the whole log: $log)"
grep -Eq 'by at most [012]$' "$log" || fail "Metal's frame is more than two levels off the reference (the whole log: $log)"
grep -q 'dovy-ui-test: passed' "$log" || fail "the example's check did not pass (the whole log: $log)"
echo "device.sh: ok"

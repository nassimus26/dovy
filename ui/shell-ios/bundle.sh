#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Builds a Dovy-UI project for iOS and makes it an application bundle,
# signed ad hoc (enough for the Simulator; a device needs a real identity:
# CODESIGN_IDENTITY="Apple Development: ..." and a provisioning profile).
#
#   bundle.sh [project-dir] [target]     default: ../examples/hello-ios, ios-arm64-sim
#
# Prints the .app's path. BUNDLE_ID sets CFBundleIdentifier
# (default cc.dovy.<package name>).
set -e
here=$(cd "$(dirname "$0")" && pwd)
project=$(cd "${1:-$here/../examples/hello-ios}" && pwd)
target=${2:-ios-arm64-sim}
DOVY=${DOVY:-dovy}
name=$(sed -n 's/^name = "\(.*\)"/\1/p' "$project/dovy.toml" | head -1)
id=${BUNDLE_ID:-cc.dovy.$name}
cd "$project"
bin="$project/target/$target/dev/$name"
rm -f "$bin"
"$DOVY" build --target "$target" 2>&1 | grep -v 'MIR verifier' >&2 || true
[ -x "$bin" ] || { echo "bundle.sh: the build failed" >&2; exit 1; }
app="$project/target/$target/$name.app"
rm -rf "$app"
mkdir -p "$app"
cp "$bin" "$app/$name"
case "$target" in
    *-sim) platform=iPhoneSimulator ;;
    *) platform=iPhoneOS ;;
esac
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>$id</string>
    <key>CFBundleExecutable</key><string>$name</string>
    <key>CFBundleName</key><string>$name</string>
    <key>CFBundleDisplayName</key><string>$name</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>CFBundleShortVersionString</key><string>0.1.0</string>
    <key>CFBundleSupportedPlatforms</key><array><string>$platform</string></array>
    <key>MinimumOSVersion</key><string>16.0</string>
    <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
    <key>UILaunchScreen</key><dict/>
    <key>UIRequiresFullScreen</key><false/>
    <key>UISupportedInterfaceOrientations</key>
    <array>
        <string>UIInterfaceOrientationPortrait</string>
        <string>UIInterfaceOrientationLandscapeLeft</string>
        <string>UIInterfaceOrientationLandscapeRight</string>
    </array>
    <key>UISupportedInterfaceOrientations~ipad</key>
    <array>
        <string>UIInterfaceOrientationPortrait</string>
        <string>UIInterfaceOrientationPortraitUpsideDown</string>
        <string>UIInterfaceOrientationLandscapeLeft</string>
        <string>UIInterfaceOrientationLandscapeRight</string>
    </array>
    <key>CADisableMinimumFrameDurationOnPhone</key><true/>
    <key>UIApplicationSceneManifest</key>
    <dict>
        <key>UIApplicationSupportsMultipleScenes</key><false/>
        <key>UISceneConfigurations</key>
        <dict>
            <key>UIWindowSceneSessionRoleApplication</key>
            <array>
                <dict>
                    <key>UISceneConfigurationName</key><string>Default</string>
                    <key>UISceneDelegateClassName</key><string>DovySceneDelegate</string>
                </dict>
            </array>
        </dict>
    </dict>
</dict>
</plist>
PLIST
printf 'APPL????' > "$app/PkgInfo"
codesign --force --sign "${CODESIGN_IDENTITY:--}" --timestamp=none "$app" >&2
echo "$app"

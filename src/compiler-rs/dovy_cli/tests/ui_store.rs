// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The scripts that sign and pack a Dovy-UI application for phones and
//! their stores (`products/ui/shell-ios/device.sh`, `products/ui/shell-android/store.sh`) and
//! the macOS shell's check by hand. What they do with Apple's and Google's
//! tools needs a Mac, an account and a device; here they are run as far as
//! Linux goes: what each says when something is missing, and a whole run
//! with stand-ins (`tests/ui-store/`) that note how they were called.

#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn script(path: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(root().join(path));
    for name in
        ["ASC_KEY_ID", "ASC_ISSUER_ID", "DOVY_ANDROID_STORE_PASS", "DOVY_ANDROID_KEY_PASS", "BUNDLE_ID", "DEVICE"]
    {
        c.env_remove(name);
    }
    c.args(args).envs(env.iter().copied()).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Runs the script and wants it to stop, saying `why`.
fn stops(path: &str, args: &[&str], env: &[(&str, &str)], why: &str) {
    let o = script(path, args, env);
    let err = text(&o.stderr);
    assert!(!o.status.success() && err.contains(why), "{path} {args:?}: no {why:?} in\n{}{err}", text(&o.stdout));
}

const IOS: &str = "products/ui/shell-ios/device.sh";
const ANDROID: &str = "products/ui/shell-android/store.sh";

#[test]
fn the_scripts_say_what_they_miss() {
    let here = tempfile::tempdir().unwrap();
    let file = here.path().join("a file");
    std::fs::write(&file, "x").unwrap();
    let file = file.to_str().unwrap();
    stops(IOS, &[], &[], "device.sh run");
    stops(IOS, &["run"], &[], "no team");
    stops(IOS, &["run", "-t", "team"], &[], "not a team id");
    stops(IOS, &["run", "-t", "ABCDE12345"], &[], "no provisioning profile");
    stops(IOS, &["store", "-t", "ABCDE12345", "-p", file], &[], "an icon");
    stops(IOS, &["store", "-t", "ABCDE12345", "-p", file, "-c", file], &[], "ASC_KEY_ID");
    stops(IOS, &["run", "-t", "ABCDE12345", "-p", file], &[], "needs a Mac with Xcode");
    stops(ANDROID, &[], &[], "no upload key");
    stops(ANDROID, &["-k", "/nowhere.jks"], &[], "no keystore at /nowhere.jks");
    stops(ANDROID, &["-k", file], &[], "DOVY_ANDROID_STORE_PASS");
    stops("products/ui/shell-macos/hand-check.sh", &["dance"], &[], "no part named dance");
    stops("products/ui/shell-macos/hand-check.sh", &["input"], &[], "it runs on a Mac");
}

/// A provisioning profile of team ABCDE12345, as `security cms -D` gives it.
fn profile(at: &Path, id: &str, device: bool) -> String {
    let devices = if device { "<key>ProvisionedDevices</key><array><string>00008140</string></array>" } else { "" };
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>TeamIdentifier</key>\
         <array><string>ABCDE12345</string></array>{devices}<key>Entitlements</key><dict>\
         <key>application-identifier</key><string>ABCDE12345.{id}</string>\
         <key>com.apple.developer.team-identifier</key><string>ABCDE12345</string></dict></dict></plist>\n"
    );
    std::fs::write(at, text).unwrap();
    at.to_str().unwrap().to_string()
}

fn have(tool: &str) -> bool {
    Command::new("sh").args(["-c", &format!("command -v {tool}")]).output().is_ok_and(|o| o.status.success())
}

#[test]
fn an_application_is_signed_for_an_iphone_and_packed_for_the_app_store() {
    if !have("python3") || !have("zip") {
        eprintln!("skipped: needs python3 and zip");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let mac = root().join("tests/ui-store/apple.py");
    for tool in ["uname", "xcrun", "security", "codesign", "sw_vers", "xcodebuild", "PlistBuddy", "dovy"] {
        std::os::unix::fs::symlink(&mac, bin.join(tool)).unwrap();
    }
    let calls = dir.path().join("calls");
    let app = dir.path().join("shop");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("dovy.toml"), "[package]\nname = \"shop\"\n").unwrap();
    let app = app.to_str().unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let buddy = bin.join("PlistBuddy");
    let env = [
        ("PATH", path.as_str()),
        ("CALLS", calls.to_str().unwrap()),
        ("PLISTBUDDY", buddy.to_str().unwrap()),
        ("ASC_KEY_ID", "KEY"),
        ("ASC_ISSUER_ID", "ISSUER"),
        ("BUILD_NUMBER", "7"),
    ];
    let icon = dir.path().join("icon.png");
    std::fs::write(&icon, "png").unwrap();
    let icon = icon.to_str().unwrap();
    let store = profile(&dir.path().join("store.mobileprovision"), "cc.dovy.*", false);
    let dev = profile(&dir.path().join("dev.mobileprovision"), "cc.dovy.shop", true);
    let other = profile(&dir.path().join("other.mobileprovision"), "com.example.other", true);
    let team = ["-t", "ABCDE12345"];
    let with = |what: &str, more: &[&str]| {
        [&[what][..], &team, more, &[app]].concat().iter().map(|s| s.to_string()).collect::<Vec<_>>()
    };
    let refused = |args: Vec<String>, why: &str| {
        stops(IOS, &args.iter().map(String::as_str).collect::<Vec<_>>(), &env, why);
    };
    // The wrong profiles are found before anything is built.
    refused(with("run", &["-p", &store]), "names no device");
    refused(with("store", &["-p", &dev, "-c", icon]), "not an App Store one");
    refused(with("run", &["-p", &other]), "set BUNDLE_ID");
    stops(IOS, &["run", "-t", "ZZZZZ99999", "-p", &dev, app], &env, "not ZZZZZ99999's");
    assert!(!text(&std::fs::read(&calls).unwrap()).contains("dovy build"));

    // For the store: a release, with the team's distribution certificate.
    let args = with("store", &["-p", &store, "-c", icon, "-u"]);
    let o = script(IOS, &args.iter().map(String::as_str).collect::<Vec<_>>(), &env);
    let (out, err) = (text(&o.stdout), text(&o.stderr));
    assert!(o.status.success() && out.ends_with("device.sh: ok\n"), "{out}{err}");
    let said = text(&std::fs::read(&calls).unwrap());
    for want in [
        "dovy build --target ios-arm64 --release",
        "codesign --force --sign BBBB2222 --entitlements",
        "codesign --verify --strict",
        "altool --validate-app",
        "altool --upload-app",
        "--apiKey KEY --apiIssuer ISSUER",
    ] {
        assert!(said.contains(want), "no {want:?} among\n{said}");
    }
    let ipa = Path::new(app).join("target/ios-arm64/shop.ipa");
    let read = |name: &str| {
        let o = Command::new("unzip").arg("-p").arg(&ipa).arg(format!("Payload/shop.app/{name}")).output().unwrap();
        assert!(o.status.success(), "no {name} in the package");
        text(&o.stdout)
    };
    let info = read("Info.plist");
    for want in ["cc.dovy.shop", "<string>7</string>", "iphoneos27.2", "<string>2720</string>", "AppIcon", "arm64"] {
        assert!(info.contains(want), "no {want:?} in\n{info}");
    }
    assert!(read("embedded.mobileprovision").contains("ABCDE12345"));
    assert!(read("PrivacyInfo.xcprivacy").contains("35F9.1"));

    // On a phone: a dev build with the development certificate.
    std::fs::write(&calls, "").unwrap();
    let args = with("run", &["-p", &dev]);
    let o = script(IOS, &args.iter().map(String::as_str).collect::<Vec<_>>(), &env);
    assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    let said = text(&std::fs::read(&calls).unwrap());
    assert!(said.contains("codesign --force --sign AAAA1111") && !said.contains("--release"), "{said}");
    assert!(said.contains("devicectl device install app --device D0C2A7B1-3F5E-4A6B-9C8D-0123456789AB"), "{said}");
}

/// The example's own check on a phone: what its log says decides, with the
/// line ends a phone's console has.
#[test]
fn the_example_s_check_on_an_iphone_is_read_from_its_log() {
    if !have("python3") {
        eprintln!("skipped: needs python3");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    let shell = dir.path().join("ui/shell-ios");
    let app = dir.path().join("ui/examples/hello-ios");
    for d in [&bin, &shell, &app] {
        std::fs::create_dir_all(d).unwrap();
    }
    for tool in ["uname", "xcrun", "security", "codesign", "sw_vers", "xcodebuild", "PlistBuddy", "dovy"] {
        std::os::unix::fs::symlink(root().join("tests/ui-store/apple.py"), bin.join(tool)).unwrap();
    }
    // Copies, so that the example of the repository is not built over.
    for name in ["device.sh", "bundle.sh"] {
        std::fs::copy(root().join("products/ui/shell-ios").join(name), shell.join(name)).unwrap();
    }
    std::fs::write(app.join("dovy.toml"), "[package]\nname = \"helloios\"\n").unwrap();
    let dev = profile(&dir.path().join("dev.mobileprovision"), "cc.dovy.helloios", true);
    let run = |levels: &str, verdict: &str| {
        let o = Command::new(shell.join("device.sh"))
            .args(["run", "-t", "ABCDE12345", "-p", &dev])
            .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()))
            .env("CALLS", dir.path().join("calls"))
            .env("PLISTBUDDY", bin.join("PlistBuddy"))
            .env_remove("BUNDLE_ID")
            .env_remove("DEVICE")
            .env("LEVELS", levels)
            .env("VERDICT", verdict)
            .output()
            .unwrap();
        (o.status.success(), text(&o.stdout), text(&o.stderr))
    };
    let (ok, out, err) = run("1", "passed");
    assert!(ok && out.ends_with("device.sh: ok\n") && !out.contains('\r'), "{out}{err}");
    let (ok, out, err) = run("12", "passed");
    assert!(!ok && err.contains("more than two levels off the reference"), "{out}{err}");
    let (ok, out, err) = run("0", "failed");
    assert!(!ok && err.contains("the example's check did not pass"), "{out}{err}");
}

#[test]
fn a_bundle_for_google_play_is_signed_with_the_key_given() {
    if !have("keytool") || !have("jarsigner") || !have("python3") {
        eprintln!("skipped: needs a JDK and python3");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(dir.path().join("sdk/platforms")).unwrap();
    // A bundle's layout, with two small ELF files for each ABI.
    let made = Command::new("python3").args(["-c", BUNDLE]).arg(project.join("unsigned.aab")).output().unwrap();
    assert!(made.status.success(), "{}", text(&made.stderr));
    let key = dir.path().join("upload.jks");
    for alias in ["upload", "second"] {
        let o = Command::new("keytool")
            .args(["-genkeypair", "-storepass", "two words", "-alias", alias, "-keyalg", "RSA", "-keysize", "2048"])
            .args(["-validity", "100", "-dname", &format!("CN={alias}"), "-keystore"])
            .arg(&key)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    }
    let (key, sdk) = (key.to_str().unwrap(), dir.path().join("sdk"));
    let gradle = root().join("tests/ui-store/gradle.sh");
    let env = [
        ("DOVY_ANDROID_STORE_PASS", "two words"),
        ("ANDROID_HOME", sdk.to_str().unwrap()),
        ("GRADLE", gradle.to_str().unwrap()),
    ];
    let project = project.to_str().unwrap();
    stops(ANDROID, &["-k", key, project], &[("DOVY_ANDROID_STORE_PASS", "wrong")], "does not open with that password");
    stops(ANDROID, &["-k", key, "-a", "third", project], &env, "no key named third");
    stops(ANDROID, &["-k", key, project], &[env[0], ("ANDROID_HOME", "/nowhere")], "no Android SDK at /nowhere");
    let o = script(ANDROID, &["-k", key, project], &env);
    let out = text(&o.stdout);
    assert!(o.status.success() && out.contains("app-release.aab, signed with upload"), "{out}{}", text(&o.stderr));
    // An ABI the bundle does not have, and a project that signs otherwise.
    stops(ANDROID, &["-k", key, "-b", "armeabi-v7a", project], &env, "not what Google Play takes");
    let odd = [env[0], env[1], env[2], ("SIGN_AS", "second")];
    stops(ANDROID, &["-k", key, project], &odd, "signed with another key");
}

const BUNDLE: &str = r#"
import struct, sys, zipfile
def elf(machine):
    head = b"\x7fELF\x02\x01\x01" + b"\0" * 9 + struct.pack("<HHIQQQIHHHHHH", 3, machine, 1, 0, 64, 0, 0, 64, 56, 1, 0, 0, 0)
    return head + struct.pack("<IIQQQQQQ", 1, 5, 0, 0, 0, 200, 200, 16384) + b"\0" * 100
with zipfile.ZipFile(sys.argv[1], "w") as z:
    for name in ["BundleConfig.pb", "base/manifest/AndroidManifest.xml", "base/dex/classes.dex", "base/resources.pb"]:
        z.writestr(name, b"x")
    for abi, machine in [("arm64-v8a", 0xB7), ("x86_64", 0x3E)]:
        for lib in ["libmain.so", "libdovyjni.so"]:
            z.writestr(f"base/lib/{abi}/{lib}", elf(machine))
"#;
